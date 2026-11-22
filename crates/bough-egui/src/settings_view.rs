//! Shell & plugin settings surface (`SettingsWindow` and `bough://settings` `SettingsTab`).

use bough_core::{
    CookieClass, CustomColors, DEFAULT_SHELL_USER_AGENT, ImageScalingMode, KeybindCollision,
    KeybindSequence, ShellCommand, ThemePreset, default_shell_keybinds,
    default_stream_keybind_specs, parse_keybind_sequence_csv,
};
use bough_runtime::{
    ALL_PLUGINS_COOKIE_SCOPE, ColorDraftKey, KeybindDraftKey, PendingSettingsReset,
    PluginSettingsSummary, PrivacyCookiesViewModel, ProfilePathKind, SettingsControlSpec,
    SettingsEvent, SettingsStatus, ShellSettingsMessage, UNIFIED_FEED_KEYBIND_SCOPE,
    ordered_settings_sections,
};
use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Stroke, Vec2};

use crate::shell::{BrowserShell, KeybindRecordingState};
use crate::theme::{AppPalette, contrast_text_on_color, hex_to_color32};

/// Settings surface width threshold below which the `210px` left rail collapses into a wrapping top bar.
pub const SETTINGS_TOP_NAV_BREAKPOINT: f32 = 680.0;

/// Single responsive detail-pane width threshold below which settings rows stack vertically.
pub const SETTINGS_ROW_STACK_BREAKPOINT: f32 = 500.0;

/// Fixed height reserved at the bottom of `SettingsWindow` / `SettingsTab` for non-shifting status notifications.
pub const SETTINGS_STATUS_FOOTER_HEIGHT: f32 = 28.0;

#[derive(Debug, Clone)]
enum KeybindRowRecordingAction {
    Start(KeybindDraftKey),
    Finish,
    Cancel,
}

#[derive(Debug, Clone, Copy)]
enum ColorScope<'a> {
    Global,
    Plugin(&'a str),
}

