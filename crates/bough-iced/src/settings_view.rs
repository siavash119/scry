use std::collections::HashMap;

use bough_core::{
    CustomColors, KeybindCollision, PluginKeybindSpec, ShellCommand, ShellSettings, ThemePreset,
    default_shell_keybinds, parse_plugin_sequence_csv, parse_shell_chord_csv,
};
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length, Size, Widget};

use crate::input_capture::capture_focused_keyboard;
use crate::page_layout::PageLayout;
pub use crate::plugin::SettingsStatus;
use crate::profile::ShellProfile;
use crate::theme::{
    AppPalette, checkbox_style, hex_to_color, text_input_style, validated_text_input_style,
};
use crate::toolbar::{Toolbar, toolbar_button, toolbar_toggle_button};

/// Settings surface width threshold below which the `210px` left rail collapses into a wrapping top bar.
pub const SETTINGS_TOP_NAV_BREAKPOINT: f32 = 680.0;

/// Fixed height reserved at the bottom of `SettingsWindow` / `SettingsTab` for non-shifting status notifications.
pub const SETTINGS_STATUS_FOOTER_HEIGHT: f32 = 28.0;

#[derive(Debug, Clone)]
pub struct PluginSettingsSummary {
    pub plugin_id: String,
    pub plugin_name: String,
    pub description: String,
    pub enabled: bool,
    pub sections: Vec<(String, String)>,
    pub keybind_specs: Vec<PluginKeybindSpec>,
}

/// Typed status outcome for Settings operations (alias of [`SettingsStatus`]).
pub type SettingsBackupStatus = SettingsStatus;

/// Active two-step confirmation target in `SettingsWindow` or `SettingsTab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingSettingsReset {
    AllSettings,
    PluginSettings {
        plugin_id: String,
        plugin_name: String,
    },
    AllKeybindings,
}

#[derive(Debug, Clone, Copy)]
pub struct SettingsBackupUiState<'a> {
    pub backup_path: &'a str,
    pub status: Option<&'a SettingsBackupStatus>,
    pub confirming_reset_all: bool,
    pub is_standalone_window: bool,
}

/// Complete borrowed view state required to render either `SettingsWindow` or `bough://settings`.
pub struct SettingsViewContext<'a> {
    pub active_section: &'a str,
    pub surface_size: Size,
    pub is_standalone: bool,
    pub active_plugin: Option<(&'a str, &'a str)>,
    pub pending_reset: Option<&'a PendingSettingsReset>,
    pub settings_status: Option<&'a SettingsStatus>,
    pub profile: &'a ShellProfile,
    pub shell_settings: &'a ShellSettings,
    pub config_dir_draft: &'a str,
    pub data_dir_draft: &'a str,
    pub session_file_draft: &'a str,
    pub keybind_filter: &'a str,
    pub custom_color_drafts: &'a HashMap<String, String>,
    pub keybind_drafts: &'a HashMap<String, String>,
    pub fallback_browser_draft: &'a str,
    pub backup_ui: SettingsBackupUiState<'a>,
    pub plugins: &'a [PluginSettingsSummary],
    pub collisions: &'a [KeybindCollision],
}

#[derive(Debug, Clone)]
pub enum ShellSettingsMessage {
    SelectSection(String),
    CloseSettingsWindow,
    DismissSettingsStatus,
    SetGlobalTheme(String),
    LoadPresetIntoGlobalCustom(String),
    SetCustomColorField {
        field: String,
        value: String,
    },
    ToggleKeepSidebarGlobal(bool),
    SetPluginThemeOverride {
        plugin_id: String,
        theme: Option<String>,
    },
    LoadPresetIntoPluginCustom {
        plugin_id: String,
        preset_id: String,
    },
    SetPluginCustomColorField {
        plugin_id: String,
        field: String,
        value: String,
    },
    FilterKeybindsChanged(String),
    SetShellKeybind {
        action_name: String,
        raw_csv: String,
    },
    ResetShellKeybind(String),
    ResetAllShellKeybinds,
    SetPluginKeybind {
        plugin_id: String,
        action_id: String,
        raw_csv: String,
    },
    ResetPluginKeybind {
        plugin_id: String,
        action_id: String,
    },
    ResetAllPluginKeybinds(String),
    RequestResetAllKeybindings,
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
    ProfileConfigDirChanged(String),
    SaveProfileConfigDir,
    BrowseProfileConfigDir,
    OpenProfileConfigFolder,
    ResetProfileConfigDir,
    ProfileDataDirChanged(String),
    SaveProfileDataDir,
    BrowseProfileDataDir,
    OpenProfileDataFolder,
    ResetProfileDataDir,
    ProfileSessionFileChanged(String),
    SaveProfileSessionFile,
    BrowseProfileSessionFile,
    OpenProfileSessionFolder,
    ResetProfileSessionFile,
    RequestResetPluginSettings {
        plugin_id: String,
        plugin_name: String,
    },
    RequestResetAllSettings,
    CancelResetAllSettings,
    ConfirmResetAllSettings,
    CancelPendingReset,
    ConfirmPendingReset,
}

