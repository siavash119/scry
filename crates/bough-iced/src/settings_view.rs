use bough_core::{
    CustomColors, KeybindCollision, PluginKeybindSpec, ShellCommand, ShellSettings, ThemePreset,
    default_shell_keybinds,
};
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length, Widget};

use crate::input_capture::capture_focused_keyboard;
use crate::page_layout::PageLayout;
use crate::theme::{AppPalette, checkbox_style, text_input_style};
use crate::toolbar::{Toolbar, toolbar_button};

#[derive(Debug, Clone)]
pub struct PluginSettingsSummary {
    pub plugin_id: String,
    pub plugin_name: String,
    pub description: String,
    pub enabled: bool,
    pub sections: Vec<(String, String)>,
    pub keybind_specs: Vec<PluginKeybindSpec>,
}

#[derive(Debug, Clone, Copy)]
pub struct SettingsBackupUiState<'a> {
    pub backup_path: &'a str,
    pub status: Option<&'a (bool, String)>,
    pub confirming_reset_all: bool,
    pub is_standalone_window: bool,
}

#[derive(Debug, Clone)]
pub enum ShellSettingsMessage {
    SelectSection(String),
    CloseSettingsWindow,
    SetGlobalTheme(String),
    SetCustomColorField {
        field: String,
        value: String,
    },
    ToggleKeepSidebarGlobal(bool),
    SetPluginThemeOverride {
        plugin_id: String,
        theme: Option<String>,
    },
    FilterKeybindsChanged(String),
    SetShellKeybind {
        action_name: String,
        raw_csv: String,
    },
    ResetShellKeybind(String),
    SetPluginKeybind {
        plugin_id: String,
        action_id: String,
        raw_csv: String,
    },
    ResetPluginKeybind {
        plugin_id: String,
        action_id: String,
    },
    SetFallbackBrowser(String),
    ClearClosedHistory,
    TogglePluginEnabled {
        plugin_id: String,
        enabled: bool,
    },
    MovePluginPriority {
        plugin_id: String,
        up: bool,
    },
    BackupPathChanged(String),
    BrowseExportSettingsFile,
    BrowseImportSettingsFile,
    ExportAllSettings,
    ImportAllSettings,
    RequestResetAllSettings,
    CancelResetAllSettings,
    ConfirmResetAllSettings,
}

