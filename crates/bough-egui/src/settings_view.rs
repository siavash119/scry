//! Shell & plugin settings surface (`SettingsWindow` and `bough://settings` `SettingsTab`).
//! Ticket `01` provides section navigation + core Appearance/Plugin controls; Ticket `02` expands
//! full shell sections and all 10 `SettingsControlSpec<M>` variants here.

use bough_core::ThemePreset;
use bough_runtime::{
    SettingsControlSpec, SettingsEvent, ShellSettingsMessage, ordered_settings_sections,
};
use egui::{CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke};

use crate::shell::BrowserShell;
use crate::theme::AppPalette;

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
    let sections = ordered_settings_sections(is_standalone, &summaries);

    let mut select_sec: Option<String> = None;
    let mut shell_msgs: Vec<ShellSettingsMessage> = Vec::new();
    let mut plugin_msgs = Vec::new();

    egui::Panel::left(egui::Id::unique(("bough_settings_nav", from_window)))
        .resizable(false)
        .exact_size(190.0)
        .frame(
            Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .inner_margin(Margin::same(10)),
        )
        .show(ui, |nav_ui| {
            nav_ui.label(
                RichText::new("Settings")
                    .size(16.0)
                    .strong()
                    .color(p.text_primary),
            );
            nav_ui.add_space(8.0);
            for sec_id in &sections {
                let sec_label = format_section_nav_label(sec_id, &summaries);
                let is_sel = sec_id == active_section;
                let txt = if is_sel {
                    RichText::new(sec_label).color(p.accent).strong()
                } else {
                    RichText::new(sec_label).color(p.text_secondary)
                };
                if nav_ui.selectable_label(is_sel, txt).clicked() {
                    select_sec = Some(sec_id.clone());
                }
            }
        });

    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(p.bg_base).inner_margin(Margin::same(16)))
        .show(ui, |body_ui| {
            ScrollArea::vertical()
                .id_salt(("bough_settings_body", from_window, active_section))
                .auto_shrink([false, false])
                .show(body_ui, |ui| {
                    if active_section == "appearance" {
                        ui.label(
                            RichText::new("Appearance")
                                .size(18.0)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            for preset in ThemePreset::ALL {
                                let is_cur = shell.settings.theme == preset.id();
                                if ui.selectable_label(is_cur, preset.label()).clicked() {
                                    shell_msgs.push(ShellSettingsMessage::SetGlobalTheme(
                                        preset.id().to_string(),
                                    ));
                                }
                            }
                        });
                        ui.add_space(8.0);
                        let mut lock_sb = shell.settings.keep_sidebar_global_theme;
                        if ui
                            .checkbox(
                                &mut lock_sb,
                                "Lock sidebar to global theme across plugin overrides",
                            )
                            .changed()
                        {
                            shell_msgs
                                .push(ShellSettingsMessage::ToggleKeepSidebarGlobal(lock_sb));
                        }
                    } else if let Some(spec) = shell.router.plugin_settings_section_spec(
                        active_section,
                        &shell.settings,
                        is_standalone,
                    ) {
                        for card in &spec.cards {
                            Frame::NONE
                                .fill(p.bg_surface)
                                .stroke(Stroke::new(1.0, p.border_color))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::same(14))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(&card.title)
                                            .size(15.0)
                                            .strong()
                                            .color(p.text_primary),
                                    );
                                    if let Some(ref sub) = card.subtitle {
                                        ui.label(
                                            RichText::new(sub).size(12.0).color(p.text_muted),
                                        );
                                    }
                                    ui.add_space(8.0);
                                    for ctrl in &card.controls {
                                        match ctrl {
                                            SettingsControlSpec::Toggle {
                                                label,
                                                value,
                                                on_toggle,
                                                ..
                                            } => {
                                                let mut v = *value;
                                                if ui.checkbox(&mut v, label).changed() {
                                                    plugin_msgs.push(on_toggle(v));
                                                }
                                            }
                                            SettingsControlSpec::TextInput {
                                                label,
                                                value,
                                                placeholder,
                                                on_input,
                                                ..
                                            } => {
                                                ui.horizontal(|ui| {
                                                    ui.label(label);
                                                    let mut draft = value.clone();
                                                    if ui
                                                        .add(
                                                            egui::TextEdit::singleline(&mut draft)
                                                                .hint_text(placeholder),
                                                        )
                                                        .changed()
                                                    {
                                                        plugin_msgs.push(on_input(draft));
                                                    }
                                                });
                                            }
                                            _ => {}
                                        }
                                    }
                                });
                            ui.add_space(10.0);
                        }
                    } else {
                        ui.label(
                            RichText::new(format!("Section: {active_section}"))
                                .size(16.0)
                                .strong()
                                .color(p.text_primary),
                        );
                    }
                });
        });

    if let Some(sec) = select_sec {
        shell_msgs.push(ShellSettingsMessage::SelectSection(sec));
    }
    for msg in shell_msgs {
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
}

fn format_section_nav_label(
    sec_id: &str,
    summaries: &[bough_runtime::PluginSettingsSummary],
) -> String {
    match sec_id {
        "appearance" => "Appearance".to_string(),
        "keybindings" => "Keybindings".to_string(),
        "privacy" => "Privacy & Links".to_string(),
        "plugins" => "Plugins".to_string(),
        "backup" => "Profile & Backup".to_string(),
        other => {
            if let Some((pid, sub)) = other.split_once(':')
                && let Some(plug) = summaries.iter().find(|p| p.plugin_id == pid)
            {
                let sub_lbl = plug
                    .sections
                    .iter()
                    .find(|(id, _)| id == sub)
                    .map(|(_, l)| l.as_str())
                    .unwrap_or(sub);
                return format!("{} — {sub_lbl}", plug.plugin_name);
            }
            other.to_string()
        }
    }
}