/// Computes the available detail-pane size inside `SettingsWindow` / `SettingsTab` after
/// accounting for either the `210px` left rail (`>= 680px`) or the compact top section bar (`< 680px`)
/// plus the persistent bottom status footer.
pub fn settings_detail_pane_size(surface_size: Size) -> Size {
    if surface_size.width < SETTINGS_TOP_NAV_BREAKPOINT {
        Size::new(
            surface_size.width.max(260.0),
            (surface_size.height - 108.0 - SETTINGS_STATUS_FOOTER_HEIGHT).max(240.0),
        )
    } else {
        Size::new(
            (surface_size.width - 210.0).max(260.0),
            (surface_size.height - 52.0 - SETTINGS_STATUS_FOOTER_HEIGHT).max(240.0),
        )
    }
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

pub fn view_settings_tab<'a, M: Clone + 'static>(
    ctx: SettingsViewContext<'_>,
    custom_plugin_body: Option<Element<'a, M>>,
    map_shell_msg: impl Fn(ShellSettingsMessage) -> M + Copy + 'a,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    let detail_size = settings_detail_pane_size(ctx.surface_size);
    let use_top_nav = ctx.surface_size.width < SETTINGS_TOP_NAV_BREAKPOINT;

    let mut tb = Toolbar::new(palette)
        .title("⚙ Settings")
        .push_pill(active_section_title(ctx.active_section, ctx.plugins));

    if let Some((pid, pname)) = ctx.active_plugin {
        tb = tb.push_right(toolbar_button(
            format!("Reset {pname}…"),
            &p,
            map_shell_msg(ShellSettingsMessage::RequestResetPluginSettings {
                plugin_id: pid.to_string(),
                plugin_name: pname.to_string(),
            }),
        ));
    }
    tb = tb.push_right(toolbar_button(
        "Reset All…",
        &p,
        map_shell_msg(ShellSettingsMessage::RequestResetAllSettings),
    ));
    if ctx.backup_ui.is_standalone_window {
        tb = tb.push_right(toolbar_button(
            "✕ Close",
            &p,
            map_shell_msg(ShellSettingsMessage::CloseSettingsWindow),
        ));
    }
    let toolbar = tb.view();

    let top_confirm_banner: Option<Element<'a, M>> = match ctx.pending_reset {
        Some(PendingSettingsReset::AllSettings) => Some(
            view_inline_confirm_banner(
                "Reset all Browser Shell and plugin settings to factory defaults? Cookies, open tabs, and local archives are preserved.",
                "Confirm Reset All",
                ShellSettingsMessage::ConfirmResetAllSettings,
                ShellSettingsMessage::CancelResetAllSettings,
                p,
            )
            .map(map_shell_msg)
            .boxed(),
        ),
        Some(PendingSettingsReset::PluginSettings { plugin_name, .. }) => Some(
            view_inline_confirm_banner(
                &format!(
                    "Reset {plugin_name} settings, keybindings, and theme override to factory defaults? Cookies, open tabs, and local archives are preserved."
                ),
                "Confirm Plugin Reset",
                ShellSettingsMessage::ConfirmPendingReset,
                ShellSettingsMessage::CancelPendingReset,
                p,
            )
            .map(map_shell_msg)
            .boxed(),
        ),
        _ if ctx.backup_ui.confirming_reset_all => Some(
            view_inline_confirm_banner(
                "Reset all Browser Shell and plugin settings to factory defaults? Cookies, open tabs, and local archives are preserved.",
                "Confirm Reset All",
                ShellSettingsMessage::ConfirmResetAllSettings,
                ShellSettingsMessage::CancelResetAllSettings,
                p,
            )
            .map(map_shell_msg)
            .boxed(),
        ),
        _ => None,
    };

    let right_pane: Element<'a, M> = if let Some(custom) = custom_plugin_body {
        scrollable(container(custom).width(Length::Fill).padding(20))
            .auto_scroll(true)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    } else {
        let inner_shell: Element<'a, ShellSettingsMessage> = match ctx.active_section {
            "keybindings" => view_keybindings_section(&ctx, detail_size.width, palette),
            "privacy" => view_privacy_section(&ctx, detail_size.width, palette),
            "plugins" if !ctx.is_standalone => {
                view_plugins_section(ctx.plugins, detail_size.width, palette)
            }
            "backup" => view_backup_section(&ctx, palette),
            _ => view_appearance_section(&ctx, detail_size.width, palette),
        };
        capture_focused_keyboard(inner_shell.map(map_shell_msg).boxed())
    };

    let main_area: Element<'a, M> = if use_top_nav {
        let top_nav = build_top_nav_bar(
            ctx.active_section,
            ctx.is_standalone,
            ctx.plugins,
            map_shell_msg,
            p,
        );
        column![top_nav, right_pane]
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    } else {
        let left_nav = build_left_rail_nav(
            ctx.active_section,
            ctx.is_standalone,
            ctx.plugins,
            map_shell_msg,
            p,
        );
        row![left_nav, right_pane]
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    };

    let body_with_banner: Element<'a, M> = if let Some(banner) = top_confirm_banner {
        column![banner, main_area]
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    } else {
        main_area
    };

    let effective_status = ctx.settings_status.or(ctx.backup_ui.status);
    let status_footer = view_settings_status_footer(effective_status, map_shell_msg, p);
    let page_body = column![body_with_banner, status_footer]
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed();

    PageLayout::view(toolbar, page_body, palette)
}