/// Returns the ordered list of left-rail section identifiers for keyboard section cycling.
pub fn ordered_settings_sections(
    is_standalone: bool,
    plugins: &[PluginSettingsSummary],
) -> Vec<String> {
    let mut out = vec![
        "appearance".to_string(),
        "keybindings".to_string(),
        "privacy".to_string(),
    ];
    if !is_standalone {
        out.push("plugins".to_string());
    }
    out.push("backup".to_string());
    for plug in plugins {
        if !plug.enabled || plug.sections.is_empty() {
            continue;
        }
        for (sec_id, _) in &plug.sections {
            out.push(format!("{}:{}", plug.plugin_id, sec_id));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn view_settings_tab<'a, M: Clone + 'static>(
    active_section: &str,
    is_standalone: bool,
    shell_settings: &'a ShellSettings,
    keybind_filter: &str,
    backup_ui: SettingsBackupUiState<'a>,
    plugins: &[PluginSettingsSummary],
    collisions: &[KeybindCollision],
    custom_plugin_body: Option<Element<'a, M>>,
    map_shell_msg: impl Fn(ShellSettingsMessage) -> M + Copy + 'a,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;

    let mut tb = Toolbar::new(palette)
        .title("⚙ Settings")
        .push_pill(active_section_title(active_section, plugins));
    if backup_ui.is_standalone_window {
        tb = tb.push_right(toolbar_button(
            "✕ Close",
            &p,
            map_shell_msg(ShellSettingsMessage::CloseSettingsWindow),
        ));
    }
    let toolbar = tb.view();

    let mut nav_col: iced::widget::Column<Element<'a, M>> = column![].spacing(4).padding(12);
    nav_col = nav_col.push(text("Browser Shell").size(11).color(p.text_muted).boxed());
    nav_col = nav_col.push(section_nav_btn(
        "Appearance",
        active_section == "appearance",
        p,
        map_shell_msg(ShellSettingsMessage::SelectSection("appearance".to_string())),
    ));
    nav_col = nav_col.push(section_nav_btn(
        "Keybindings",
        active_section == "keybindings",
        p,
        map_shell_msg(ShellSettingsMessage::SelectSection(
            "keybindings".to_string(),
        )),
    ));
    nav_col = nav_col.push(section_nav_btn(
        "Session & Privacy",
        active_section == "privacy",
        p,
        map_shell_msg(ShellSettingsMessage::SelectSection("privacy".to_string())),
    ));
    if !is_standalone {
        nav_col = nav_col.push(section_nav_btn(
            "Plugins",
            active_section == "plugins",
            p,
            map_shell_msg(ShellSettingsMessage::SelectSection("plugins".to_string())),
        ));
    }
    nav_col = nav_col.push(section_nav_btn(
        "Backup & Reset",
        active_section == "backup",
        p,
        map_shell_msg(ShellSettingsMessage::SelectSection("backup".to_string())),
    ));

    for plug in plugins {
        if !plug.enabled || plug.sections.is_empty() {
            continue;
        }
        nav_col = nav_col.push(Space::new().height(Length::Fixed(8.0)).boxed());
        nav_col = nav_col.push(
            text(plug.plugin_name.clone())
                .size(11)
                .color(p.text_muted)
                .boxed(),
        );
        for (sec_id, sec_label) in &plug.sections {
            let full_key = format!("{}:{}", plug.plugin_id, sec_id);
            let is_sel = active_section == full_key || active_section == plug.plugin_id;
            nav_col = nav_col.push(section_nav_btn(
                sec_label.clone(),
                is_sel,
                p,
                map_shell_msg(ShellSettingsMessage::SelectSection(full_key)),
            ));
        }
    }

    let left_nav = container(
        scrollable(nav_col)
            .auto_scroll(true)
            .height(Length::Fill)
            .width(Length::Fill),
    )
    .width(Length::Fixed(210.0))
    .height(Length::Fill)
    .style(move |_theme| iced::widget::container::Style {
        background: Some(p.bg_surface.into()),
        border: iced::Border {
            color: p.border_subtle,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    })
    .boxed();

    let right_pane: Element<'a, M> = if let Some(custom) = custom_plugin_body {
        container(custom)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(16)
            .boxed()
    } else {
        let inner_shell: Element<'a, ShellSettingsMessage> = match active_section {
            "keybindings" => view_keybindings_section(
                shell_settings,
                keybind_filter,
                plugins,
                collisions,
                palette,
            ),
            "privacy" => view_privacy_section(shell_settings, palette),
            "plugins" if !is_standalone => view_plugins_section(plugins, palette),
            "backup" => view_backup_section(backup_ui, palette),
            _ => view_appearance_section(is_standalone, shell_settings, plugins, palette),
        };
        capture_focused_keyboard(inner_shell.map(map_shell_msg).boxed())
    };

    let split = row![left_nav, right_pane]
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed();

    PageLayout::view(toolbar, split, palette)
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
                for (sid, slabel) in &plug.sections {
                    let full = format!("{}:{}", plug.plugin_id, sid);
                    if other == full || other == plug.plugin_id {
                        return format!("{} — {}", plug.plugin_name, slabel);
                    }
                }
            }
            "Appearance".to_string()
        }
    }
}

fn section_nav_btn<'a, M: Clone + 'static>(
    label: impl Into<String>,
    is_active: bool,
    p: AppPalette,
    on_press: M,
) -> Element<'a, M> {
    button(text(label.into()).size(13).color(p.text_primary))
        .width(Length::Fill)
        .padding([7, 10])
        .style(move |_theme, status| iced::widget::button::Style {
            background: Some(
                if is_active {
                    p.accent
                } else if matches!(status, iced::widget::button::Status::Hovered) {
                    p.bg_card_hover
                } else {
                    iced::Color::TRANSPARENT
                }
                .into(),
            ),
            border: iced::Border {
                color: if is_active {
                    p.accent
                } else {
                    iced::Color::TRANSPARENT
                },
                width: 1.0,
                radius: 5.0.into(),
            },
            text_color: p.text_primary,
            ..Default::default()
        })
        .on_press(on_press)
        .boxed()
}