impl ColorScope<'_> {
    fn key(self, field: &str) -> ColorDraftKey {
        match self {
            ColorScope::Global => ColorDraftKey::Global(field.to_string()),
            ColorScope::Plugin(plugin_id) => ColorDraftKey::Plugin {
                plugin_id: plugin_id.to_string(),
                field: field.to_string(),
            },
        }
    }
}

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
    let mut val = is_checked;
    let state_label = if val { "Enabled" } else { "Disabled" };
    let changed = ui_settings_row(ui, label, description, detail_width, palette, |ui| {
        ui.checkbox(&mut val, RichText::new(state_label).size(12.0))
            .changed()
    });
    changed.then_some(val)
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
    let is_standalone = shell.settings.profile().is_standalone;
    let summaries = shell
        .router
        .settings_summaries(&shell.settings, is_standalone);

    let resolved_section = resolve_effective_section(active_section, is_standalone, &summaries);
    let active_plugin: Option<(String, String)> = resolved_section
        .split_once(':')
        .and_then(|(pid, _)| summaries.iter().find(|s| s.plugin_id == pid))
        .map(|s| (s.plugin_id.clone(), s.plugin_name.clone()));

    let mut collisions =
        shell
            .router
            .keybind_collisions(shell.settings.compiled_keybinds(), &shell.settings, is_standalone);
    collisions.extend(
        shell
            .settings
            .compiled_stream_keybinds()
            .detect_shell_collisions(UNIFIED_FEED_KEYBIND_SCOPE, shell.settings.compiled_keybinds()),
    );

    let surface_w = ui.available_width().max(260.0);
    let use_top_nav = surface_w < SETTINGS_TOP_NAV_BREAKPOINT;

    let mut shell_msgs: Vec<ShellSettingsMessage> = Vec::new();
    let mut plugin_msgs = Vec::new();
    let mut plugin_dialogs = Vec::new();
    let mut recording_act: Option<KeybindRowRecordingAction> = None;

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
            if let Some(st) = shell.settings.status() {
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

    // 3. Optional Inline Two-Step Reset Confirmation Banner (`AllSettings` / `PluginSettings`)
    match shell.settings.pending_reset().cloned() {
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
        _ => {}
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
                            if let Some(spec) = shell.router.plugin_settings_section_spec(
                                &resolved_section,
                                &shell.settings,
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
                                match resolved_section.as_str() {
                                    "keybindings" => ui_keybindings_section(
                                        ui,
                                        &shell.settings,
                                        is_standalone,
                                        &summaries,
                                        &collisions,
                                        shell.recording_keybind.as_ref(),
                                        detail_width,
                                        &p,
                                        &mut shell_msgs,
                                        &mut recording_act,
                                    ),
                                    "privacy" => {
                                        let privacy_vm = shell
                                            .settings
                                            .privacy_cookies_view_model(&shell.router);
                                        ui_privacy_section(
                                            ui,
                                            &shell.settings,
                                            &privacy_vm,
                                            detail_width,
                                            &p,
                                            &mut shell_msgs,
                                        );
                                    }
                                    "plugins" if !is_standalone => ui_plugins_section(
                                        ui,
                                        &summaries,
                                        detail_width,
                                        &p,
                                        &mut shell_msgs,
                                    ),
                                    "backup" => {
                                        ui_backup_section(ui, &shell.settings, &p, &mut shell_msgs);
                                    }
                                    _ => ui_appearance_section(
                                        ui,
                                        &shell.settings,
                                        is_standalone,
                                        &summaries,
                                        detail_width,
                                        &p,
                                        &mut shell_msgs,
                                    ),
                                }
                            }
                        });
                });
        });

    if let Some(act) = recording_act {
        match act {
            KeybindRowRecordingAction::Start(target) => {
                shell.begin_keybind_recording(target, from_window);
            }
            KeybindRowRecordingAction::Finish => {
                shell.finish_keybind_recording();
            }
            KeybindRowRecordingAction::Cancel => {
                shell.cancel_keybind_recording();
            }
        }
    }

    for msg in shell_msgs {
        if matches!(msg, ShellSettingsMessage::SelectSection(_))
            && shell
                .recording_keybind
                .as_ref()
                .is_some_and(|r| r.from_window == from_window)
        {
            shell.cancel_keybind_recording();
        }
        let out = shell
            .settings
            .handle(SettingsEvent::ui(msg, from_window), &mut shell.router);
        shell.apply_settings_outcome(out);
    }
    for rmsg in plugin_msgs {
        let pid = rmsg.plugin_id.clone();
        let ctx = shell.make_plugin_update_ctx(None);
        let out = shell
            .router
            .update_plugin(&shell.workspace, ctx, &mut shell.media, rmsg);
        shell.apply_plugin_outcome(Some(&pid), out);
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
    use bough_runtime::SettingsTone;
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

/// Renders a complete declarative [`bough_runtime::SettingsSectionSpec<M>`] covering all 10
/// [`SettingsControlSpec<M>`] variants (`Toggle`, `Stepper`, `TextInput`, `InputRow`,
/// `SegmentedChoices`, `PathRow`, `TextArea`, `StatusBadges`, `InfoCallout`, and `ButtonRow`).
pub fn render_settings_section_spec<M: Clone>(
    ui: &mut egui::Ui,
    spec: &bough_runtime::SettingsSectionSpec<M>,
    detail_width: f32,
    p: &AppPalette,
    out_msgs: &mut Vec<M>,
    out_dialogs: &mut Vec<bough_runtime::FileDialogRequest<M>>,
) {
    use bough_runtime::SettingsTone;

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
                            label,
                            description,
                            value,
                            on_toggle,
                        } => {
                            if let Some(next_val) = ui_settings_toggle_row(
                                ui,
                                label,
                                description.as_deref(),
                                *value,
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
                            let has_browse = data.browse_dialog.is_some() || data.on_browse.is_some();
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
                            text,
                            tone,
                            trailing_button,
                        } => {
                            let txt_color = match tone {
                                SettingsTone::Danger => p.danger,
                                SettingsTone::Warning => p.accent_orange,
                                SettingsTone::Success => p.accent_green,
                                SettingsTone::Info => p.text_secondary,
                                SettingsTone::Muted => p.text_muted,
                            };
                            if let Some(btn) = trailing_button {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(text).size(11.0).color(txt_color));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui_settings_button_spec(ui, btn, p, out_msgs);
                                    });
                                });
                            } else {
                                ui.label(RichText::new(text).size(11.0).color(txt_color));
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

fn ui_appearance_section(
    ui: &mut egui::Ui,
    settings: &bough_runtime::SettingsController,
    is_standalone: bool,
    plugins: &[PluginSettingsSummary],
    detail_width: f32,
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
) {
    let shell_settings = settings.shell_settings();

    // 1. Global Shell Theme
    let _ = ui_settings_card(
        ui,
        "Global Shell Theme",
        Some("Applies across Browser Shell chrome and plugins that follow the global theme."),
        None,
        p,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                for &preset in ThemePreset::ALL {
                    let active = shell_settings.theme.eq_ignore_ascii_case(preset.id());
                    if ui_settings_toggle_button(ui, preset.label(), active, p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::SetGlobalTheme(
                            preset.id().to_string(),
                        ));
                    }
                }
                let is_custom = shell_settings.theme.eq_ignore_ascii_case("custom");
                if ui_settings_toggle_button(ui, "Custom", is_custom, p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::SetGlobalTheme("custom".to_string()));
                }
            });

            if shell_settings.theme.eq_ignore_ascii_case("custom") {
                ui.add_space(10.0);
                let custom = shell_settings
                    .custom_colors
                    .clone()
                    .unwrap_or_else(|| shell_settings.global_colors());
                ui_custom_colors_editor(
                    ui,
                    &custom,
                    ColorScope::Global,
                    settings.custom_color_drafts(),
                    detail_width,
                    ShellSettingsMessage::LoadPresetIntoGlobalCustom,
                    |field, value| ShellSettingsMessage::SetCustomColorField { field, value },
                    p,
                    shell_msgs,
                );
            }
        },
    );
    ui.add_space(14.0);

    // 2. Display & Typography (`UI & Font Scale`, `UI Chrome Font Size`, `Sidebar Tab Font Size`)
    let vm = bough_runtime::DisplayTypographyViewModel::from_settings(shell_settings);
    let (rst_typo, ()) = ui_settings_card(
        ui,
        bough_runtime::DISPLAY_TYPOGRAPHY_CARD_TITLE,
        Some(bough_runtime::DISPLAY_TYPOGRAPHY_CARD_SUBTITLE),
        vm.any_modified.then_some("Reset All"),
        p,
        |ui| {
            ui_settings_row(
                ui,
                bough_runtime::UI_SCALE_ROW_LABEL,
                Some(bough_runtime::UI_SCALE_ROW_DESC),
                detail_width,
                p,
                |ui| {
                    if vm.is_scale_modified && ui_settings_button(ui, "Reset", p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::ResetUiScale);
                    }
                    if vm.can_inc_scale {
                        if ui_settings_button(ui, "+", p).clicked() {
                            shell_msgs.push(ShellSettingsMessage::IncreaseUiScale);
                        }
                    } else {
                        ui_settings_disabled_button(ui, "+", p);
                    }
                    ui_settings_pill(ui, &vm.scale_pill_label, p);
                    if vm.can_dec_scale {
                        if ui_settings_button(ui, "−", p).clicked() {
                            shell_msgs.push(ShellSettingsMessage::DecreaseUiScale);
                        }
                    } else {
                        ui_settings_disabled_button(ui, "−", p);
                    }
                },
            );
            ui.add_space(8.0);
            ui_settings_row(
                ui,
                bough_runtime::UI_FONT_ROW_LABEL,
                Some(bough_runtime::UI_FONT_ROW_DESC),
                detail_width,
                p,
                |ui| {
                    if vm.is_ui_pt_modified && ui_settings_button(ui, "Reset", p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::ResetUiFontSize);
                    }
                    if vm.can_inc_ui_pt {
                        if ui_settings_button(ui, "+1pt", p).clicked() {
                            shell_msgs.push(ShellSettingsMessage::IncreaseUiFontSize);
                        }
                    } else {
                        ui_settings_disabled_button(ui, "+1pt", p);
                    }
                    ui_settings_pill(ui, &vm.ui_font_pill_label, p);
                    if vm.can_dec_ui_pt {
                        if ui_settings_button(ui, "−1pt", p).clicked() {
                            shell_msgs.push(ShellSettingsMessage::DecreaseUiFontSize);
                        }
                    } else {
                        ui_settings_disabled_button(ui, "−1pt", p);
                    }
                },
            );
            ui.add_space(8.0);
            ui_settings_row(
                ui,
                bough_runtime::TAB_FONT_ROW_LABEL,
                Some(bough_runtime::TAB_FONT_ROW_DESC),
                detail_width,
                p,
                |ui| {
                    if vm.is_tab_pt_modified && ui_settings_button(ui, "Reset", p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::ResetTabFontSize);
                    }
                    if vm.can_inc_tab_pt {
                        if ui_settings_button(ui, "+1pt", p).clicked() {
                            shell_msgs.push(ShellSettingsMessage::IncreaseTabFontSize);
                        }
                    } else {
                        ui_settings_disabled_button(ui, "+1pt", p);
                    }
                    ui_settings_pill(ui, &vm.tab_font_pill_label, p);
                    if vm.can_dec_tab_pt {
                        if ui_settings_button(ui, "−1pt", p).clicked() {
                            shell_msgs.push(ShellSettingsMessage::DecreaseTabFontSize);
                        }
                    } else {
                        ui_settings_disabled_button(ui, "−1pt", p);
                    }
                },
            );
        },
    );
    if rst_typo {
        shell_msgs.push(ShellSettingsMessage::ResetDisplayAndTypography);
    }
    ui.add_space(14.0);

    // 3. Expanded Image Scaling
    let show_scaling_reset = shell_settings.image_scaling_mode != ImageScalingMode::default();
    let (rst_scaling, ()) = ui_settings_card(
        ui,
        "Expanded Image Scaling",
        Some(
            "Tiled CPU resamples static expanded images with Catmull-Rom bicubic filtering; Direct GPU uploads full-resolution mipmapped textures directly.",
        ),
        show_scaling_reset.then_some("Reset"),
        p,
        |ui| {
            ui_settings_row(
                ui,
                "Scaling Backend",
                Some("Switch live to compare sharpness and scrolling performance."),
                detail_width,
                p,
                |ui| {
                    for &mode in ImageScalingMode::ALL {
                        let is_sel = shell_settings.image_scaling_mode == mode;
                        if ui_settings_toggle_button(ui, mode.label(), is_sel, p).clicked() {
                            shell_msgs.push(ShellSettingsMessage::SetImageScalingMode(mode));
                        }
                    }
                },
            );
        },
    );
    if rst_scaling {
        shell_msgs.push(ShellSettingsMessage::SetImageScalingMode(
            ImageScalingMode::default(),
        ));
    }
    ui.add_space(14.0);

    // 3. Smooth Scrolling
    let show_smooth_reset =
        shell_settings.smooth_wheel_scrolling || shell_settings.smooth_keyboard_scrolling;
    let (rst_smooth, ()) = ui_settings_card(
        ui,
        "Smooth Scrolling",
        Some(
            "Interpolate scroll movements across frames instead of jumping immediately. Disabled by default for instant response.",
        ),
        show_smooth_reset.then_some("Reset"),
        p,
        |ui| {
            if let Some(next_wheel) = ui_settings_toggle_row(
                ui,
                "Mouse wheel & scrollbar",
                Some(
                    "Smoothly interpolate discrete mouse-wheel notches and scrollbar rail clicks across frames.",
                ),
                shell_settings.smooth_wheel_scrolling,
                detail_width,
                p,
            ) {
                shell_msgs.push(ShellSettingsMessage::ToggleSmoothWheelScrolling(next_wheel));
            }
            ui.add_space(8.0);
            if let Some(next_kb) = ui_settings_toggle_row(
                ui,
                "Keyboard & navigation",
                Some(
                    "Animate keyboard steps, half/full-page scrolls, quote jumps, and search navigation.",
                ),
                shell_settings.smooth_keyboard_scrolling,
                detail_width,
                p,
            ) {
                shell_msgs.push(ShellSettingsMessage::ToggleSmoothKeyboardScrolling(next_kb));
            }
        },
    );
    if rst_smooth {
        shell_msgs.push(ShellSettingsMessage::ResetSmoothScrolling);
    }
    ui.add_space(14.0);

    // 4. Sidebar Chrome & Per-Plugin Theme Overrides
    if !is_standalone && !plugins.is_empty() {
        let _ = ui_settings_card(ui, "Sidebar Chrome Theme", None, None, p, |ui| {
            if let Some(next_keep) = ui_settings_toggle_row(
                ui,
                "Keep sidebar on global theme",
                Some(
                    "Keep sidebar chrome on the global theme when viewing plugin tabs with custom overrides.",
                ),
                shell_settings.keep_sidebar_global_theme,
                detail_width,
                p,
            ) {
                shell_msgs.push(ShellSettingsMessage::ToggleKeepSidebarGlobal(next_keep));
            }
        });
        ui.add_space(14.0);

        for plug in plugins {
            let current_override = shell_settings.plugin_themes.get(&plug.plugin_id);
            let current_theme = current_override.map(|o| o.theme.as_str());
            let (rst_plug, ()) = ui_settings_card(
                ui,
                &format!("{} ({})", plug.plugin_name, plug.plugin_id),
                Some("Per-plugin theme override."),
                current_theme.is_some().then_some("Reset"),
                p,
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui_settings_toggle_button(
                            ui,
                            "Inherit Global",
                            current_theme.is_none(),
                            p,
                        )
                        .clicked()
                        {
                            shell_msgs.push(ShellSettingsMessage::SetPluginThemeOverride {
                                plugin_id: plug.plugin_id.clone(),
                                theme: None,
                            });
                        }
                        for &preset in ThemePreset::ALL {
                            let is_sel = current_theme
                                .is_some_and(|cur| cur.eq_ignore_ascii_case(preset.id()));
                            if ui_settings_toggle_button(ui, preset.label(), is_sel, p).clicked() {
                                shell_msgs.push(ShellSettingsMessage::SetPluginThemeOverride {
                                    plugin_id: plug.plugin_id.clone(),
                                    theme: Some(preset.id().to_string()),
                                });
                            }
                        }
                        let plug_is_custom =
                            current_theme.is_some_and(|cur| cur.eq_ignore_ascii_case("custom"));
                        if ui_settings_toggle_button(ui, "Custom", plug_is_custom, p).clicked() {
                            shell_msgs.push(ShellSettingsMessage::SetPluginThemeOverride {
                                plugin_id: plug.plugin_id.clone(),
                                theme: Some("custom".to_string()),
                            });
                        }
                    });

                    if current_theme.is_some_and(|cur| cur.eq_ignore_ascii_case("custom")) {
                        ui.add_space(10.0);
                        let plug_colors = current_override
                            .and_then(|o| o.custom_colors.clone())
                            .unwrap_or_else(|| shell_settings.global_colors());
                        let pid_load = plug.plugin_id.clone();
                        let pid_edit = plug.plugin_id.clone();
                        ui_custom_colors_editor(
                            ui,
                            &plug_colors,
                            ColorScope::Plugin(&plug.plugin_id),
                            settings.custom_color_drafts(),
                            (detail_width - 32.0).max(240.0),
                            move |preset_id| ShellSettingsMessage::LoadPresetIntoPluginCustom {
                                plugin_id: pid_load.clone(),
                                preset_id,
                            },
                            move |field, value| ShellSettingsMessage::SetPluginCustomColorField {
                                plugin_id: pid_edit.clone(),
                                field,
                                value,
                            },
                            p,
                            shell_msgs,
                        );
                    }
                },
            );
            if rst_plug {
                shell_msgs.push(ShellSettingsMessage::SetPluginThemeOverride {
                    plugin_id: plug.plugin_id.clone(),
                    theme: None,
                });
            }
            ui.add_space(14.0);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn ui_custom_colors_editor(
    ui: &mut egui::Ui,
    colors: &CustomColors,
    scope: ColorScope<'_>,
    drafts: &std::collections::HashMap<ColorDraftKey, String>,
    available_width: f32,
    on_load_preset: impl Fn(String) -> ShellSettingsMessage,
    on_edit_field: impl Fn(String, String) -> ShellSettingsMessage,
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
) {
    let _ = ui_settings_card(ui, "Preset Template", None, None, p, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Load Preset into Custom:")
                    .size(12.0)
                    .color(p.text_secondary),
            );
            for &preset in ThemePreset::ALL {
                if ui_settings_button(ui, preset.label(), p).clicked() {
                    shell_msgs.push(on_load_preset(preset.id().to_string()));
                }
            }
        });
    });

    let two_columns = available_width >= 520.0;
    for &(group_title, fields) in CustomColors::GROUPS {
        ui.add_space(10.0);
        let _ = ui_settings_card(ui, group_title, None, None, p, |ui| {
            if two_columns {
                ui.columns(2, |cols| {
                    for (idx, &(field_key, field_label)) in fields.iter().enumerate() {
                        let col_ui = &mut cols[idx % 2];
                        ui_color_field_cell(
                            col_ui,
                            colors,
                            scope,
                            drafts,
                            field_key,
                            field_label,
                            &on_edit_field,
                            p,
                            shell_msgs,
                        );
                        col_ui.add_space(6.0);
                    }
                });
            } else {
                for &(field_key, field_label) in fields {
                    ui_color_field_cell(
                        ui,
                        colors,
                        scope,
                        drafts,
                        field_key,
                        field_label,
                        &on_edit_field,
                        p,
                        shell_msgs,
                    );
                    ui.add_space(6.0);
                }
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn ui_color_field_cell(
    ui: &mut egui::Ui,
    colors: &CustomColors,
    scope: ColorScope<'_>,
    drafts: &std::collections::HashMap<ColorDraftKey, String>,
    field_key: &str,
    field_label: &str,
    on_edit_field: &impl Fn(String, String) -> ShellSettingsMessage,
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
) {
    let valid_hex = colors.get_field(field_key).unwrap_or("#000000").to_string();
    let draft_key = scope.key(field_key);
    let shown_val = drafts
        .get(&draft_key)
        .cloned()
        .unwrap_or_else(|| valid_hex.clone());
    let is_invalid = !CustomColors::is_valid_hex_color(&shown_val);
    let swatch_color = hex_to_color32(&shown_val)
        .or_else(|| hex_to_color32(&valid_hex))
        .unwrap_or(p.bg_card);

    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
        ui.painter().rect(
            rect,
            CornerRadius::same(3),
            swatch_color,
            Stroke::new(1.0, p.border_color),
            egui::StrokeKind::Inside,
        );
        ui.label(RichText::new(field_label).size(12.0).color(p.text_secondary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut buf = shown_val;
            ui.scope(|ui| {
                if is_invalid {
                    ui.style_mut().visuals.widgets.inactive.bg_stroke = Stroke::new(1.5, p.danger);
                    ui.style_mut().visuals.widgets.active.bg_stroke = Stroke::new(1.5, p.danger);
                    ui.style_mut().visuals.widgets.hovered.bg_stroke = Stroke::new(1.5, p.danger);
                }
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut buf)
                            .id_salt(("bough_color_hex", &draft_key))
                            .hint_text("#rrggbb")
                            .desired_width(96.0),
                    )
                    .changed()
                {
                    shell_msgs.push(on_edit_field(field_key.to_string(), buf));
                }
            });
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn ui_keybindings_section(
    ui: &mut egui::Ui,
    settings: &bough_runtime::SettingsController,
    is_standalone: bool,
    plugins: &[PluginSettingsSummary],
    collisions: &[KeybindCollision],
    active_recording: Option<&KeybindRecordingState>,
    detail_width: f32,
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
    recording_act: &mut Option<KeybindRowRecordingAction>,
) {
    let shell_settings = settings.shell_settings();
    let filter_lower = settings.keybind_filter_query().trim().to_lowercase();
    let defaults = default_shell_keybinds();
    let stack_rows = detail_width < 580.0;

    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new("Keyboard Shortcuts")
                .size(16.0)
                .strong()
                .color(p.text_primary),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui_settings_button(ui, "Reset All Keybindings", p).clicked() {
                shell_msgs.push(ShellSettingsMessage::RequestResetAllKeybindings);
            }
        });
    });
    ui.add_space(6.0);

    let mut filter_buf = settings.keybind_filter_query().to_string();
    if ui
        .add(
            egui::TextEdit::singleline(&mut filter_buf)
                .id_salt("bough_keybind_filter_input")
                .hint_text("Filter actions or chords...")
                .desired_width(f32::INFINITY),
        )
        .changed()
    {
        shell_msgs.push(ShellSettingsMessage::FilterKeybindsChanged(filter_buf));
    }
    ui.add_space(10.0);

    if matches!(
        settings.pending_reset(),
        Some(PendingSettingsReset::AllKeybindings)
    ) {
        Frame::NONE
            .fill(p.bg_card)
            .stroke(Stroke::new(1.0, p.danger))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui_inline_confirm_banner(
                    ui,
                    "Reset all Browser Shell and plugin keyboard shortcuts back to factory defaults?",
                    "Confirm Reset All Keybindings",
                    p,
                    shell_msgs,
                );
            });
        ui.add_space(10.0);
    }

    if !collisions.is_empty() {
        let warn_fg = contrast_text_on_color(p, p.accent_orange);
        Frame::NONE
            .fill(p.accent_orange)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new(format!(
                        "⚠ {} plugin keybinding(s) overlap with Browser Shell shortcuts (shell shortcuts take priority unless rebound).",
                        collisions.len()
                    ))
                    .size(12.0)
                    .color(warn_fg),
                );
            });
        ui.add_space(10.0);
    }

    // 1. Browser Shell Keybinds
    let has_shell_overrides = !shell_settings.shell_keybinds.is_empty()
        || settings
            .keybind_drafts()
            .keys()
            .any(|k| matches!(k, KeybindDraftKey::Shell(_)));
    let shell_rows: Vec<(ShellCommand, Vec<String>, String)> = ShellCommand::ALL
        .iter()
        .copied()
        .filter_map(|cmd| {
            let act_name = cmd.action_name();
            let desc = cmd.description();
            let default_vec = defaults.get(act_name).cloned().unwrap_or_default();
            let effective_vec = shell_settings
                .shell_keybinds
                .get(act_name)
                .cloned()
                .unwrap_or_else(|| default_vec.clone());
            let effective_csv = effective_vec.join(", ");
            let draft_key = KeybindDraftKey::Shell(act_name.to_string());
            let shown_csv = settings
                .keybind_drafts()
                .get(&draft_key)
                .cloned()
                .unwrap_or_else(|| effective_csv.clone());
            if !filter_lower.is_empty()
                && !act_name.to_lowercase().contains(&filter_lower)
                && !desc.to_lowercase().contains(&filter_lower)
                && !effective_csv.to_lowercase().contains(&filter_lower)
                && !shown_csv.to_lowercase().contains(&filter_lower)
            {
                return None;
            }
            Some((cmd, default_vec, shown_csv))
        })
        .collect();

    if !shell_rows.is_empty() || filter_lower.is_empty() {
        let (rst_sec, ()) = ui_settings_card(
            ui,
            "Browser Shell",
            Some("Click Record to capture live chords or multi-key sequences; press Enter to apply or Escape to cancel."),
            has_shell_overrides.then_some("Reset Section"),
            p,
            |ui| {
                for (r_idx, (cmd, default_vec, shown_csv)) in shell_rows.iter().enumerate() {
                    if r_idx > 0 {
                        ui.add_space(6.0);
                    }
                    let act_name = cmd.action_name();
                    let effective_vec = shell_settings
                        .shell_keybinds
                        .get(act_name)
                        .unwrap_or(default_vec);
                    let draft_key = KeybindDraftKey::Shell(act_name.to_string());
                    let is_modified = effective_vec != default_vec;
                    let is_invalid = parse_keybind_sequence_csv(shown_csv).is_err();
                    let show_row_reset = is_modified
                        || is_invalid
                        || (settings.keybind_drafts().contains_key(&draft_key)
                            && *shown_csv != default_vec.join(", "));
                    let (edited_csv, rst_row) = ui_keybind_editor_row(
                        ui,
                        &draft_key,
                        cmd.description(),
                        None,
                        shown_csv,
                        is_modified,
                        is_invalid,
                        show_row_reset,
                        active_recording,
                        stack_rows,
                        p,
                        recording_act,
                    );
                    if let Some(new_csv) = edited_csv {
                        shell_msgs.push(ShellSettingsMessage::SetShellKeybind {
                            action_name: act_name.to_string(),
                            raw_csv: new_csv,
                        });
                    }
                    if rst_row {
                        shell_msgs.push(ShellSettingsMessage::ResetShellKeybind(
                            act_name.to_string(),
                        ));
                    }
                }
            },
        );
        if rst_sec {
            shell_msgs.push(ShellSettingsMessage::ResetAllShellKeybinds);
        }
        ui.add_space(12.0);
    }

    // 1b. Built-in Stream (`UnifiedFeed`) Keybinds
    if !is_standalone || !shell_settings.stream_keybinds.is_empty() {
        let stream_specs = default_stream_keybind_specs();
        let has_stream_overrides = !shell_settings.stream_keybinds.is_empty()
            || settings
                .keybind_drafts()
                .keys()
                .any(|k| matches!(k, KeybindDraftKey::Stream(_)));
        let visible_stream: Vec<_> = stream_specs
            .into_iter()
            .filter_map(|spec| {
                let effective_seqs = shell_settings
                    .stream_keybinds
                    .get(&spec.action_id)
                    .unwrap_or(&spec.default_sequences);
                let effective_csv = effective_seqs.join(", ");
                let draft_key = KeybindDraftKey::Stream(spec.action_id.clone());
                let shown_csv = settings
                    .keybind_drafts()
                    .get(&draft_key)
                    .cloned()
                    .unwrap_or_else(|| effective_csv.clone());
                if !filter_lower.is_empty()
                    && !spec.action_id.to_lowercase().contains(&filter_lower)
                    && !spec.label.to_lowercase().contains(&filter_lower)
                    && !"unified feed stream navigation".contains(&filter_lower)
                    && !effective_csv.to_lowercase().contains(&filter_lower)
                    && !shown_csv.to_lowercase().contains(&filter_lower)
                {
                    return None;
                }
                Some((spec, shown_csv))
            })
            .collect();

        if !visible_stream.is_empty() || filter_lower.is_empty() {
            let (rst_stream, ()) = ui_settings_card(
                ui,
                "Unified Feed",
                Some("Built-in cross-plugin Container Unified Feed stream navigation shortcuts."),
                has_stream_overrides.then_some("Reset Section"),
                p,
                |ui| {
                    for (r_idx, (spec, shown_csv)) in visible_stream.iter().enumerate() {
                        if r_idx > 0 {
                            ui.add_space(6.0);
                        }
                        let effective_seqs = shell_settings
                            .stream_keybinds
                            .get(&spec.action_id)
                            .unwrap_or(&spec.default_sequences);
                        let draft_key = KeybindDraftKey::Stream(spec.action_id.clone());
                        let is_modified = effective_seqs != &spec.default_sequences;
                        let is_invalid = parse_keybind_sequence_csv(shown_csv).is_err();
                        let show_row_reset = is_modified
                            || is_invalid
                            || (settings.keybind_drafts().contains_key(&draft_key)
                                && *shown_csv != spec.default_sequences.join(", "));
                        let overlap_warn = collisions
                            .iter()
                            .find(|c| {
                                c.plugin_id == UNIFIED_FEED_KEYBIND_SCOPE
                                    && c.plugin_action_id == spec.action_id
                            })
                            .map(|c| format!("⚠ Overlaps Shell '{}'", c.shell_command.description()));
                        let (edited_csv, rst_row) = ui_keybind_editor_row(
                            ui,
                            &draft_key,
                            &spec.label,
                            overlap_warn.as_deref(),
                            shown_csv,
                            is_modified,
                            is_invalid,
                            show_row_reset,
                            active_recording,
                            stack_rows,
                            p,
                            recording_act,
                        );
                        if let Some(new_csv) = edited_csv {
                            shell_msgs.push(ShellSettingsMessage::SetStreamKeybind {
                                action_id: spec.action_id.clone(),
                                raw_csv: new_csv,
                            });
                        }
                        if rst_row {
                            shell_msgs.push(ShellSettingsMessage::ResetStreamKeybind(
                                spec.action_id.clone(),
                            ));
                        }
                    }
                },
            );
            if rst_stream {
                shell_msgs.push(ShellSettingsMessage::ResetAllStreamKeybinds);
            }
            ui.add_space(12.0);
        }
    }

    // 2. Per-Plugin Keybinds
    for plug in plugins {
        if plug.keybind_specs.is_empty() {
            continue;
        }
        let plug_overrides = shell_settings.plugin_keybinds.get(&plug.plugin_id);
        let has_plug_overrides = plug_overrides.is_some_and(|m| !m.is_empty())
            || settings.keybind_drafts().keys().any(|k| {
                matches!(
                    k,
                    KeybindDraftKey::Plugin { plugin_id, .. } if plugin_id == &plug.plugin_id
                )
            });

        let mut category_order: Vec<String> = Vec::new();
        for spec in &plug.keybind_specs {
            let cat = spec
                .category
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("General");
            if !category_order.iter().any(|c| c == cat) {
                category_order.push(cat.to_string());
            }
        }
        let show_category_headers = category_order.len() > 1
            || category_order.first().is_some_and(|c| c != "General");

        let mut any_plug_visible = false;
        for spec in &plug.keybind_specs {
            let spec_cat = spec
                .category
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("General");
            let effective_seqs = plug_overrides
                .and_then(|m| m.get(&spec.action_id))
                .unwrap_or(&spec.default_sequences);
            let effective_csv = effective_seqs.join(", ");
            let draft_key = KeybindDraftKey::Plugin {
                plugin_id: plug.plugin_id.clone(),
                action_id: spec.action_id.clone(),
            };
            let shown_csv = settings
                .keybind_drafts()
                .get(&draft_key)
                .cloned()
                .unwrap_or_else(|| effective_csv.clone());
            if filter_lower.is_empty()
                || spec.action_id.to_lowercase().contains(&filter_lower)
                || spec.label.to_lowercase().contains(&filter_lower)
                || spec_cat.to_lowercase().contains(&filter_lower)
                || effective_csv.to_lowercase().contains(&filter_lower)
                || shown_csv.to_lowercase().contains(&filter_lower)
            {
                any_plug_visible = true;
                break;
            }
        }
        if !any_plug_visible {
            continue;
        }

        let (rst_plug, ()) = ui_settings_card(
            ui,
            &plug.plugin_name,
            None,
            has_plug_overrides.then_some("Reset Section"),
            p,
            |ui| {
                for (c_idx, cat) in category_order.iter().enumerate() {
                    let matching_specs: Vec<_> = plug
                        .keybind_specs
                        .iter()
                        .filter(|spec| {
                            let spec_cat = spec
                                .category
                                .as_deref()
                                .filter(|s| !s.is_empty())
                                .unwrap_or("General");
                            if spec_cat != cat {
                                return false;
                            }
                            let effective_seqs = plug_overrides
                                .and_then(|m| m.get(&spec.action_id))
                                .unwrap_or(&spec.default_sequences);
                            let effective_csv = effective_seqs.join(", ");
                            let draft_key = KeybindDraftKey::Plugin {
                                plugin_id: plug.plugin_id.clone(),
                                action_id: spec.action_id.clone(),
                            };
                            let shown_csv = settings
                                .keybind_drafts()
                                .get(&draft_key)
                                .cloned()
                                .unwrap_or_else(|| effective_csv.clone());
                            filter_lower.is_empty()
                                || spec.action_id.to_lowercase().contains(&filter_lower)
                                || spec.label.to_lowercase().contains(&filter_lower)
                                || spec_cat.to_lowercase().contains(&filter_lower)
                                || effective_csv.to_lowercase().contains(&filter_lower)
                                || shown_csv.to_lowercase().contains(&filter_lower)
                        })
                        .collect();

                    if matching_specs.is_empty() {
                        continue;
                    }
                    if c_idx > 0 {
                        ui.add_space(8.0);
                    }
                    if show_category_headers {
                        ui.label(RichText::new(cat).size(12.0).color(p.text_muted));
                        ui.add_space(4.0);
                    }
                    for (r_idx, spec) in matching_specs.iter().enumerate() {
                        if r_idx > 0 {
                            ui.add_space(6.0);
                        }
                        let effective_seqs = plug_overrides
                            .and_then(|m| m.get(&spec.action_id))
                            .unwrap_or(&spec.default_sequences);
                        let effective_csv = effective_seqs.join(", ");
                        let draft_key = KeybindDraftKey::Plugin {
                            plugin_id: plug.plugin_id.clone(),
                            action_id: spec.action_id.clone(),
                        };
                        let shown_csv = settings
                            .keybind_drafts()
                            .get(&draft_key)
                            .cloned()
                            .unwrap_or(effective_csv);
                        let is_modified = effective_seqs != &spec.default_sequences;
                        let is_invalid = parse_keybind_sequence_csv(&shown_csv).is_err();
                        let show_row_reset = is_modified
                            || is_invalid
                            || (settings.keybind_drafts().contains_key(&draft_key)
                                && shown_csv != spec.default_sequences.join(", "));
                        let overlap_warn = collisions
                            .iter()
                            .find(|c| {
                                c.plugin_id == plug.plugin_id
                                    && c.plugin_action_id == spec.action_id
                            })
                            .map(|c| {
                                format!("⚠ Overlaps Shell '{}'", c.shell_command.description())
                            });
                        let (edited_csv, rst_row) = ui_keybind_editor_row(
                            ui,
                            &draft_key,
                            &spec.label,
                            overlap_warn.as_deref(),
                            &shown_csv,
                            is_modified,
                            is_invalid,
                            show_row_reset,
                            active_recording,
                            stack_rows,
                            p,
                            recording_act,
                        );
                        if let Some(new_csv) = edited_csv {
                            shell_msgs.push(ShellSettingsMessage::SetPluginKeybind {
                                plugin_id: plug.plugin_id.clone(),
                                action_id: spec.action_id.clone(),
                                raw_csv: new_csv,
                            });
                        }
                        if rst_row {
                            shell_msgs.push(ShellSettingsMessage::ResetPluginKeybind {
                                plugin_id: plug.plugin_id.clone(),
                                action_id: spec.action_id.clone(),
                            });
                        }
                    }
                }
            },
        );
        if rst_plug {
            shell_msgs.push(ShellSettingsMessage::ResetAllPluginKeybinds(
                plug.plugin_id.clone(),
            ));
        }
        ui.add_space(12.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn ui_keybind_editor_row(
    ui: &mut egui::Ui,
    draft_key: &KeybindDraftKey,
    label: &str,
    overlap_warn: Option<&str>,
    shown_csv: &str,
    is_modified: bool,
    is_invalid: bool,
    show_row_reset: bool,
    active_recording: Option<&KeybindRecordingState>,
    stack_rows: bool,
    p: &AppPalette,
    recording_act: &mut Option<KeybindRowRecordingAction>,
) -> (Option<String>, bool) {
    let label_text = if is_modified {
        format!("{label} •")
    } else {
        label.to_string()
    };
    let label_color = if is_modified { p.accent } else { p.text_primary };
    let is_recording_this = active_recording.is_some_and(|r| &r.target == draft_key);
    let mut edited_csv: Option<String> = None;
    let mut reset_clicked = false;

    let mut render_controls = |ui: &mut egui::Ui| {
        if is_recording_this {
            let preview = active_recording
                .map(|r| {
                    if r.steps.is_empty() {
                        "Press keys…".to_string()
                    } else {
                        KeybindSequence {
                            steps: r.steps.clone(),
                        }
                        .format_display()
                    }
                })
                .unwrap_or_default();
            ui_settings_pill(ui, &preview, p);
            let has_steps = active_recording.is_some_and(|r| !r.steps.is_empty());
            if has_steps && ui_settings_toggle_button(ui, "✓ Save", true, p).clicked() {
                *recording_act = Some(KeybindRowRecordingAction::Finish);
            }
            if ui_settings_reset_chip(ui, "✕", p).clicked() {
                *recording_act = Some(KeybindRowRecordingAction::Cancel);
            }
        } else {
            let mut buf = shown_csv.to_string();
            let input_w = if stack_rows {
                (ui.available_width() - 130.0).max(110.0)
            } else {
                168.0
            };
            ui.scope(|ui| {
                if is_invalid {
                    ui.style_mut().visuals.widgets.inactive.bg_stroke = Stroke::new(1.5, p.danger);
                    ui.style_mut().visuals.widgets.active.bg_stroke = Stroke::new(1.5, p.danger);
                    ui.style_mut().visuals.widgets.hovered.bg_stroke = Stroke::new(1.5, p.danger);
                }
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut buf)
                            .id_salt(("bough_keybind_csv", draft_key))
                            .hint_text("Unbound")
                            .desired_width(input_w),
                    )
                    .changed()
                {
                    edited_csv = Some(buf);
                }
            });
            if ui_settings_reset_chip(ui, "Record", p).clicked() {
                *recording_act = Some(KeybindRowRecordingAction::Start(draft_key.clone()));
            }
            if show_row_reset && ui_settings_reset_chip(ui, "Reset", p).clicked() {
                reset_clicked = true;
            }
        }
    };

    if stack_rows {
        ui.vertical(|ui| {
            ui.label(RichText::new(label_text).size(13.0).color(label_color));
            if let Some(warn) = overlap_warn {
                ui.label(RichText::new(warn).size(11.0).color(p.accent_orange));
            }
            ui.horizontal_wrapped(|ui| {
                render_controls(ui);
            });
        });
    } else {
        ui.horizontal(|ui| {
            let max_left = (ui.available_width() - 290.0).max(120.0);
            ui.vertical(|ui| {
                ui.set_max_width(max_left);
                ui.label(RichText::new(label_text).size(13.0).color(label_color));
                if let Some(warn) = overlap_warn {
                    ui.label(RichText::new(warn).size(11.0).color(p.accent_orange));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.horizontal(|ui| {
                    render_controls(ui);
                });
            });
        });
    }

    (edited_csv, reset_clicked)
}

fn ui_privacy_section(
    ui: &mut egui::Ui,
    settings: &bough_runtime::SettingsController,
    privacy_vm: &PrivacyCookiesViewModel,
    detail_width: f32,
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
) {
    let (body_pt, _, small_pt, _) = crate::theme::ui_chrome_font_sizes(ui);

    // 1. Privacy & HTTP User-Agent Policy Card
    let _ = ui_settings_card(
        ui,
        "Privacy & HTTP User-Agent Policy",
        Some(
            "Control how AccountCookies behave in Private Tabs and configure the global fallback HTTP User-Agent.",
        ),
        None,
        p,
        |ui| {
            if let Some(enabled) = ui_settings_toggle_row(
                ui,
                "Use Account Cookies in Private Tabs",
                Some(
                    "Allow Private Tabs and Private Windows to send AccountCookies (login and session tokens). Set-Cookie updates in Private Tabs remain ephemeral in RAM and are never written to disk.",
                ),
                privacy_vm.use_account_cookies_in_private_tabs,
                detail_width,
                p,
            ) {
                shell_msgs.push(ShellSettingsMessage::ToggleUseAccountCookiesInPrivateTabs(
                    enabled,
                ));
            }

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);

            ui_settings_row(
                ui,
                "Global Default HTTP User-Agent",
                Some(
                    "Standard browser User-Agent sent when a domain does not have an imported or custom User-Agent binding.",
                ),
                detail_width,
                p,
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let mut ua_buf = privacy_vm.default_user_agent_draft.clone();
                        let input_w = if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
                            (ui.available_width() - 64.0).max(160.0)
                        } else {
                            280.0
                        };
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut ua_buf)
                                    .id_salt("bough_default_user_agent_input")
                                    .hint_text(DEFAULT_SHELL_USER_AGENT)
                                    .desired_width(input_w),
                            )
                            .changed()
                        {
                            shell_msgs.push(ShellSettingsMessage::SetDefaultUserAgent(ua_buf));
                        }
                        if privacy_vm.is_default_user_agent_modified {
                            if ui_settings_reset_chip(ui, "Reset", p).clicked() {
                                shell_msgs.push(ShellSettingsMessage::ResetDefaultUserAgent);
                            }
                        } else {
                            ui_settings_disabled_button(ui, "Reset", p);
                        }
                    });
                },
            );
        },
    );
    ui.add_space(14.0);

    // 2. Import Cookies & Browser Clearance Card
    let _ = ui_settings_card(
        ui,
        "Import Cookies & Browser Clearance",
        Some(
            "Import Cloudflare clearance and session cookies from DevTools Copy as cURL, HTTP headers, Cookie-Editor JSON, Netscape cookies.txt, or local Firefox and Chromium profiles.",
        ),
        None,
        p,
        |ui| {
            ui.label(
                RichText::new("Target Plugin Scope")
                    .size(body_pt)
                    .color(p.text_primary),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let all_active = privacy_vm.import_scope == ALL_PLUGINS_COOKIE_SCOPE;
                if ui_settings_toggle_button(ui, "All Enabled Plugins", all_active, p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::SelectCookieImportScope(
                        ALL_PLUGINS_COOKIE_SCOPE.to_string(),
                    ));
                }
                for target in &privacy_vm.targets {
                    let is_active = privacy_vm.import_scope == target.plugin_id;
                    if ui_settings_toggle_button(ui, &target.plugin_name, is_active, p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::SelectCookieImportScope(
                            target.plugin_id.clone(),
                        ));
                    }
                }
            });

            ui.add_space(8.0);
            ui.label(
                RichText::new("Optional Domain Scope (for hostless Cookie: strings)")
                    .size(small_pt)
                    .color(p.text_muted),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let auto_sel = privacy_vm.import_domain_draft.trim().is_empty();
                if ui_settings_toggle_button(ui, "Auto-detect", auto_sel, p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::SetCookieImportDomain(String::new()));
                }
                for dom in &privacy_vm.import_domain_pills {
                    let dom_sel = privacy_vm.import_domain_draft.trim().eq_ignore_ascii_case(dom);
                    if ui_settings_toggle_button(ui, dom, dom_sel, p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::SetCookieImportDomain(dom.clone()));
                    }
                }
                let mut dom_buf = privacy_vm.import_domain_draft.clone();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut dom_buf)
                            .id_salt("bough_cookie_import_domain_input")
                            .hint_text("e.g. desuarchive.org")
                            .desired_width(180.0),
                    )
                    .changed()
                {
                    shell_msgs.push(ShellSettingsMessage::SetCookieImportDomain(dom_buf));
                }
            });

            ui.add_space(8.0);
            let mut text_buf = privacy_vm.import_text_draft.clone();
            if ui
                .add(
                    egui::TextEdit::multiline(&mut text_buf)
                        .id_salt("bough_cookie_import_text_input")
                        .hint_text(
                            "Paste Copy as cURL, Request Headers, Cookie-Editor JSON, or cookies.txt…",
                        )
                        .desired_rows(2)
                        .desired_width(ui.available_width()),
                )
                .changed()
            {
                shell_msgs.push(ShellSettingsMessage::SetCookieImportText(text_buf));
            }

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if !privacy_vm.import_text_draft.trim().is_empty() {
                    if ui_settings_toggle_button(ui, "Import Text", true, p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::ImportCookiesFromText);
                    }
                } else {
                    ui_settings_disabled_button(ui, "Import Text", p);
                }
                if ui_settings_button(ui, "📋 Paste & Import Clipboard", p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::PasteAndImportCookies);
                }
                if ui_settings_button(ui, "📂 Import Cookie File…", p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::BrowseCookieImportFile);
                }
                if ui_settings_button(ui, "🌐 Import from Local Browser", p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::ImportCookiesFromLocalBrowser);
                }
            });
        },
    );
    ui.add_space(14.0);

    // 3. Stored Cookies & Per-Domain User-Agent Card
    let _ = ui_settings_card(
        ui,
        "Stored Cookies & Per-Domain User-Agent",
        Some(
            "Inspect per-plugin origin jars, verify Cloudflare User-Agent bindings, and toggle cookies between Access and Account privacy classes.",
        ),
        None,
        p,
        |ui| {
            if privacy_vm.targets.is_empty() {
                ui.label(
                    RichText::new("No enabled plugins use cookie storage.")
                        .size(small_pt)
                        .color(p.text_muted),
                );
                return;
            }

            ui.horizontal_wrapped(|ui| {
                for target in &privacy_vm.targets {
                    let is_active =
                        privacy_vm.active_plugin_id.as_deref() == Some(target.plugin_id.as_str());
                    let warn_suffix = if target.has_warning { " ⚠" } else { "" };
                    let lbl = format!(
                        "{} ({}){}",
                        target.plugin_name, target.total_cookies, warn_suffix
                    );
                    if ui_settings_toggle_button(ui, &lbl, is_active, p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::SelectCookieInspectorPlugin(
                            target.plugin_id.clone(),
                        ));
                    }
                }
                if let Some(ref pid) = privacy_vm.active_plugin_id
                    && privacy_vm.active_plugin_total_cookies > 0
                    && ui_settings_danger_button(ui, "Clear Plugin Cookies", p).clicked()
                {
                    shell_msgs.push(ShellSettingsMessage::ClearPluginCookies {
                        plugin_id: pid.clone(),
                    });
                }
            });

            if !privacy_vm.domains.is_empty() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for dom in &privacy_vm.domains {
                        let is_active =
                            privacy_vm.active_domain.as_deref() == Some(dom.domain_key.as_str());
                        let flag = if dom.is_cf_challenged {
                            " ⚠ CF"
                        } else if dom.has_unverified_clearance_ua {
                            " ⚠ UA"
                        } else {
                            ""
                        };
                        let lbl = format!("{} ({}){}", dom.domain_key, dom.cookie_count, flag);
                        if ui_settings_toggle_button(ui, &lbl, is_active, p).clicked() {
                            shell_msgs.push(ShellSettingsMessage::SelectCookieInspectorDomain(
                                dom.domain_key.clone(),
                            ));
                        }
                    }
                });
            }

            if let (Some(pid), Some(dom)) =
                (&privacy_vm.active_plugin_id, &privacy_vm.active_domain)
            {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                ui.horizontal_wrapped(|ui| {
                    ui_settings_pill(ui, dom, p);
                    if privacy_vm.active_domain_is_cf_challenged {
                        let _ = ui_settings_colored_pill(
                            ui,
                            "⚠ CF Challenge",
                            small_pt,
                            p.bg_input,
                            Stroke::new(1.0, p.danger),
                            p.danger,
                        );
                    }
                    if privacy_vm.active_domain_has_unverified_clearance_ua {
                        let _ = ui_settings_colored_pill(
                            ui,
                            "⚠ Unmatched UA",
                            small_pt,
                            p.bg_input,
                            Stroke::new(1.0, p.accent_orange),
                            p.accent_orange,
                        );
                    } else if privacy_vm.active_domain_has_custom_ua {
                        let _ = ui_settings_colored_pill(
                            ui,
                            "✓ Bound User-Agent",
                            small_pt,
                            p.bg_input,
                            Stroke::new(1.0, p.accent_green),
                            p.accent_green,
                        );
                    } else {
                        ui_settings_pill(ui, "Global Default User-Agent", p);
                    }
                });

                if privacy_vm.active_domain_has_unverified_clearance_ua {
                    ui.add_space(6.0);
                    Frame::NONE
                        .fill(p.bg_input)
                        .stroke(Stroke::new(1.0, p.accent_orange))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "⚠ cf_clearance is stored for {dom} without a matched browser User-Agent. Cloudflare binds cf_clearance to the exact User-Agent that solved the challenge — set this domain's User-Agent below or re-import via Copy as cURL or Import from Local Browser."
                                ))
                                .size(small_pt)
                                .color(p.accent_orange),
                            );
                        });
                }

                ui.add_space(6.0);
                ui_settings_row(
                    ui,
                    "Domain HTTP User-Agent",
                    Some("Overrides the global User-Agent strictly for requests to this domain."),
                    detail_width,
                    p,
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let mut dom_ua = privacy_vm.active_domain_user_agent_draft.clone();
                            let w = if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
                                (ui.available_width() - 72.0).max(150.0)
                            } else {
                                260.0
                            };
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut dom_ua)
                                        .id_salt(("bough_domain_ua_input", pid, dom))
                                        .hint_text("Uses global default HTTP User-Agent")
                                        .desired_width(w),
                                )
                                .changed()
                            {
                                shell_msgs.push(ShellSettingsMessage::SetCookieDomainUserAgent {
                                    plugin_id: pid.clone(),
                                    domain_key: dom.clone(),
                                    user_agent: dom_ua,
                                });
                            }
                            if (privacy_vm.active_domain_has_custom_ua
                                || !privacy_vm.active_domain_user_agent_draft.is_empty())
                                && ui_settings_reset_chip(ui, "Clear UA", p).clicked()
                            {
                                shell_msgs.push(
                                    ShellSettingsMessage::ClearCookieDomainUserAgent {
                                        plugin_id: pid.clone(),
                                        domain_key: dom.clone(),
                                    },
                                );
                            }
                        });
                    },
                );

                ui.add_space(8.0);
                if privacy_vm.cookies.is_empty() {
                    ui.label(
                        RichText::new(format!("No cookies stored for {dom}."))
                            .size(small_pt)
                            .color(p.text_muted),
                    );
                } else {
                    for cookie in &privacy_vm.cookies {
                        Frame::NONE
                            .fill(p.bg_surface)
                            .stroke(Stroke::new(1.0, p.border_subtle))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(&cookie.name)
                                            .size(body_pt)
                                            .strong()
                                            .color(p.text_primary),
                                    );
                                    ui.label(
                                        RichText::new(&cookie.value_preview)
                                            .size(small_pt)
                                            .color(p.text_muted),
                                    );
                                    if cookie.path != "/" {
                                        ui_settings_pill(ui, &cookie.path, p);
                                    }
                                    if ui_settings_toggle_button(
                                        ui,
                                        cookie.class.label(),
                                        cookie.class == CookieClass::Access,
                                        p,
                                    )
                                    .clicked()
                                    {
                                        shell_msgs.push(ShellSettingsMessage::ToggleCookieClass {
                                            plugin_id: pid.clone(),
                                            domain_key: dom.clone(),
                                            cookie_name: cookie.name.clone(),
                                        });
                                    }
                                    if cookie.is_expired {
                                        let _ = ui_settings_colored_pill(
                                            ui,
                                            "⚠ Expired",
                                            small_pt,
                                            p.bg_input,
                                            Stroke::new(1.0, p.danger),
                                            p.danger,
                                        );
                                    } else {
                                        ui_settings_pill(ui, &cookie.expiry_label, p);
                                    }
                                    if ui_settings_reset_chip(ui, "✕", p).clicked() {
                                        shell_msgs.push(ShellSettingsMessage::DeleteStoredCookie {
                                            plugin_id: pid.clone(),
                                            domain_key: dom.clone(),
                                            cookie_name: cookie.name.clone(),
                                        });
                                    }
                                });
                            });
                        ui.add_space(4.0);
                    }
                }

                if !privacy_vm.cookies.is_empty() || privacy_vm.active_domain_has_custom_ua {
                    ui.add_space(4.0);
                    if ui_settings_button(ui, "Clear Domain", p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::ClearCookieDomain {
                            plugin_id: pid.clone(),
                            domain_key: dom.clone(),
                        });
                    }
                }
            }
        },
    );
    ui.add_space(14.0);

    // 4. Fallback External Browser Command Card
    let _ = ui_settings_card(
        ui,
        "Fallback External Browser Command",
        Some(
            "Used when opening unclaimed links and prevents recursive OS default-browser loops when Bough handles HTTP links.",
        ),
        None,
        p,
        |ui| {
            ui_settings_row(
                ui,
                "Browser Command",
                Some("Optional explicit command (for example: firefox or chromium %u)."),
                detail_width,
                p,
                |ui| {
                    let mut buf = settings.fallback_browser_draft().to_string();
                    let w = if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
                        ui.available_width()
                    } else {
                        280.0
                    };
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut buf)
                                .id_salt("bough_fallback_browser_input")
                                .hint_text("e.g. firefox --new-tab %u")
                                .desired_width(w),
                        )
                        .changed()
                    {
                        shell_msgs.push(ShellSettingsMessage::SetFallbackBrowser(buf));
                    }
                },
            );
        },
    );
    ui.add_space(14.0);

    // 5. Closed Tabs & Windows History Card
    let _ = ui_settings_card(
        ui,
        "Closed Tabs & Windows History",
        Some(
            "Private tabs and private windows never touch disk and automatically purge RAM caches when closed.",
        ),
        None,
        p,
        |ui| {
            ui_settings_row(
                ui,
                "Recently Closed History",
                Some("Clears recently closed tabs and windows from the current session."),
                detail_width,
                p,
                |ui| {
                    if ui_settings_button(ui, "Clear Closed History", p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::ClearClosedHistory);
                    }
                },
            );
        },
    );
}