fn view_settings_status_footer<'a, M: Clone + 'static>(
    status: Option<&SettingsStatus>,
    map_shell_msg: impl Fn(ShellSettingsMessage) -> M + Copy + 'a,
    p: AppPalette,
) -> Element<'a, M> {
    let inner: Element<'a, M> = if let Some(st) = status {
        let (dot, color) = match st {
            SettingsStatus::Success(_) => ("✓", p.accent_green),
            SettingsStatus::Error(_) => ("⚠", p.danger),
        };
        let msg_box = container(
            text(format!("{dot} {}", st.message()))
                .size(12)
                .color(color)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .width(Length::Fill)
        .clip(true);

        let dismiss_btn = button(
            text("✕")
                .size(11)
                .color(p.text_secondary)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .padding([2, 6])
        .style(move |_theme, btn_status| iced::widget::button::Style {
            background: Some(
                if matches!(btn_status, iced::widget::button::Status::Hovered) {
                    p.bg_card_hover
                } else {
                    p.bg_surface
                }
                .into(),
            ),
            border: iced::Border {
                color: p.border_subtle,
                width: 1.0,
                radius: 3.0.into(),
            },
            text_color: p.text_secondary,
            ..Default::default()
        })
        .on_press(map_shell_msg(ShellSettingsMessage::DismissSettingsStatus));

        row![msg_box, dismiss_btn]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    } else {
        container(
            text("Changes are saved automatically.")
                .size(11)
                .color(p.text_muted)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(Alignment::Center)
        .clip(true)
        .boxed()
    };

    container(inner)
        .width(Length::Fill)
        .height(Length::Fixed(SETTINGS_STATUS_FOOTER_HEIGHT))
        .padding([0, 14])
        .align_y(Alignment::Center)
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_surface.into()),
            border: iced::Border {
                color: p.border_subtle,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .boxed()
}

fn view_inline_confirm_banner<'a>(
    prompt: &str,
    confirm_label: &'static str,
    confirm_msg: ShellSettingsMessage,
    cancel_msg: ShellSettingsMessage,
    p: AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let inner = row![
        text(prompt.to_string()).size(12).color(p.text_primary),
        row![
            danger_button(confirm_label, p, confirm_msg),
            toolbar_button("Cancel", &p, cancel_msg),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .wrap();

    container(inner)
        .width(Length::Fill)
        .padding([8, 14])
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_card.into()),
            border: iced::Border {
                color: p.danger,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .boxed()
}

fn build_left_rail_nav<'a, M: Clone + 'static>(
    active_section: &str,
    is_standalone: bool,
    plugins: &[PluginSettingsSummary],
    map_shell_msg: impl Fn(ShellSettingsMessage) -> M + Copy + 'a,
    p: AppPalette,
) -> Element<'a, M> {
    let mut nav_col: iced::widget::Column<Element<'a, M>> = column![].spacing(4).padding(12);
    nav_col = nav_col.push(text("Browser Shell").size(11).color(p.text_muted).boxed());
    nav_col = nav_col.push(section_nav_btn(
        "Appearance",
        active_section == "appearance",
        p,
        map_shell_msg(ShellSettingsMessage::SelectSection(
            "appearance".to_string(),
        )),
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
        for (idx, (sec_id, sec_label)) in plug.sections.iter().enumerate() {
            let full_key = format!("{}:{}", plug.plugin_id, sec_id);
            let is_sel =
                active_section == full_key || (idx == 0 && active_section == plug.plugin_id);
            nav_col = nav_col.push(section_nav_btn(
                sec_label.clone(),
                is_sel,
                p,
                map_shell_msg(ShellSettingsMessage::SelectSection(full_key)),
            ));
        }
    }

    container(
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
    .boxed()
}

fn build_top_nav_bar<'a, M: Clone + 'static>(
    active_section: &str,
    is_standalone: bool,
    plugins: &[PluginSettingsSummary],
    map_shell_msg: impl Fn(ShellSettingsMessage) -> M + Copy + 'a,
    p: AppPalette,
) -> Element<'a, M> {
    let mut nav_row: iced::widget::Row<Element<'a, M>> =
        row![].spacing(4).align_y(Alignment::Center);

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
        nav_row = nav_row.push(toolbar_toggle_button(
            label,
            active_section == id,
            &p,
            map_shell_msg(ShellSettingsMessage::SelectSection(id.to_string())),
        ));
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
            nav_row = nav_row.push(toolbar_toggle_button(
                chip_label,
                is_sel,
                &p,
                map_shell_msg(ShellSettingsMessage::SelectSection(full_key)),
            ));
        }
    }

    container(nav_row.wrap())
        .width(Length::Fill)
        .padding([8, 12])
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p.bg_surface.into()),
            border: iced::Border {
                color: p.border_subtle,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .boxed()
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
                    p.bg_surface
                }
                .into(),
            ),
            border: iced::Border {
                color: if is_active { p.accent } else { p.bg_surface },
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
    ctx: &SettingsViewContext<'_>,
    detail_width: f32,
    palette: &AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let p = *palette;
    let shell_settings = ctx.shell_settings;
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
        preset_row = preset_row.push(toolbar_toggle_button(
            preset.label(),
            active,
            &p,
            ShellSettingsMessage::SetGlobalTheme(preset.id().to_string()),
        ));
    }
    let is_custom = shell_settings.theme.eq_ignore_ascii_case("custom");
    preset_row = preset_row.push(toolbar_toggle_button(
        "Custom",
        is_custom,
        &p,
        ShellSettingsMessage::SetGlobalTheme("custom".to_string()),
    ));
    col = col.push(preset_row.wrap().boxed());

    if is_custom {
        let custom = shell_settings
            .custom_colors
            .clone()
            .unwrap_or_else(|| shell_settings.global_colors());
        col = col.push(view_custom_colors_editor(
            &custom,
            "global",
            ctx.custom_color_drafts,
            detail_width,
            ShellSettingsMessage::LoadPresetIntoGlobalCustom,
            |field, value| ShellSettingsMessage::SetCustomColorField { field, value },
            p,
        ));
    }

    if !ctx.is_standalone && !ctx.plugins.is_empty() {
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

        for plug in ctx.plugins {
            let pid = plug.plugin_id.clone();
            let current_override = shell_settings.plugin_themes.get(&plug.plugin_id);
            let current_theme = current_override.map(|o| o.theme.as_str());

            let mut ov_row: iced::widget::Row<Element<'a, ShellSettingsMessage>> =
                row![].spacing(6).align_y(Alignment::Center);
            ov_row = ov_row.push(toolbar_toggle_button(
                "Use Global",
                current_theme.is_none(),
                &p,
                ShellSettingsMessage::SetPluginThemeOverride {
                    plugin_id: pid.clone(),
                    theme: None,
                },
            ));
            for &preset in ThemePreset::ALL {
                let is_sel =
                    current_theme.is_some_and(|cur| cur.eq_ignore_ascii_case(preset.id()));
                ov_row = ov_row.push(toolbar_toggle_button(
                    preset.label(),
                    is_sel,
                    &p,
                    ShellSettingsMessage::SetPluginThemeOverride {
                        plugin_id: pid.clone(),
                        theme: Some(preset.id().to_string()),
                    },
                ));
            }
            let plug_is_custom =
                current_theme.is_some_and(|cur| cur.eq_ignore_ascii_case("custom"));
            ov_row = ov_row.push(toolbar_toggle_button(
                "Custom",
                plug_is_custom,
                &p,
                ShellSettingsMessage::SetPluginThemeOverride {
                    plugin_id: pid.clone(),
                    theme: Some("custom".to_string()),
                },
            ));

            let mut plug_card_col: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
                column![
                    text(format!("{} ({})", plug.plugin_name, plug.plugin_id))
                        .size(14)
                        .color(p.text_primary)
                        .boxed(),
                    ov_row.wrap().boxed(),
                ]
                .spacing(10);

            if plug_is_custom {
                let plug_colors = current_override
                    .and_then(|o| o.custom_colors.clone())
                    .unwrap_or_else(|| shell_settings.global_colors());
                let scope_prefix = format!("plugin:{}", plug.plugin_id);
                let pid_load = plug.plugin_id.clone();
                let pid_edit = plug.plugin_id.clone();
                plug_card_col = plug_card_col.push(view_custom_colors_editor(
                    &plug_colors,
                    &scope_prefix,
                    ctx.custom_color_drafts,
                    (detail_width - 28.0).max(240.0),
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
                ));
            }

            col = col.push(card_box(plug_card_col.boxed(), p));
        }
    }

    scrollable(col)
        .auto_scroll(true)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