fn view_appearance_section<'a>(
    is_standalone: bool,
    shell_settings: &'a ShellSettings,
    plugins: &[PluginSettingsSummary],
    palette: &AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let p = *palette;
    let mut col: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
        column![].spacing(14).padding(20);

    col = col.push(
        text("Global Shell Theme")
            .size(16)
            .color(p.text_primary)
            .boxed(),
    );

    let mut preset_row: iced::widget::Row<Element<'a, ShellSettingsMessage>> =
        row![].spacing(6).align_y(Alignment::Center);
    for &preset in ThemePreset::ALL {
        let active = shell_settings.theme.eq_ignore_ascii_case(preset.id());
        preset_row = preset_row.push(theme_chip(
            preset.label(),
            active,
            p,
            ShellSettingsMessage::SetGlobalTheme(preset.id().to_string()),
        ));
    }
    let is_custom = shell_settings.theme.eq_ignore_ascii_case("custom");
    preset_row = preset_row.push(theme_chip(
        "Custom",
        is_custom,
        p,
        ShellSettingsMessage::SetGlobalTheme("custom".to_string()),
    ));
    col = col.push(scrollable(preset_row).direction(iced::widget::scrollable::Direction::Horizontal(
        iced::widget::scrollable::Scrollbar::default(),
    )).boxed());

    if is_custom {
        let custom = shell_settings
            .custom_colors
            .clone()
            .unwrap_or_else(|| shell_settings.global_colors());
        let mut custom_col: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
            column![].spacing(6);
        for &(field_key, field_label) in CustomColors::FIELD_NAMES {
            let val = custom.get_field(field_key).unwrap_or("#000000").to_string();
            let fk = field_key.to_string();
            let input = text_input("#rrggbb", val)
                .size(13)
                .padding([5, 8])
                .width(Length::Fixed(140.0))
                .style(move |_theme, status| text_input_style(&p, status))
                .on_input(move |v| ShellSettingsMessage::SetCustomColorField {
                    field: fk.clone(),
                    value: v,
                });
            custom_col = custom_col.push(
                row![
                    text(field_label)
                        .size(13)
                        .color(p.text_secondary)
                        .width(Length::Fixed(210.0)),
                    input,
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .boxed(),
            );
        }
        col = col.push(card_box(custom_col.boxed(), p));
    }

    if !is_standalone && !plugins.is_empty() {
        col = col.push(Space::new().height(Length::Fixed(6.0)).boxed());
        col = col.push(
            text("Per-Plugin Theme Overrides")
                .size(16)
                .color(p.text_primary)
                .boxed(),
        );
        col = col.push(
            checkbox(shell_settings.keep_sidebar_global_theme)
                .label("Keep sidebar on global theme when viewing plugin tabs")
                .size(15)
                .text_size(13)
                .style(move |_theme, status| checkbox_style(&p, status))
                .on_toggle(ShellSettingsMessage::ToggleKeepSidebarGlobal)
                .boxed(),
        );

        for plug in plugins {
            let pid = plug.plugin_id.clone();
            let current_override = shell_settings
                .plugin_themes
                .get(&plug.plugin_id)
                .map(|o| o.theme.as_str());

            let mut ov_row: iced::widget::Row<Element<'a, ShellSettingsMessage>> =
                row![].spacing(6).align_y(Alignment::Center);
            ov_row = ov_row.push(theme_chip(
                "Use Global",
                current_override.is_none(),
                p,
                ShellSettingsMessage::SetPluginThemeOverride {
                    plugin_id: pid.clone(),
                    theme: None,
                },
            ));
            for &preset in ThemePreset::ALL {
                let is_sel =
                    current_override.is_some_and(|cur| cur.eq_ignore_ascii_case(preset.id()));
                ov_row = ov_row.push(theme_chip(
                    preset.label(),
                    is_sel,
                    p,
                    ShellSettingsMessage::SetPluginThemeOverride {
                        plugin_id: pid.clone(),
                        theme: Some(preset.id().to_string()),
                    },
                ));
            }
            let plug_card = column![
                text(format!("{} ({})", plug.plugin_name, plug.plugin_id))
                    .size(14)
                    .color(p.text_primary),
                scrollable(ov_row).direction(iced::widget::scrollable::Direction::Horizontal(
                    iced::widget::scrollable::Scrollbar::default(),
                )),
            ]
            .spacing(8);
            col = col.push(card_box(plug_card.boxed(), p));
        }
    }

    scrollable(col)
        .auto_scroll(true)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

fn view_keybindings_section<'a>(
    shell_settings: &'a ShellSettings,
    keybind_filter: &str,
    plugins: &[PluginSettingsSummary],
    collisions: &[KeybindCollision],
    palette: &AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let p = *palette;
    let filter_lower = keybind_filter.trim().to_lowercase();
    let defaults = default_shell_keybinds();

    let mut col: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
        column![].spacing(12).padding(20);

    let search_box = text_input("Filter keybind actions...", keybind_filter.to_string())
        .size(13)
        .padding([6, 10])
        .width(Length::Fixed(320.0))
        .style(move |_theme, status| text_input_style(&p, status))
        .on_input(ShellSettingsMessage::FilterKeybindsChanged);

    col = col.push(
        row![
            text("Keyboard Shortcuts").size(16).color(p.text_primary),
            Space::new().width(Length::Fill),
            search_box,
        ]
        .align_y(Alignment::Center)
        .boxed(),
    );

    if !collisions.is_empty() {
        let warn_msg = format!(
            "⚠ {} plugin keybinding(s) overlap with Browser Shell shortcuts (shell shortcuts take priority unless rebound).",
            collisions.len()
        );
        col = col.push(
            container(text(warn_msg).size(12).color(p.text_primary))
                .padding([8, 12])
                .width(Length::Fill)
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.accent_orange.into()),
                    border: iced::Border {
                        radius: 6.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .boxed(),
        );
    }

    // 1. Browser Shell Keybinds
    let mut shell_rows: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
        column![text("Browser Shell").size(14).color(p.accent).boxed()].spacing(6);
    for &cmd in ShellCommand::ALL {
        let act_name = cmd.action_name();
        let desc = cmd.description();
        if !filter_lower.is_empty()
            && !act_name.to_lowercase().contains(&filter_lower)
            && !desc.to_lowercase().contains(&filter_lower)
        {
            continue;
        }
        let current_vec = shell_settings
            .shell_keybinds
            .get(act_name)
            .or_else(|| defaults.get(act_name));
        let csv = current_vec
            .map(|v| v.join(", "))
            .unwrap_or_default();
        let act_owned = act_name.to_string();
        let act_reset = act_name.to_string();

        let input = text_input("Unbound", csv)
            .size(12)
            .padding([5, 8])
            .width(Length::Fixed(240.0))
            .style(move |_theme, status| text_input_style(&p, status))
            .on_input(move |v| ShellSettingsMessage::SetShellKeybind {
                action_name: act_owned.clone(),
                raw_csv: v,
            });

        shell_rows = shell_rows.push(
            row![
                text(desc)
                    .size(13)
                    .color(p.text_primary)
                    .width(Length::Fill),
                input,
                toolbar_button("Reset", &p, ShellSettingsMessage::ResetShellKeybind(act_reset)),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .boxed(),
        );
    }
    col = col.push(card_box(shell_rows.boxed(), p));

    // 2. Per-Plugin Keybinds (supporting multi-key sequences like `g g`)
    for plug in plugins {
        if plug.keybind_specs.is_empty() {
            continue;
        }
        let plug_overrides = shell_settings.plugin_keybinds.get(&plug.plugin_id);
        let mut plug_rows: iced::widget::Column<Element<'a, ShellSettingsMessage>> = column![
            text(format!("{} Shortcuts (supports multi-key sequences like 'g g')", plug.plugin_name))
                .size(14)
                .color(p.accent)
                .boxed()
        ]
        .spacing(6);

        let mut any_shown = false;
        for spec in &plug.keybind_specs {
            if !filter_lower.is_empty()
                && !spec.action_id.to_lowercase().contains(&filter_lower)
                && !spec.label.to_lowercase().contains(&filter_lower)
            {
                continue;
            }
            any_shown = true;
            let seqs = plug_overrides
                .and_then(|m| m.get(&spec.action_id))
                .unwrap_or(&spec.default_sequences);
            let csv = seqs.join(", ");
            let pid_in = plug.plugin_id.clone();
            let aid_in = spec.action_id.clone();
            let pid_rst = plug.plugin_id.clone();
            let aid_rst = spec.action_id.clone();

            let collision_opt = collisions.iter().find(|c| {
                c.plugin_id == plug.plugin_id && c.plugin_action_id == spec.action_id
            });

            let mut label_col: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
                column![text(spec.label.clone()).size(13).color(p.text_primary).boxed()].spacing(2);
            if let Some(col_info) = collision_opt {
                label_col = label_col.push(
                    text(format!(
                        "⚠ Overlaps Shell '{}'",
                        col_info.shell_command.description()
                    ))
                    .size(11)
                    .color(p.accent_orange)
                    .boxed(),
                );
            }

            let input = text_input("Unbound", csv)
                .size(12)
                .padding([5, 8])
                .width(Length::Fixed(240.0))
                .style(move |_theme, status| text_input_style(&p, status))
                .on_input(move |v| ShellSettingsMessage::SetPluginKeybind {
                    plugin_id: pid_in.clone(),
                    action_id: aid_in.clone(),
                    raw_csv: v,
                });

            plug_rows = plug_rows.push(
                row![
                    container(label_col).width(Length::Fill),
                    input,
                    toolbar_button(
                        "Reset",
                        &p,
                        ShellSettingsMessage::ResetPluginKeybind {
                            plugin_id: pid_rst,
                            action_id: aid_rst,
                        },
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .boxed(),
            );
        }
        if any_shown {
            col = col.push(card_box(plug_rows.boxed(), p));
        }
    }

    scrollable(col)
        .auto_scroll(true)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

fn view_privacy_section<'a>(
    shell_settings: &'a ShellSettings,
    palette: &AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let p = *palette;
    let fallback_val = shell_settings
        .fallback_browser_command
        .clone()
        .unwrap_or_default();

    let browser_card = column![
        text("Fallback External Browser Command")
            .size(15)
            .color(p.text_primary),
        text("Optional explicit browser command (for example: firefox or chromium %u). Used when opening unclaimed links and prevents recursive OS default-browser loops when Bough handles HTTP links.")
            .size(12)
            .color(p.text_secondary),
        text_input("e.g. firefox --new-tab %u", fallback_val)
            .size(13)
            .padding([6, 10])
            .width(Length::Fixed(380.0))
            .style(move |_theme, status| text_input_style(&p, status))
            .on_input(ShellSettingsMessage::SetFallbackBrowser),
    ]
    .spacing(8);

    let history_card = column![
        text("Closed Tabs & Windows History")
            .size(15)
            .color(p.text_primary),
        text("Private tabs and private windows never touch disk and automatically purge RAM caches when closed.")
            .size(12)
            .color(p.text_secondary),
        toolbar_button(
            "Clear Closed History",
            &p,
            ShellSettingsMessage::ClearClosedHistory,
        ),
    ]
    .spacing(8);

    scrollable(
        column![
            card_box(browser_card.boxed(), p),
            card_box(history_card.boxed(), p),
        ]
        .spacing(14)
        .padding(20),
    )
    .auto_scroll(true)
    .width(Length::Fill)
    .height(Length::Fill)
    .boxed()
}

fn view_plugins_section<'a>(
    plugins: &[PluginSettingsSummary],
    palette: &AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let p = *palette;
    let mut col: iced::widget::Column<Element<'a, ShellSettingsMessage>> = column![
        text("Installed Plugins & URL Routing Priority")
            .size(16)
            .color(p.text_primary)
            .boxed(),
        text("Enabled plugins are queried from top to bottom when routing URLs. Disabling a plugin preserves its open tabs non-destructively as dormant tabs.")
            .size(12)
            .color(p.text_secondary)
            .boxed(),
    ]
    .spacing(12)
    .padding(20);

    for (idx, plug) in plugins.iter().enumerate() {
        let pid_toggle = plug.plugin_id.clone();
        let pid_up = plug.plugin_id.clone();
        let pid_down = plug.plugin_id.clone();
        let first_sec = plug
            .sections
            .first()
            .map(|(sid, _)| format!("{}:{}", plug.plugin_id, sid));

        let mut controls: iced::widget::Row<Element<'a, ShellSettingsMessage>> =
            row![].spacing(6).align_y(Alignment::Center);

        if idx > 0 {
            controls = controls.push(toolbar_button(
                "↑",
                &p,
                ShellSettingsMessage::MovePluginPriority {
                    plugin_id: pid_up,
                    up: true,
                },
            ));
        }
        if idx + 1 < plugins.len() {
            controls = controls.push(toolbar_button(
                "↓",
                &p,
                ShellSettingsMessage::MovePluginPriority {
                    plugin_id: pid_down,
                    up: false,
                },
            ));
        }
        if let Some(sec_key) = first_sec
            && plug.enabled
        {
            controls = controls.push(toolbar_button(
                "Configure",
                &p,
                ShellSettingsMessage::SelectSection(sec_key),
            ));
        }

        let toggle_label = if plug.enabled { "Disable" } else { "Enable" };
        let new_enabled = !plug.enabled;
        controls = controls.push(toolbar_button(
            toggle_label,
            &p,
            ShellSettingsMessage::TogglePluginEnabled {
                plugin_id: pid_toggle,
                enabled: new_enabled,
            },
        ));

        let status_badge = if plug.enabled { "Enabled" } else { "Disabled" };
        let card_inner = row![
            column![
                row![
                    text(format!("#{} {}", idx + 1, plug.plugin_name))
                        .size(14)
                        .color(p.text_primary),
                    text(format!("({}) — {}", plug.plugin_id, status_badge))
                        .size(12)
                        .color(if plug.enabled {
                            p.accent_green
                        } else {
                            p.text_muted
                        }),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text(plug.description.clone())
                    .size(12)
                    .color(p.text_secondary),
            ]
            .spacing(4)
            .width(Length::Fill),
            controls,
        ]
        .spacing(12)
        .align_y(Alignment::Center);

        col = col.push(card_box(card_inner.boxed(), p));
    }

    scrollable(col)
        .auto_scroll(true)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

fn view_backup_section<'a>(
    backup_ui: SettingsBackupUiState<'a>,
    palette: &AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let p = *palette;
    let path_str = backup_ui.backup_path.to_string();

    let bundle_card = column![
        text("Export & Import Settings Bundle")
            .size(15)
            .color(p.text_primary),
        text("Saves or restores Browser Shell preferences and every registered plugin's configuration in a single portable JSON file. Authentication cookies, open tab sessions, and downloaded archives are never exported or overwritten.")
            .size(12)
            .color(p.text_secondary),
        text_input("Path to settings-backup.json...", path_str)
            .size(13)
            .padding([6, 10])
            .width(Length::Fill)
            .style(move |_theme, status| text_input_style(&p, status))
            .on_input(ShellSettingsMessage::BackupPathChanged),
        row![
            toolbar_button(
                "Export All Settings",
                &p,
                ShellSettingsMessage::ExportAllSettings,
            ),
            toolbar_button(
                "Export to File…",
                &p,
                ShellSettingsMessage::BrowseExportSettingsFile,
            ),
            toolbar_button(
                "Import All Settings",
                &p,
                ShellSettingsMessage::ImportAllSettings,
            ),
            toolbar_button(
                "Import from File…",
                &p,
                ShellSettingsMessage::BrowseImportSettingsFile,
            ),
        ]
        .spacing(8)
        .wrap(),
    ]
    .spacing(10);

    let reset_controls: Element<'a, ShellSettingsMessage> = if backup_ui.confirming_reset_all {
        column![
            text("Confirm resetting all Browser Shell and plugin settings to factory defaults?")
                .size(13)
                .color(p.danger),
            row![
                danger_button(
                    "Confirm Reset All",
                    p,
                    ShellSettingsMessage::ConfirmResetAllSettings,
                ),
                toolbar_button(
                    "Cancel",
                    &p,
                    ShellSettingsMessage::CancelResetAllSettings,
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(8)
        .boxed()
    } else {
        danger_button(
            "Reset All Settings to Default",
            p,
            ShellSettingsMessage::RequestResetAllSettings,
        )
    };

    let reset_card = column![
        text("Reset All Settings to Default")
            .size(15)
            .color(p.text_primary),
        text("Restores factory defaults across Browser Shell themes, keybindings, plugin routing, and all registered plugin settings immediately. Cookies, open tabs, and local archives are preserved.")
            .size(12)
            .color(p.text_secondary),
        reset_controls,
    ]
    .spacing(10);

    let mut body_col: iced::widget::Column<Element<'a, ShellSettingsMessage>> = column![
        card_box(bundle_card.boxed(), p),
        card_box(reset_card.boxed(), p),
    ]
    .spacing(14)
    .padding(20);

    if let Some((is_err, msg)) = backup_ui.status {
        let status_color = if *is_err { p.danger } else { p.accent_green };
        let banner = container(text(msg.clone()).size(12).color(status_color))
            .width(Length::Fill)
            .padding([10, 14])
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_surface.into()),
                border: iced::Border {
                    color: status_color,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            })
            .boxed();
        body_col = body_col.push(banner);
    }

    scrollable(body_col)
        .auto_scroll(true)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

fn danger_button<'a>(
    label: &'static str,
    p: AppPalette,
    msg: ShellSettingsMessage,
) -> Element<'a, ShellSettingsMessage> {
    button(text(label).size(12).color(p.text_primary))
        .padding([6, 12])
        .style(move |_theme, status| iced::widget::button::Style {
            background: Some(
                if matches!(status, iced::widget::button::Status::Hovered) {
                    p.danger_hover
                } else {
                    p.danger
                }
                .into(),
            ),
            border: iced::Border {
                color: p.danger,
                width: 1.0,
                radius: 4.0.into(),
            },
            text_color: p.text_primary,
            ..Default::default()
        })
        .on_press(msg)
        .boxed()
}

fn theme_chip<'a>(
    label: &'static str,
    is_active: bool,
    p: AppPalette,
    msg: ShellSettingsMessage,
) -> Element<'a, ShellSettingsMessage> {
    button(text(label).size(12).color(p.text_primary))
        .padding([6, 12])
        .style(move |_theme, status| iced::widget::button::Style {
            background: Some(
                if is_active {
                    p.accent
                } else if matches!(status, iced::widget::button::Status::Hovered) {
                    p.bg_card_hover
                } else {
                    p.bg_card
                }
                .into(),
            ),
            border: iced::Border {
                color: if is_active { p.accent } else { p.border_color },
                width: 1.0,
                radius: 5.0.into(),
            },
            text_color: p.text_primary,
            ..Default::default()
        })
        .on_press(msg)
        .boxed()
}

fn card_box<'a, M: 'a>(content: Element<'a, M>, p: AppPalette) -> Element<'a, M> {
    container(content)
        .width(Length::Fill)
        .padding(14)
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_surface.into()),
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        })
        .boxed()
}