fn ui_plugins_section(
    ui: &mut egui::Ui,
    plugins: &[PluginSettingsSummary],
    detail_width: f32,
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
) {
    ui.label(
        RichText::new("Installed Plugins & URL Routing Priority")
            .size(16.0)
            .strong()
            .color(p.text_primary),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Enabled plugins are queried from top to bottom when routing URLs. Disabling a plugin preserves its open tabs non-destructively as dormant tabs.",
        )
        .size(12.0)
        .color(p.text_secondary),
    );
    ui.add_space(12.0);

    let stack = detail_width < 520.0;
    for (idx, plug) in plugins.iter().enumerate() {
        let first_sec = plug
            .sections
            .first()
            .map(|(sid, _)| format!("{}:{}", plug.plugin_id, sid));
        let status_badge = if plug.enabled { "Enabled" } else { "Disabled" };
        let badge_color = if plug.enabled {
            p.accent_green
        } else {
            p.text_muted
        };

        let _ = ui_settings_card(
            ui,
            &format!("#{} {}", idx + 1, plug.plugin_name),
            None,
            None,
            p,
            |ui| {
                let render_actions =
                    |ui: &mut egui::Ui, shell_msgs: &mut Vec<ShellSettingsMessage>| {
                        if idx > 0 && ui_settings_button(ui, "↑", p).clicked() {
                            shell_msgs.push(ShellSettingsMessage::MovePluginPriority {
                                plugin_id: plug.plugin_id.clone(),
                                up: true,
                            });
                        }
                        if idx + 1 < plugins.len() && ui_settings_button(ui, "↓", p).clicked() {
                            shell_msgs.push(ShellSettingsMessage::MovePluginPriority {
                                plugin_id: plug.plugin_id.clone(),
                                up: false,
                            });
                        }
                        if let Some(ref sec_key) = first_sec
                            && plug.enabled
                            && ui_settings_button(ui, "Configure", p).clicked()
                        {
                            shell_msgs.push(ShellSettingsMessage::SelectSection(sec_key.clone()));
                        }
                        let toggle_lbl = if plug.enabled { "Disable" } else { "Enable" };
                        if ui_settings_button(ui, toggle_lbl, p).clicked() {
                            shell_msgs.push(ShellSettingsMessage::TogglePluginEnabled {
                                plugin_id: plug.plugin_id.clone(),
                                enabled: !plug.enabled,
                            });
                        }
                    };

                if stack {
                    ui.label(
                        RichText::new(format!("({}) — {status_badge}", plug.plugin_id))
                            .size(12.0)
                            .color(badge_color),
                    );
                    ui.label(
                        RichText::new(&plug.description)
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| render_actions(ui, shell_msgs));
                } else {
                    ui.horizontal(|ui| {
                        let max_left = (ui.available_width() - 220.0).max(140.0);
                        ui.vertical(|ui| {
                            ui.set_max_width(max_left);
                            ui.label(
                                RichText::new(format!("({}) — {status_badge}", plug.plugin_id))
                                    .size(12.0)
                                    .color(badge_color),
                            );
                            ui.label(
                                RichText::new(&plug.description)
                                    .size(12.0)
                                    .color(p.text_secondary),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.horizontal_wrapped(|ui| render_actions(ui, shell_msgs));
                        });
                    });
                }
            },
        );
        ui.add_space(12.0);
    }
}