fn view_custom_colors_editor<'a>(
    colors: &CustomColors,
    scope_prefix: &str,
    drafts: &HashMap<String, String>,
    available_width: f32,
    on_load_preset: impl Fn(String) -> ShellSettingsMessage + Clone + 'a,
    on_edit_field: impl Fn(String, String) -> ShellSettingsMessage + Clone + 'a,
    p: AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let mut loader_row: iced::widget::Row<Element<'a, ShellSettingsMessage>> =
        row![text("Load Preset into Custom:").size(12).color(p.text_secondary).boxed()]
            .spacing(6)
            .align_y(Alignment::Center);
    for &preset in ThemePreset::ALL {
        loader_row = loader_row.push(toolbar_button(
            preset.label(),
            &p,
            on_load_preset(preset.id().to_string()),
        ));
    }

    let mut outer: iced::widget::Column<Element<'a, ShellSettingsMessage>> = column![
        card_box(loader_row.wrap().boxed(), p),
    ]
    .spacing(10);

    let two_columns = available_width >= 520.0;

    for &(group_title, fields) in CustomColors::GROUPS {
        let mut group_col: iced::widget::Column<Element<'a, ShellSettingsMessage>> = column![
            text(group_title).size(13).color(p.accent).boxed(),
        ]
        .spacing(8);

        let mut cells: Vec<Element<'a, ShellSettingsMessage>> = Vec::with_capacity(fields.len());
        for &(field_key, field_label) in fields {
            let valid_hex = colors.get_field(field_key).unwrap_or("#000000").to_string();
            let draft_key = format!("{scope_prefix}:{field_key}");
            let shown_val = drafts
                .get(&draft_key)
                .cloned()
                .unwrap_or_else(|| valid_hex.clone());
            let is_invalid = !CustomColors::is_valid_hex_color(&shown_val);
            let swatch_color = hex_to_color(&shown_val)
                .or_else(|| hex_to_color(&valid_hex))
                .unwrap_or(p.bg_card);

            let swatch = container(Space::new().width(Length::Fixed(16.0)).height(Length::Fixed(16.0)))
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(swatch_color.into()),
                    border: iced::Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                });

            let fk = field_key.to_string();
            let edit_cb = on_edit_field.clone();
            let input = text_input("#rrggbb", shown_val)
                .size(12)
                .padding([5, 8])
                .width(Length::Fixed(108.0))
                .style(move |_theme, status| validated_text_input_style(&p, status, is_invalid))
                .on_input(move |v| edit_cb(fk.clone(), v));

            let cell = row![
                swatch,
                text(field_label)
                    .size(12)
                    .color(p.text_secondary)
                    .width(Length::Fill),
                input,
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .boxed();
            cells.push(cell);
        }

        if two_columns {
            let mut iter = cells.into_iter();
            while let Some(left) = iter.next() {
                let right = iter
                    .next()
                    .unwrap_or_else(|| Space::new().width(Length::Fill).boxed());
                group_col = group_col.push(
                    row![
                        container(left).width(Length::FillPortion(1)),
                        container(right).width(Length::FillPortion(1)),
                    ]
                    .spacing(16)
                    .align_y(Alignment::Center)
                    .boxed(),
                );
            }
        } else {
            for cell in cells {
                group_col = group_col.push(cell);
            }
        }

        outer = outer.push(card_box(group_col.boxed(), p));
    }

    outer.boxed()
}

fn view_keybindings_section<'a>(
    ctx: &SettingsViewContext<'_>,
    detail_width: f32,
    palette: &AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let p = *palette;
    let shell_settings = ctx.shell_settings;
    let filter_lower = ctx.keybind_filter.trim().to_lowercase();
    let defaults = default_shell_keybinds();
    let stack_rows = detail_width < 580.0;

    let mut col: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
        column![].spacing(12).padding(20);

    let reset_all_btn = toolbar_button(
        "Reset All Keybindings",
        &p,
        ShellSettingsMessage::RequestResetAllKeybindings,
    );
    let top_row: Element<'a, ShellSettingsMessage> = if detail_width < 420.0 {
        row![
            text("Keyboard Shortcuts").size(16).color(p.text_primary),
            reset_all_btn,
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .wrap()
        .boxed()
    } else {
        row![
            text("Keyboard Shortcuts").size(16).color(p.text_primary),
            Space::new().width(Length::Fill),
            reset_all_btn,
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .boxed()
    };

    let search_box = text_input(
        "Filter actions or chords...",
        ctx.keybind_filter.to_string(),
    )
    .size(13)
    .padding([6, 10])
    .width(Length::Fill)
    .style(move |_theme, status| text_input_style(&p, status))
    .on_input(ShellSettingsMessage::FilterKeybindsChanged);

    col = col.push(column![top_row, search_box].spacing(8).boxed());

    if matches!(ctx.pending_reset, Some(PendingSettingsReset::AllKeybindings)) {
        col = col.push(view_inline_confirm_banner(
            "Reset all Browser Shell and plugin keyboard shortcuts back to factory defaults?",
            "Confirm Reset All Keybindings",
            ShellSettingsMessage::ConfirmPendingReset,
            ShellSettingsMessage::CancelPendingReset,
            p,
        ));
    }

    if !ctx.collisions.is_empty() {
        let warn_msg = format!(
            "⚠ {} plugin keybinding(s) overlap with Browser Shell shortcuts (shell shortcuts take priority unless rebound).",
            ctx.collisions.len()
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
    let has_shell_overrides = !shell_settings.shell_keybinds.is_empty()
        || ctx
            .keybind_drafts
            .keys()
            .any(|k| k.starts_with("shell:"));
    let shell_header = section_card_header(
        "Browser Shell",
        has_shell_overrides.then_some(ShellSettingsMessage::ResetAllShellKeybinds),
        detail_width,
        p,
    );

    let mut shell_rows: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
        column![shell_header].spacing(6);
    let mut any_shell_shown = false;

    for &cmd in ShellCommand::ALL {
        let act_name = cmd.action_name();
        let desc = cmd.description();
        let default_vec = defaults.get(act_name).cloned().unwrap_or_default();
        let effective_vec = shell_settings
            .shell_keybinds
            .get(act_name)
            .cloned()
            .unwrap_or_else(|| default_vec.clone());
        let effective_csv = effective_vec.join(", ");
        let draft_key = format!("shell:{act_name}");
        let shown_csv = ctx
            .keybind_drafts
            .get(&draft_key)
            .cloned()
            .unwrap_or_else(|| effective_csv.clone());

        if !filter_lower.is_empty()
            && !act_name.to_lowercase().contains(&filter_lower)
            && !desc.to_lowercase().contains(&filter_lower)
            && !effective_csv.to_lowercase().contains(&filter_lower)
            && !shown_csv.to_lowercase().contains(&filter_lower)
        {
            continue;
        }
        any_shell_shown = true;

        let is_modified = effective_vec != default_vec;
        let is_invalid = parse_shell_chord_csv(&shown_csv).is_err();
        let show_row_reset = is_modified
            || is_invalid
            || (ctx.keybind_drafts.contains_key(&draft_key)
                && shown_csv != default_vec.join(", "));

        let act_owned = act_name.to_string();
        let act_reset = act_name.to_string();
        let input_w = if stack_rows {
            Length::Fill
        } else {
            Length::Fixed(190.0)
        };
        let input = text_input("Unbound", shown_csv)
            .size(12)
            .padding([5, 8])
            .width(input_w)
            .style(move |_theme, status| validated_text_input_style(&p, status, is_invalid))
            .on_input(move |v| ShellSettingsMessage::SetShellKeybind {
                action_name: act_owned.clone(),
                raw_csv: v,
            });

        let label_text = if is_modified {
            format!("{desc} •")
        } else {
            desc.to_string()
        };
        let label_color = if is_modified { p.accent } else { p.text_primary };

        let reset_slot: Element<'a, ShellSettingsMessage> = if show_row_reset {
            toolbar_button(
                "Reset",
                &p,
                ShellSettingsMessage::ResetShellKeybind(act_reset),
            )
        } else if stack_rows {
            Space::new().width(Length::Shrink).boxed()
        } else {
            Space::new().width(Length::Fixed(52.0)).boxed()
        };

        let row_el: Element<'a, ShellSettingsMessage> = if stack_rows {
            column![
                text(label_text).size(13).color(label_color),
                row![input, reset_slot].spacing(6).align_y(Alignment::Center),
            ]
            .spacing(4)
            .boxed()
        } else {
            row![
                text(label_text)
                    .size(13)
                    .color(label_color)
                    .width(Length::Fill),
                input,
                reset_slot,
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .boxed()
        };

        shell_rows = shell_rows.push(row_el);
    }
    if any_shell_shown || filter_lower.is_empty() {
        col = col.push(card_box(shell_rows.boxed(), p));
    }

    // 2. Per-Plugin Keybinds
    for plug in ctx.plugins {
        if plug.keybind_specs.is_empty() {
            continue;
        }
        let plug_overrides = shell_settings.plugin_keybinds.get(&plug.plugin_id);
        let plug_draft_prefix = format!("plugin:{}:", plug.plugin_id);
        let has_plug_overrides = plug_overrides.is_some_and(|m| !m.is_empty())
            || ctx
                .keybind_drafts
                .keys()
                .any(|k| k.starts_with(&plug_draft_prefix));

        let plug_header = section_card_header(
            plug.plugin_name.clone(),
            has_plug_overrides
                .then(|| ShellSettingsMessage::ResetAllPluginKeybinds(plug.plugin_id.clone())),
            detail_width,
            p,
        );

        let mut plug_rows: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
            column![plug_header].spacing(8);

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
            || category_order
                .first()
                .is_some_and(|c| c != "General");

        let mut any_shown = false;
        for cat in &category_order {
            let mut cat_col: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
                column![].spacing(6);
            let mut cat_has_rows = false;

            for spec in &plug.keybind_specs {
                let spec_cat = spec
                    .category
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("General");
                if spec_cat != cat {
                    continue;
                }

                let effective_seqs = plug_overrides
                    .and_then(|m| m.get(&spec.action_id))
                    .unwrap_or(&spec.default_sequences);
                let effective_csv = effective_seqs.join(", ");
                let draft_key = format!("plugin:{}:{}", plug.plugin_id, spec.action_id);
                let shown_csv = ctx
                    .keybind_drafts
                    .get(&draft_key)
                    .cloned()
                    .unwrap_or_else(|| effective_csv.clone());

                if !filter_lower.is_empty()
                    && !spec.action_id.to_lowercase().contains(&filter_lower)
                    && !spec.label.to_lowercase().contains(&filter_lower)
                    && !spec_cat.to_lowercase().contains(&filter_lower)
                    && !effective_csv.to_lowercase().contains(&filter_lower)
                    && !shown_csv.to_lowercase().contains(&filter_lower)
                {
                    continue;
                }

                any_shown = true;
                cat_has_rows = true;

                let is_modified = effective_seqs != &spec.default_sequences;
                let is_invalid = parse_plugin_sequence_csv(&shown_csv).is_err();
                let show_row_reset = is_modified
                    || is_invalid
                    || (ctx.keybind_drafts.contains_key(&draft_key)
                        && shown_csv != spec.default_sequences.join(", "));

                let pid_in = plug.plugin_id.clone();
                let aid_in = spec.action_id.clone();
                let pid_rst = plug.plugin_id.clone();
                let aid_rst = spec.action_id.clone();

                let collision_opt = ctx.collisions.iter().find(|c| {
                    c.plugin_id == plug.plugin_id && c.plugin_action_id == spec.action_id
                });

                let label_str = if is_modified {
                    format!("{} •", spec.label)
                } else {
                    spec.label.clone()
                };
                let label_color = if is_modified { p.accent } else { p.text_primary };

                let mut label_col: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
                    column![text(label_str).size(13).color(label_color).boxed()].spacing(2);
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

                let input_w = if stack_rows {
                    Length::Fill
                } else {
                    Length::Fixed(190.0)
                };
                let input = text_input("Unbound", shown_csv)
                    .size(12)
                    .padding([5, 8])
                    .width(input_w)
                    .style(move |_theme, status| validated_text_input_style(&p, status, is_invalid))
                    .on_input(move |v| ShellSettingsMessage::SetPluginKeybind {
                        plugin_id: pid_in.clone(),
                        action_id: aid_in.clone(),
                        raw_csv: v,
                    });

                let reset_slot: Element<'a, ShellSettingsMessage> = if show_row_reset {
                    toolbar_button(
                        "Reset",
                        &p,
                        ShellSettingsMessage::ResetPluginKeybind {
                            plugin_id: pid_rst,
                            action_id: aid_rst,
                        },
                    )
                } else if stack_rows {
                    Space::new().width(Length::Shrink).boxed()
                } else {
                    Space::new().width(Length::Fixed(52.0)).boxed()
                };

                let row_el: Element<'a, ShellSettingsMessage> = if stack_rows {
                    column![
                        label_col,
                        row![input, reset_slot].spacing(6).align_y(Alignment::Center),
                    ]
                    .spacing(4)
                    .boxed()
                } else {
                    row![
                        container(label_col).width(Length::Fill),
                        input,
                        reset_slot,
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .boxed()
                };

                cat_col = cat_col.push(row_el);
            }

            if cat_has_rows {
                if show_category_headers {
                    plug_rows = plug_rows.push(
                        text(cat.clone())
                            .size(12)
                            .color(p.text_muted)
                            .boxed(),
                    );
                }
                plug_rows = plug_rows.push(cat_col.boxed());
            }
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

fn section_card_header<'a>(
    title: impl Into<String>,
    reset_msg: Option<ShellSettingsMessage>,
    detail_width: f32,
    p: AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let title_el = text(title.into()).size(14).color(p.accent);
    let Some(msg) = reset_msg else {
        return title_el.boxed();
    };
    let btn = toolbar_button("Reset Section", &p, msg);
    if detail_width < 420.0 {
        row![title_el, btn]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap()
            .boxed()
    } else {
        row![title_el, Space::new().width(Length::Fill), btn]
            .spacing(8)
            .align_y(Alignment::Center)
            .boxed()
    }
}

fn view_privacy_section<'a>(
    ctx: &SettingsViewContext<'_>,
    detail_width: f32,
    palette: &AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let p = *palette;
    let fallback_val = ctx.fallback_browser_draft.to_string();
    let input_w = if detail_width < 480.0 {
        Length::Fill
    } else {
        Length::Fixed(380.0)
    };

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
            .width(input_w)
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
    detail_width: f32,
    palette: &AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let p = *palette;
    let stack = detail_width < 520.0;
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
        let info_col = column![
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
            .align_y(Alignment::Center)
            .wrap(),
            text(plug.description.clone())
                .size(12)
                .color(p.text_secondary),
        ]
        .spacing(4)
        .width(Length::Fill);

        let card_inner: Element<'a, ShellSettingsMessage> = if stack {
            column![info_col, controls.wrap()].spacing(10).boxed()
        } else {
            row![info_col, controls.wrap()]
                .spacing(12)
                .align_y(Alignment::Center)
                .boxed()
        };

        col = col.push(card_box(card_inner, p));
    }

    scrollable(col)
        .auto_scroll(true)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