fn ui_backup_section(
    ui: &mut egui::Ui,
    settings: &bough_runtime::SettingsController,
    p: &AppPalette,
    shell_msgs: &mut Vec<ShellSettingsMessage>,
) {
    let profile = settings.profile();
    let default_backup_str = profile
        .default_settings_backup_path()
        .to_string_lossy()
        .into_owned();
    let show_backup_reset = settings.backup_path_draft().trim() != default_backup_str;

    let _ = ui_settings_card(
        ui,
        "Export & Import Settings Bundle",
        Some(
            "Saves or restores Browser Shell preferences and every registered plugin's configuration in a single portable JSON file. Authentication cookies, open tab sessions, and downloaded archives are never exported or overwritten.",
        ),
        None,
        p,
        |ui| {
            let ix = ui_settings_path_row_controls(
                ui,
                "backup_bundle_path",
                "Settings Bundle Backup File",
                None,
                "Path to settings-backup.json...",
                settings.backup_path_draft(),
                &default_backup_str,
                false,
                false,
                false,
                true,
                true,
                show_backup_reset,
                p,
            );
            if let Some(d) = ix.edited_draft {
                shell_msgs.push(ShellSettingsMessage::BackupPathChanged(d));
            }
            if ix.browse_clicked {
                shell_msgs.push(ShellSettingsMessage::BrowseSettingsBackupFile);
            }
            if ix.open_folder_clicked {
                shell_msgs.push(ShellSettingsMessage::OpenBackupFolder);
            }
            if ix.reset_clicked {
                shell_msgs.push(ShellSettingsMessage::ResetSettingsBackupPath);
            }

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui_settings_button(ui, "Export All Settings", p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::ExportAllSettings);
                }
                if ui_settings_button(ui, "Export to File…", p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::BrowseExportSettingsFile);
                }
                if ui_settings_button(ui, "Import All Settings", p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::ImportAllSettings);
                }
                if ui_settings_button(ui, "Import from File…", p).clicked() {
                    shell_msgs.push(ShellSettingsMessage::BrowseImportSettingsFile);
                }
            });
        },
    );
    ui.add_space(14.0);

    let default_config_str = profile.default_config_dir.to_string_lossy().into_owned();
    let default_data_str = profile.default_data_dir.to_string_lossy().into_owned();
    let default_session_str = profile
        .default_session_file_path()
        .to_string_lossy()
        .into_owned();
    let active_config_str = profile.config_dir.to_string_lossy().into_owned();
    let active_data_str = profile.data_dir.to_string_lossy().into_owned();
    let active_session_str = profile.session_file_path().to_string_lossy().into_owned();

    let is_config_custom = profile.config_dir != profile.default_config_dir;
    let is_data_custom = profile.data_dir != profile.default_data_dir;
    let is_session_custom = profile.custom_session_file.is_some();

    let cfg_draft = settings.profile_path_draft(ProfilePathKind::ConfigDir);
    let data_draft = settings.profile_path_draft(ProfilePathKind::DataDir);
    let sess_draft = settings.profile_path_draft(ProfilePathKind::SessionFile);

    let show_config_reset = is_config_custom || cfg_draft.trim() != default_config_str;
    let show_data_reset = is_data_custom || data_draft.trim() != default_data_str;
    let show_session_reset = is_session_custom || sess_draft.trim() != default_session_str;

    let _ = ui_settings_card(
        ui,
        "Active Profile Paths",
        Some(
            "Configure where Browser Shell preferences, plugin data, and Tree Style Tab sessions are stored for this profile.",
        ),
        None,
        p,
        |ui| {
            let ix_cfg = ui_settings_path_row_controls(
                ui,
                "profile_cfg_dir",
                "Config Directory",
                None,
                "Path to config directory...",
                cfg_draft,
                &active_config_str,
                is_config_custom,
                true,
                false,
                true,
                true,
                show_config_reset,
                p,
            );
            if let Some(d) = ix_cfg.edited_draft {
                shell_msgs.push(ShellSettingsMessage::ProfileConfigDirChanged(d));
            }
            if ix_cfg.save_clicked {
                shell_msgs.push(ShellSettingsMessage::SaveProfileConfigDir);
            }
            if ix_cfg.browse_clicked {
                shell_msgs.push(ShellSettingsMessage::BrowseProfileConfigDir);
            }
            if ix_cfg.open_folder_clicked {
                shell_msgs.push(ShellSettingsMessage::OpenProfileConfigFolder);
            }
            if ix_cfg.reset_clicked {
                shell_msgs.push(ShellSettingsMessage::ResetProfileConfigDir);
            }

            ui.add_space(10.0);
            let ix_data = ui_settings_path_row_controls(
                ui,
                "profile_data_dir",
                "Data Directory",
                None,
                "Path to data directory...",
                data_draft,
                &active_data_str,
                is_data_custom,
                true,
                false,
                true,
                true,
                show_data_reset,
                p,
            );
            if let Some(d) = ix_data.edited_draft {
                shell_msgs.push(ShellSettingsMessage::ProfileDataDirChanged(d));
            }
            if ix_data.save_clicked {
                shell_msgs.push(ShellSettingsMessage::SaveProfileDataDir);
            }
            if ix_data.browse_clicked {
                shell_msgs.push(ShellSettingsMessage::BrowseProfileDataDir);
            }
            if ix_data.open_folder_clicked {
                shell_msgs.push(ShellSettingsMessage::OpenProfileDataFolder);
            }
            if ix_data.reset_clicked {
                shell_msgs.push(ShellSettingsMessage::ResetProfileDataDir);
            }

            ui.add_space(10.0);
            let ix_sess = ui_settings_path_row_controls(
                ui,
                "profile_session_file",
                "Session File",
                None,
                "Path to tab_tree_session.json...",
                sess_draft,
                &active_session_str,
                is_session_custom,
                true,
                false,
                true,
                true,
                show_session_reset,
                p,
            );
            if let Some(d) = ix_sess.edited_draft {
                shell_msgs.push(ShellSettingsMessage::ProfileSessionFileChanged(d));
            }
            if ix_sess.save_clicked {
                shell_msgs.push(ShellSettingsMessage::SaveProfileSessionFile);
            }
            if ix_sess.browse_clicked {
                shell_msgs.push(ShellSettingsMessage::BrowseProfileSessionFile);
            }
            if ix_sess.open_folder_clicked {
                shell_msgs.push(ShellSettingsMessage::OpenProfileSessionFolder);
            }
            if ix_sess.reset_clicked {
                shell_msgs.push(ShellSettingsMessage::ResetProfileSessionFile);
            }
        },
    );
    ui.add_space(14.0);

    let is_confirming_all = matches!(
        settings.pending_reset(),
        Some(PendingSettingsReset::AllSettings)
    );
    let _ = ui_settings_card(
        ui,
        "Reset All Settings to Default",
        Some(
            "Restores factory defaults across Browser Shell themes, keybindings, plugin routing, profile paths, and all registered plugin settings immediately. Cookies, open tabs, and local archives are preserved.",
        ),
        None,
        p,
        |ui| {
            if is_confirming_all {
                ui.label(
                    RichText::new(
                        "Confirm resetting all Browser Shell and plugin settings to factory defaults?",
                    )
                    .size(13.0)
                    .color(p.danger),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui_settings_danger_button(ui, "Confirm Reset All", p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::ConfirmPendingReset);
                    }
                    if ui_settings_button(ui, "Cancel", p).clicked() {
                        shell_msgs.push(ShellSettingsMessage::CancelPendingReset);
                    }
                });
            } else if ui_settings_danger_button(ui, "Reset All Settings to Default", p).clicked() {
                shell_msgs.push(ShellSettingsMessage::RequestResetAllSettings);
            }
        },
    );
}