fn view_backup_section<'a>(
    ctx: &SettingsViewContext<'_>,
    palette: &AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let p = *palette;
    let backup_ui = ctx.backup_ui;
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

    let default_config_str = ctx.profile.default_config_dir.to_string_lossy().to_string();
    let default_data_str = ctx.profile.default_data_dir.to_string_lossy().to_string();
    let default_session_str = ctx
        .profile
        .default_session_file_path()
        .to_string_lossy()
        .to_string();

    let is_config_custom = ctx.profile.config_dir != ctx.profile.default_config_dir;
    let is_data_custom = ctx.profile.data_dir != ctx.profile.default_data_dir;
    let is_session_custom = ctx.profile.custom_session_file.is_some();

    let show_config_reset = is_config_custom || ctx.config_dir_draft.trim() != default_config_str;
    let show_data_reset = is_data_custom || ctx.data_dir_draft.trim() != default_data_str;
    let show_session_reset =
        is_session_custom || ctx.session_file_draft.trim() != default_session_str;

    let profile_paths_card = column![
        text("Active Profile Paths").size(15).color(p.text_primary),
        text("Configure where Browser Shell preferences, plugin data, and Tree Style Tab sessions are stored for this profile.")
            .size(12)
            .color(p.text_secondary),
        editable_profile_path_row(
            "Config Directory",
            is_config_custom,
            ctx.config_dir_draft,
            "Path to config directory...",
            ShellSettingsMessage::ProfileConfigDirChanged,
            ShellSettingsMessage::SaveProfileConfigDir,
            ShellSettingsMessage::BrowseProfileConfigDir,
            ShellSettingsMessage::OpenProfileConfigFolder,
            show_config_reset.then_some(ShellSettingsMessage::ResetProfileConfigDir),
            p,
        ),
        editable_profile_path_row(
            "Data Directory",
            is_data_custom,
            ctx.data_dir_draft,
            "Path to data directory...",
            ShellSettingsMessage::ProfileDataDirChanged,
            ShellSettingsMessage::SaveProfileDataDir,
            ShellSettingsMessage::BrowseProfileDataDir,
            ShellSettingsMessage::OpenProfileDataFolder,
            show_data_reset.then_some(ShellSettingsMessage::ResetProfileDataDir),
            p,
        ),
        editable_profile_path_row(
            "Session File",
            is_session_custom,
            ctx.session_file_draft,
            "Path to tab_tree_session.json...",
            ShellSettingsMessage::ProfileSessionFileChanged,
            ShellSettingsMessage::SaveProfileSessionFile,
            ShellSettingsMessage::BrowseProfileSessionFile,
            ShellSettingsMessage::OpenProfileSessionFolder,
            show_session_reset.then_some(ShellSettingsMessage::ResetProfileSessionFile),
            p,
        ),
    ]
    .spacing(12);

    let is_confirming_all = backup_ui.confirming_reset_all
        || matches!(ctx.pending_reset, Some(PendingSettingsReset::AllSettings));

    let reset_controls: Element<'a, ShellSettingsMessage> = if is_confirming_all {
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
            .align_y(Alignment::Center)
            .wrap(),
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
        text("Restores factory defaults across Browser Shell themes, keybindings, plugin routing, profile paths, and all registered plugin settings immediately. Cookies, open tabs, and local archives are preserved.")
            .size(12)
            .color(p.text_secondary),
        reset_controls,
    ]
    .spacing(10);

    let body_col: iced::widget::Column<Element<'a, ShellSettingsMessage>> = column![
        card_box(bundle_card.boxed(), p),
        card_box(profile_paths_card.boxed(), p),
        card_box(reset_card.boxed(), p),
    ]
    .spacing(14)
    .padding(20);

    scrollable(body_col)
        .auto_scroll(true)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

#[allow(clippy::too_many_arguments)]
fn editable_profile_path_row<'a>(
    label: &'static str,
    is_custom: bool,
    draft_value: &str,
    placeholder: &'static str,
    on_change: fn(String) -> ShellSettingsMessage,
    save_msg: ShellSettingsMessage,
    browse_msg: ShellSettingsMessage,
    open_folder_msg: ShellSettingsMessage,
    reset_msg: Option<ShellSettingsMessage>,
    p: AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let label_text = if is_custom {
        format!("{label} •")
    } else {
        label.to_string()
    };
    let label_color = if is_custom { p.accent } else { p.text_muted };

    let input = text_input(placeholder, draft_value.to_string())
        .size(12)
        .padding([6, 10])
        .width(Length::Fill)
        .style(move |_theme, status| text_input_style(&p, status))
        .on_input(on_change)
        .on_submit(save_msg.clone());

    let mut actions = row![
        toolbar_button("Save", &p, save_msg),
        toolbar_button("Browse…", &p, browse_msg),
        toolbar_button("Open Folder", &p, open_folder_msg),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if let Some(rst) = reset_msg {
        actions = actions.push(toolbar_button("Reset", &p, rst));
    }

    column![
        text(label_text).size(12).color(label_color),
        input,
        actions.wrap(),
    ]
    .spacing(5)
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
