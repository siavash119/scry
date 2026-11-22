use std::collections::HashMap;

use bough_core::{
    CookieClass, CustomColors, DEFAULT_SHELL_USER_AGENT, ImageScalingMode, KeybindCollision,
    ShellCommand, ShellSettings, ThemePreset, default_shell_keybinds, default_stream_keybind_specs,
    parse_keybind_sequence_csv,
};
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Border, Element, Length, Size, Widget};

use crate::input_capture::capture_focused_keyboard;
use crate::page_layout::PageLayout;
pub use crate::plugin::SettingsStatus;
use crate::profile::ShellProfile;
use crate::settings_form::{
    SETTINGS_ROW_STACK_BREAKPOINT, SettingsPathRowSpec, settings_card, settings_danger_button,
    settings_path_row, settings_reset_chip, settings_row, settings_toggle_row,
};
use crate::theme::{
    AppPalette, checkbox_style, hex_to_color, text_input_style, validated_text_input_style,
};
use crate::toolbar::{
    Toolbar, toolbar_button, toolbar_disabled_button_style, toolbar_pill, toolbar_toggle_button,
};

/// Settings surface width threshold below which the `210px` left rail collapses into a wrapping top bar.
pub const SETTINGS_TOP_NAV_BREAKPOINT: f32 = 680.0;

/// Fixed height reserved at the bottom of `SettingsWindow` / `SettingsTab` for non-shifting status notifications.
pub const SETTINGS_STATUS_FOOTER_HEIGHT: f32 = 28.0;

/// Stable widget identifier for the main settings content area above the status footer.
pub const SETTINGS_DETAIL_PANE_ID: &str = "bough_settings_detail_pane";

/// Stable widget identifier for the fixed-height persistent bottom status footer.
pub const SETTINGS_STATUS_FOOTER_ID: &str = "bough_settings_status_footer";

/// Stable widget identifier for an [`ImageScalingMode`] selector button inside `SettingsWindow` / `SettingsTab`.
pub fn settings_image_scaling_button_id(mode: ImageScalingMode) -> iced::widget::Id {
    iced::widget::Id::from(format!("bough_settings_image_scaling_{}", mode.id()))
}

/// Stable widget identifier for the mouse-wheel smooth scrolling toggle container inside `SettingsWindow` / `SettingsTab`.
pub fn settings_smooth_wheel_scrolling_id() -> iced::widget::Id {
    iced::widget::Id::new("bough_settings_smooth_wheel_scrolling")
}

/// Stable widget identifier for the keyboard/navigation smooth scrolling toggle container inside `SettingsWindow` / `SettingsTab`.
pub fn settings_smooth_keyboard_scrolling_id() -> iced::widget::Id {
    iced::widget::Id::new("bough_settings_smooth_keyboard_scrolling")
}

/// Stable widget identifier for the Privacy & HTTP User-Agent Policy card in `Session & Privacy`.
pub fn settings_privacy_policy_card_id() -> iced::widget::Id {
    iced::widget::Id::new("bough_settings_privacy_policy_card")
}

/// Stable widget identifier for the Import Cookies & Browser Clearance card in `Session & Privacy`.
pub fn settings_privacy_import_card_id() -> iced::widget::Id {
    iced::widget::Id::new("bough_settings_privacy_import_card")
}

/// Stable widget identifier for the Stored Cookies & Per-Domain User-Agent card in `Session & Privacy`.
pub fn settings_privacy_inspector_card_id() -> iced::widget::Id {
    iced::widget::Id::new("bough_settings_privacy_inspector_card")
}

/// Stable widget identifier for the `"Use Account Cookies in Private Tabs"` checkbox in `Session & Privacy`.
pub fn settings_privacy_account_in_private_toggle_id() -> iced::widget::Id {
    iced::widget::Id::new("bough_settings_privacy_account_in_private_toggle")
}

/// Stable widget identifier for the `"Paste & Import Clipboard"` button in `Session & Privacy`.
pub fn settings_privacy_paste_import_button_id() -> iced::widget::Id {
    iced::widget::Id::new("bough_settings_privacy_paste_import_btn")
}

/// Stable widget identifier for the `"Import from Local Browser"` button in `Session & Privacy`.
pub fn settings_privacy_local_browser_import_button_id() -> iced::widget::Id {
    iced::widget::Id::new("bough_settings_privacy_local_browser_import_btn")
}

/// Stable widget identifier for the missing-`User-Agent` warning callout in `Session & Privacy`.
pub fn settings_privacy_unmatched_ua_warning_id() -> iced::widget::Id {
    iced::widget::Id::new("bough_settings_privacy_unmatched_ua_warning")
}

/// Stable widget identifier for a stored cookie's `Access` / `Account` class toggle button.
pub fn settings_privacy_cookie_class_button_id(cookie_name: &str) -> iced::widget::Id {
    iced::widget::Id::from(format!("bough_settings_cookie_class_{cookie_name}"))
}

/// Stable widget identifier for the `"Clear Domain"` button in `Session & Privacy`.
pub fn settings_privacy_clear_domain_button_id() -> iced::widget::Id {
    iced::widget::Id::new("bough_settings_privacy_clear_domain_btn")
}

pub use bough_runtime::{
    ALL_PLUGINS_COOKIE_SCOPE, ColorDraftKey, KeybindDraftKey, PendingSettingsReset,
    PluginSettingsSummary, PrivacyCookiesViewModel, SettingsBackupStatus, ShellSettingsMessage,
    UNIFIED_FEED_KEYBIND_SCOPE, ordered_settings_sections,
};

#[derive(Debug, Clone, Copy)]
pub(crate) struct SettingsBackupUiState<'a> {
    pub backup_path: &'a str,
    pub status: Option<&'a SettingsBackupStatus>,
    pub is_standalone_window: bool,
}

/// Complete borrowed view state required to render either `SettingsWindow` or `bough://settings`.
pub(crate) struct SettingsViewContext<'a> {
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
    pub custom_color_drafts: &'a HashMap<ColorDraftKey, String>,
    pub keybind_drafts: &'a HashMap<KeybindDraftKey, String>,
    pub fallback_browser_draft: &'a str,
    pub privacy_vm: &'a PrivacyCookiesViewModel,
    pub backup_ui: SettingsBackupUiState<'a>,
    pub plugins: &'a [PluginSettingsSummary],
    pub collisions: &'a [KeybindCollision],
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

pub(crate) fn view_settings_tab<'a, M: Clone + 'static>(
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
                ShellSettingsMessage::ConfirmPendingReset,
                ShellSettingsMessage::CancelPendingReset,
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
        _ => None,
    };

    let smooth_wheel = ctx.shell_settings.smooth_wheel_scrolling;
    let right_pane: Element<'a, M> = if let Some(custom) = custom_plugin_body {
        scrollable(container(custom).width(Length::Fill).padding(20))
            .auto_scroll(true)
            .smooth_scroll(smooth_wheel)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    } else {
        let inner_shell: Element<'a, ShellSettingsMessage> = match ctx.active_section {
            "keybindings" => view_keybindings_section(&ctx, detail_size.width, palette),
            "privacy" => view_privacy_section(&ctx, detail_size.width, palette),
            "plugins" if !ctx.is_standalone => {
                view_plugins_section(ctx.plugins, detail_size.width, smooth_wheel, palette)
            }
            "backup" => view_backup_section(&ctx, palette),
            _ => view_appearance_section(&ctx, detail_size.width, palette),
        };
        capture_focused_keyboard(inner_shell.map(map_shell_msg).boxed())
    };

    let ui_pt = f32::from(bough_core::normalize_ui_font_size(
        ctx.shell_settings.ui_font_size,
    ));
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
            smooth_wheel,
            ui_pt,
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

    let detail_pane = container(body_with_banner)
        .id(iced::widget::Id::new(SETTINGS_DETAIL_PANE_ID))
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed();

    let effective_status = ctx.settings_status.or(ctx.backup_ui.status);
    let status_footer = view_settings_status_footer(effective_status, map_shell_msg, p);
    let page_body = column![detail_pane, status_footer]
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
        .id(iced::widget::Id::new(SETTINGS_STATUS_FOOTER_ID))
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
            settings_danger_button(confirm_label, &p, confirm_msg),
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
    smooth_wheel_scrolling: bool,
    ui_pt: f32,
    map_shell_msg: impl Fn(ShellSettingsMessage) -> M + Copy + 'a,
    p: AppPalette,
) -> Element<'a, M> {
    let mut nav_col: iced::widget::Column<Element<'a, M>> = column![].spacing(4).padding(12);
    nav_col = nav_col.push(text("Browser Shell").size(11).color(p.text_muted).boxed());
    nav_col = nav_col.push(section_nav_btn(
        "Appearance",
        active_section == "appearance",
        ui_pt,
        p,
        map_shell_msg(ShellSettingsMessage::SelectSection(
            "appearance".to_string(),
        )),
    ));
    nav_col = nav_col.push(section_nav_btn(
        "Keybindings",
        active_section == "keybindings",
        ui_pt,
        p,
        map_shell_msg(ShellSettingsMessage::SelectSection(
            "keybindings".to_string(),
        )),
    ));
    nav_col = nav_col.push(section_nav_btn(
        "Session & Privacy",
        active_section == "privacy",
        ui_pt,
        p,
        map_shell_msg(ShellSettingsMessage::SelectSection("privacy".to_string())),
    ));
    if !is_standalone {
        nav_col = nav_col.push(section_nav_btn(
            "Plugins",
            active_section == "plugins",
            ui_pt,
            p,
            map_shell_msg(ShellSettingsMessage::SelectSection("plugins".to_string())),
        ));
    }
    nav_col = nav_col.push(section_nav_btn(
        "Backup & Reset",
        active_section == "backup",
        ui_pt,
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
                ui_pt,
                p,
                map_shell_msg(ShellSettingsMessage::SelectSection(full_key)),
            ));
        }
    }

    container(
        scrollable(nav_col)
            .auto_scroll(true)
            .smooth_scroll(smooth_wheel_scrolling)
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
    font_size: f32,
    p: AppPalette,
    on_press: M,
) -> Element<'a, M> {
    button(text(label.into()).size(font_size).color(p.text_primary))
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
    let mut global_body: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
        column![preset_row.wrap().boxed()].spacing(12);

    if is_custom {
        let custom = shell_settings
            .custom_colors
            .clone()
            .unwrap_or_else(|| shell_settings.global_colors());
        global_body = global_body.push(view_custom_colors_editor(
            &custom,
            ColorScope::Global,
            ctx.custom_color_drafts,
            detail_width,
            ShellSettingsMessage::LoadPresetIntoGlobalCustom,
            |field, value| ShellSettingsMessage::SetCustomColorField { field, value },
            p,
        ));
    }

    col = col.push(settings_card(
        "Global Shell Theme",
        Some("Applies across Browser Shell chrome and plugins that follow the global theme."),
        None,
        global_body.boxed(),
        &p,
    ));

    let vm = bough_runtime::DisplayTypographyViewModel::from_settings(shell_settings);
    let dec_scale: Element<'a, ShellSettingsMessage> = if vm.can_dec_scale {
        toolbar_button("−", &p, ShellSettingsMessage::DecreaseUiScale)
    } else {
        button(text("−").size(12))
            .padding([4, 8])
            .style(move |_theme, _status| toolbar_disabled_button_style(&p))
            .boxed()
    };
    let inc_scale: Element<'a, ShellSettingsMessage> = if vm.can_inc_scale {
        toolbar_button("+", &p, ShellSettingsMessage::IncreaseUiScale)
    } else {
        button(text("+").size(12))
            .padding([4, 8])
            .style(move |_theme, _status| toolbar_disabled_button_style(&p))
            .boxed()
    };
    let mut scale_controls = row![dec_scale, toolbar_pill(vm.scale_pill_label, &p), inc_scale]
        .spacing(6)
        .align_y(Alignment::Center);
    if vm.is_scale_modified {
        scale_controls =
            scale_controls.push(toolbar_button("Reset", &p, ShellSettingsMessage::ResetUiScale));
    }

    let dec_ui_pt: Element<'a, ShellSettingsMessage> = if vm.can_dec_ui_pt {
        toolbar_button("−1pt", &p, ShellSettingsMessage::DecreaseUiFontSize)
    } else {
        button(text("−1pt").size(12))
            .padding([4, 8])
            .style(move |_theme, _status| toolbar_disabled_button_style(&p))
            .boxed()
    };
    let inc_ui_pt: Element<'a, ShellSettingsMessage> = if vm.can_inc_ui_pt {
        toolbar_button("+1pt", &p, ShellSettingsMessage::IncreaseUiFontSize)
    } else {
        button(text("+1pt").size(12))
            .padding([4, 8])
            .style(move |_theme, _status| toolbar_disabled_button_style(&p))
            .boxed()
    };
    let mut ui_pt_controls = row![
        dec_ui_pt,
        toolbar_pill(vm.ui_font_pill_label, &p),
        inc_ui_pt,
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if vm.is_ui_pt_modified {
        ui_pt_controls = ui_pt_controls.push(toolbar_button(
            "Reset",
            &p,
            ShellSettingsMessage::ResetUiFontSize,
        ));
    }

    let dec_tab_pt: Element<'a, ShellSettingsMessage> = if vm.can_dec_tab_pt {
        toolbar_button("−1pt", &p, ShellSettingsMessage::DecreaseTabFontSize)
    } else {
        button(text("−1pt").size(12))
            .padding([4, 8])
            .style(move |_theme, _status| toolbar_disabled_button_style(&p))
            .boxed()
    };
    let inc_tab_pt: Element<'a, ShellSettingsMessage> = if vm.can_inc_tab_pt {
        toolbar_button("+1pt", &p, ShellSettingsMessage::IncreaseTabFontSize)
    } else {
        button(text("+1pt").size(12))
            .padding([4, 8])
            .style(move |_theme, _status| toolbar_disabled_button_style(&p))
            .boxed()
    };
    let mut tab_pt_controls = row![
        dec_tab_pt,
        toolbar_pill(vm.tab_font_pill_label, &p),
        inc_tab_pt,
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if vm.is_tab_pt_modified {
        tab_pt_controls = tab_pt_controls.push(toolbar_button(
            "Reset",
            &p,
            ShellSettingsMessage::ResetTabFontSize,
        ));
    }

    let reset_typo = vm.any_modified.then(|| {
        (
            "Reset All".to_string(),
            ShellSettingsMessage::ResetDisplayAndTypography,
        )
    });
    let typo_body = column![
        settings_row(
            bough_runtime::UI_SCALE_ROW_LABEL,
            Some(bough_runtime::UI_SCALE_ROW_DESC),
            scale_controls.boxed(),
            detail_width,
            &p,
        ),
        settings_row(
            bough_runtime::UI_FONT_ROW_LABEL,
            Some(bough_runtime::UI_FONT_ROW_DESC),
            ui_pt_controls.boxed(),
            detail_width,
            &p,
        ),
        settings_row(
            bough_runtime::TAB_FONT_ROW_LABEL,
            Some(bough_runtime::TAB_FONT_ROW_DESC),
            tab_pt_controls.boxed(),
            detail_width,
            &p,
        ),
    ]
    .spacing(10)
    .boxed();
    col = col.push(settings_card(
        bough_runtime::DISPLAY_TYPOGRAPHY_CARD_TITLE,
        Some(bough_runtime::DISPLAY_TYPOGRAPHY_CARD_SUBTITLE),
        reset_typo,
        typo_body,
        &p,
    ));

    let mut scaling_row: iced::widget::Row<Element<'a, ShellSettingsMessage>> =
        row![].spacing(6).align_y(Alignment::Center);
    for &mode in ImageScalingMode::ALL {
        let is_sel = shell_settings.image_scaling_mode == mode;
        scaling_row = scaling_row.push(
            container(toolbar_toggle_button(
                mode.label(),
                is_sel,
                &p,
                ShellSettingsMessage::SetImageScalingMode(mode),
            ))
            .id(settings_image_scaling_button_id(mode))
            .boxed(),
        );
    }
    let reset_scaling = (shell_settings.image_scaling_mode != ImageScalingMode::default()).then(|| {
        (
            "Reset".to_string(),
            ShellSettingsMessage::SetImageScalingMode(ImageScalingMode::default()),
        )
    });
    col = col.push(settings_card(
        "Expanded Image Scaling",
        Some(
            "Tiled CPU resamples static expanded images with Catmull-Rom bicubic filtering to exact window physical pixels across seamless synchronous tiles; Direct GPU uploads uncapped full-resolution textures directly.",
        ),
        reset_scaling,
        settings_row(
            "Scaling Backend",
            Some("Switch live to compare sharpness and scrolling performance."),
            scaling_row.wrap().boxed(),
            detail_width,
            &p,
        ),
        &p,
    ));

    let reset_smooth = (shell_settings.smooth_wheel_scrolling
        || shell_settings.smooth_keyboard_scrolling)
        .then(|| ("Reset".to_string(), ShellSettingsMessage::ResetSmoothScrolling));
    let smooth_body = column![
        container(settings_toggle_row(
            "Mouse wheel & scrollbar",
            Some(
                "Smoothly interpolate discrete mouse-wheel notches and scrollbar rail clicks across frames.",
            ),
            shell_settings.smooth_wheel_scrolling,
            ShellSettingsMessage::ToggleSmoothWheelScrolling,
            detail_width,
            &p,
        ))
        .id(settings_smooth_wheel_scrolling_id())
        .width(Length::Fill),
        container(settings_toggle_row(
            "Keyboard & navigation",
            Some(
                "Animate keyboard steps, half/full-page scrolls, quote jumps, and search navigation.",
            ),
            shell_settings.smooth_keyboard_scrolling,
            ShellSettingsMessage::ToggleSmoothKeyboardScrolling,
            detail_width,
            &p,
        ))
        .id(settings_smooth_keyboard_scrolling_id())
        .width(Length::Fill),
    ]
    .spacing(10)
    .boxed();
    col = col.push(settings_card(
        "Smooth Scrolling",
        Some(
            "Interpolate scroll movements across frames instead of jumping immediately. Disabled by default for instant response.",
        ),
        reset_smooth,
        smooth_body,
        &p,
    ));

    if !ctx.is_standalone && !ctx.plugins.is_empty() {
        col = col.push(settings_card(
            "Sidebar Chrome Theme",
            None,
            None,
            settings_toggle_row(
                "Keep sidebar on global theme",
                Some("Keep sidebar chrome on the global theme when viewing plugin tabs with custom overrides."),
                shell_settings.keep_sidebar_global_theme,
                ShellSettingsMessage::ToggleKeepSidebarGlobal,
                detail_width,
                &p,
            ),
            &p,
        ));

        for plug in ctx.plugins {
            let pid = plug.plugin_id.clone();
            let current_override = shell_settings.plugin_themes.get(&plug.plugin_id);
            let current_theme = current_override.map(|o| o.theme.as_str());

            let mut ov_row: iced::widget::Row<Element<'a, ShellSettingsMessage>> =
                row![].spacing(6).align_y(Alignment::Center);
            ov_row = ov_row.push(toolbar_toggle_button(
                "Inherit Global",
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
                column![ov_row.wrap().boxed()].spacing(10);

            if plug_is_custom {
                let plug_colors = current_override
                    .and_then(|o| o.custom_colors.clone())
                    .unwrap_or_else(|| shell_settings.global_colors());
                let pid_load = plug.plugin_id.clone();
                let pid_edit = plug.plugin_id.clone();
                plug_card_col = plug_card_col.push(view_custom_colors_editor(
                    &plug_colors,
                    ColorScope::Plugin(&plug.plugin_id),
                    ctx.custom_color_drafts,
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
                ));
            }

            let reset_ov = current_theme.is_some().then(|| {
                (
                    "Reset".to_string(),
                    ShellSettingsMessage::SetPluginThemeOverride {
                        plugin_id: plug.plugin_id.clone(),
                        theme: None,
                    },
                )
            });

            col = col.push(settings_card(
                format!("{} ({})", plug.plugin_name, plug.plugin_id),
                Some("Per-plugin theme override."),
                reset_ov,
                plug_card_col.boxed(),
                &p,
            ));
        }
    }

    scrollable(col)
        .auto_scroll(true)
        .smooth_scroll(shell_settings.smooth_wheel_scrolling)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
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

fn view_custom_colors_editor<'a>(
    colors: &CustomColors,
    scope: ColorScope<'_>,
    drafts: &HashMap<ColorDraftKey, String>,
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
        settings_card(
            "Preset Template",
            None,
            None,
            loader_row.wrap().boxed(),
            &p,
        ),
    ]
    .spacing(10);

    let two_columns = available_width >= 520.0;

    for &(group_title, fields) in CustomColors::GROUPS {
        let mut group_col: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
            column![].spacing(8);

        let mut cells: Vec<Element<'a, ShellSettingsMessage>> = Vec::with_capacity(fields.len());
        for &(field_key, field_label) in fields {
            let valid_hex = colors.get_field(field_key).unwrap_or("#000000").to_string();
            let draft_key = scope.key(field_key);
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

        outer = outer.push(settings_card(
            group_title,
            None,
            None,
            group_col.boxed(),
            &p,
        ));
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
            .any(|k| matches!(k, KeybindDraftKey::Shell(_)));

    let mut shell_rows: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
        column![].spacing(6);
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
        let draft_key = KeybindDraftKey::Shell(act_name.to_string());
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
        let is_invalid = parse_keybind_sequence_csv(&shown_csv).is_err();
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
            settings_reset_chip(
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
        let shell_reset = has_shell_overrides.then(|| {
            (
                "Reset Section".to_string(),
                ShellSettingsMessage::ResetAllShellKeybinds,
            )
        });
        col = col.push(settings_card(
            "Browser Shell",
            None,
            shell_reset,
            shell_rows.boxed(),
            &p,
        ));
    }

    // 1b. Built-in Stream (Container Unified Feed) Keybinds
    if !ctx.is_standalone || !shell_settings.stream_keybinds.is_empty() {
        let stream_specs = default_stream_keybind_specs();
        let has_stream_overrides = !shell_settings.stream_keybinds.is_empty()
            || ctx
                .keybind_drafts
                .keys()
                .any(|k| matches!(k, KeybindDraftKey::Stream(_)));
        let mut stream_rows: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
            column![].spacing(6);
        let mut any_stream_shown = false;

        for spec in &stream_specs {
            let effective_seqs = shell_settings
                .stream_keybinds
                .get(&spec.action_id)
                .unwrap_or(&spec.default_sequences);
            let effective_csv = effective_seqs.join(", ");
            let draft_key = KeybindDraftKey::Stream(spec.action_id.clone());
            let shown_csv = ctx
                .keybind_drafts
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
                continue;
            }
            any_stream_shown = true;

            let is_modified = effective_seqs != &spec.default_sequences;
            let is_invalid = parse_keybind_sequence_csv(&shown_csv).is_err();
            let show_row_reset = is_modified
                || is_invalid
                || (ctx.keybind_drafts.contains_key(&draft_key)
                    && shown_csv != spec.default_sequences.join(", "));

            let aid_in = spec.action_id.clone();
            let aid_rst = spec.action_id.clone();
            let collision_opt = ctx.collisions.iter().find(|c| {
                c.plugin_id == UNIFIED_FEED_KEYBIND_SCOPE && c.plugin_action_id == spec.action_id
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
                .on_input(move |v| ShellSettingsMessage::SetStreamKeybind {
                    action_id: aid_in.clone(),
                    raw_csv: v,
                });

            let reset_slot: Element<'a, ShellSettingsMessage> = if show_row_reset {
                settings_reset_chip("Reset", &p, ShellSettingsMessage::ResetStreamKeybind(aid_rst))
            } else {
                Space::new().width(Length::Fixed(46.0)).boxed()
            };
            let right_controls = row![input.boxed(), reset_slot]
                .spacing(6)
                .align_y(Alignment::Center)
                .boxed();
            let row_el: Element<'a, ShellSettingsMessage> = if stack_rows {
                column![label_col.boxed(), right_controls]
                    .spacing(4)
                    .width(Length::Fill)
                    .boxed()
            } else {
                row![
                    container(label_col.boxed()).width(Length::Fill),
                    right_controls,
                ]
                .spacing(12)
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .boxed()
            };
            stream_rows = stream_rows.push(row_el);
        }

        if any_stream_shown || filter_lower.is_empty() {
            let stream_reset = has_stream_overrides.then(|| {
                (
                    "Reset Section".to_string(),
                    ShellSettingsMessage::ResetAllStreamKeybinds,
                )
            });
            col = col.push(settings_card(
                "Unified Feed",
                Some("Built-in cross-plugin Container Unified Feed stream navigation shortcuts."),
                stream_reset,
                stream_rows.boxed(),
                &p,
            ));
        }
    }

    // 2. Per-Plugin Keybinds
    for plug in ctx.plugins {
        if plug.keybind_specs.is_empty() {
            continue;
        }
        let plug_overrides = shell_settings.plugin_keybinds.get(&plug.plugin_id);
        let has_plug_overrides = plug_overrides.is_some_and(|m| !m.is_empty())
            || ctx.keybind_drafts.keys().any(|k| {
                matches!(
                    k,
                    KeybindDraftKey::Plugin { plugin_id, .. } if plugin_id == &plug.plugin_id
                )
            });

        let mut plug_rows: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
            column![].spacing(8);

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
                let draft_key = KeybindDraftKey::Plugin {
                    plugin_id: plug.plugin_id.clone(),
                    action_id: spec.action_id.clone(),
                };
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
                let is_invalid = parse_keybind_sequence_csv(&shown_csv).is_err();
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
                    settings_reset_chip(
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
            let plug_reset = has_plug_overrides.then(|| {
                (
                    "Reset Section".to_string(),
                    ShellSettingsMessage::ResetAllPluginKeybinds(plug.plugin_id.clone()),
                )
            });
            col = col.push(settings_card(
                plug.plugin_name.clone(),
                None,
                plug_reset,
                plug_rows.boxed(),
                &p,
            ));
        }
    }

    scrollable(col)
        .auto_scroll(true)
        .smooth_scroll(shell_settings.smooth_wheel_scrolling)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

fn privacy_colored_pill<'a, M: 'a>(
    label: impl Into<String>,
    fg_and_border: iced::Color,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    container(
        text(label.into())
            .size(11)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(fg_and_border),
    )
    .padding([3, 8])
    .style(move |_theme| container::Style {
        background: Some(p.bg_input.into()),
        border: Border {
            color: fg_and_border,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    })
    .boxed()
}

fn view_privacy_section<'a>(
    ctx: &SettingsViewContext<'_>,
    detail_width: f32,
    palette: &AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let p = *palette;
    let vm = ctx.privacy_vm;
    let input_w = if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
        Length::Fill
    } else {
        Length::Fixed(320.0)
    };

    // 1. Privacy & HTTP User-Agent Policy Card
    let acct_state_label = if vm.use_account_cookies_in_private_tabs {
        "Enabled"
    } else {
        "Disabled"
    };
    let acct_checkbox = container(
        checkbox(vm.use_account_cookies_in_private_tabs)
            .label(acct_state_label)
            .size(15)
            .text_size(12)
            .style(move |_theme, status| checkbox_style(&p, status))
            .on_toggle(ShellSettingsMessage::ToggleUseAccountCookiesInPrivateTabs),
    )
    .id(settings_privacy_account_in_private_toggle_id())
    .boxed();
    let acct_row = settings_row(
        "Use Account Cookies in Private Tabs",
        Some(
            "Allow Private Tabs and Private Windows to send AccountCookies (login and session tokens). Set-Cookie updates in Private Tabs remain ephemeral in RAM and are never written to disk.",
        ),
        acct_checkbox,
        detail_width,
        &p,
    );

    let default_ua_input = text_input(
        DEFAULT_SHELL_USER_AGENT,
        vm.default_user_agent_draft.clone(),
    )
    .size(12)
    .padding([6, 10])
    .width(input_w)
    .style(move |_theme, status| text_input_style(&p, status))
    .on_input(ShellSettingsMessage::SetDefaultUserAgent)
    .boxed();

    let reset_ua_btn: Element<'a, ShellSettingsMessage> = if vm.is_default_user_agent_modified {
        settings_reset_chip("Reset", &p, ShellSettingsMessage::ResetDefaultUserAgent)
    } else {
        button(
            text("Reset")
                .size(11)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .padding([4, 8])
        .style(move |_theme, _status| toolbar_disabled_button_style(&p))
        .boxed()
    };

    let ua_controls = row![default_ua_input, reset_ua_btn]
        .spacing(6)
        .align_y(Alignment::Center)
        .wrap()
        .boxed();

    let default_ua_row = settings_row(
        "Global Default HTTP User-Agent",
        Some(
            "Standard browser User-Agent sent when a domain does not have an imported or custom User-Agent binding.",
        ),
        ua_controls,
        detail_width,
        &p,
    );

    let policy_card = container(settings_card(
        "Privacy & HTTP User-Agent Policy",
        Some(
            "Control how AccountCookies behave in Private Tabs and configure the global fallback HTTP User-Agent.",
        ),
        None,
        column![acct_row, default_ua_row]
            .spacing(12)
            .width(Length::Fill)
            .boxed(),
        &p,
    ))
    .id(settings_privacy_policy_card_id())
    .width(Length::Fill)
    .boxed();

    // 2. Import Cookies & Browser Clearance Card
    let mut scope_row = row![toolbar_toggle_button(
        "All Enabled Plugins",
        vm.import_scope == ALL_PLUGINS_COOKIE_SCOPE,
        &p,
        ShellSettingsMessage::SelectCookieImportScope(ALL_PLUGINS_COOKIE_SCOPE.to_string()),
    )]
    .spacing(6)
    .align_y(Alignment::Center);
    for target in &vm.targets {
        scope_row = scope_row.push(toolbar_toggle_button(
            target.plugin_name.clone(),
            vm.import_scope == target.plugin_id,
            &p,
            ShellSettingsMessage::SelectCookieImportScope(target.plugin_id.clone()),
        ));
    }

    let mut dom_scope_row = row![toolbar_toggle_button(
        "Auto-detect",
        vm.import_domain_draft.trim().is_empty(),
        &p,
        ShellSettingsMessage::SetCookieImportDomain(String::new()),
    )]
    .spacing(6)
    .align_y(Alignment::Center);
    for dom in &vm.import_domain_pills {
        dom_scope_row = dom_scope_row.push(toolbar_toggle_button(
            dom.clone(),
            vm.import_domain_draft.trim().eq_ignore_ascii_case(dom),
            &p,
            ShellSettingsMessage::SetCookieImportDomain(dom.clone()),
        ));
    }
    dom_scope_row = dom_scope_row.push(
        text_input("e.g. desuarchive.org", vm.import_domain_draft.clone())
            .size(12)
            .padding([5, 8])
            .width(Length::Fixed(180.0))
            .style(move |_theme, status| text_input_style(&p, status))
            .on_input(ShellSettingsMessage::SetCookieImportDomain)
            .boxed(),
    );

    let import_text_box = text_input(
        "Paste Copy as cURL, Request Headers, Cookie-Editor JSON, or cookies.txt…",
        vm.import_text_draft.clone(),
    )
    .size(12)
    .padding([6, 10])
    .width(Length::Fill)
    .style(move |_theme, status| text_input_style(&p, status))
    .on_input(ShellSettingsMessage::SetCookieImportText)
    .on_submit(ShellSettingsMessage::ImportCookiesFromText)
    .boxed();

    let import_text_btn: Element<'a, ShellSettingsMessage> = if !vm.import_text_draft.trim().is_empty()
    {
        toolbar_toggle_button(
            "Import Text",
            true,
            &p,
            ShellSettingsMessage::ImportCookiesFromText,
        )
    } else {
        button(
            text("Import Text")
                .size(12)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .padding([4, 8])
        .style(move |_theme, _status| toolbar_disabled_button_style(&p))
        .boxed()
    };

    let paste_btn = container(toolbar_button(
        "📋 Paste & Import Clipboard",
        &p,
        ShellSettingsMessage::PasteAndImportCookies,
    ))
    .id(settings_privacy_paste_import_button_id())
    .boxed();

    let file_btn = toolbar_button(
        "📂 Import Cookie File…",
        &p,
        ShellSettingsMessage::BrowseCookieImportFile,
    );

    let local_browser_btn = container(toolbar_button(
        "🌐 Import from Local Browser",
        &p,
        ShellSettingsMessage::ImportCookiesFromLocalBrowser,
    ))
    .id(settings_privacy_local_browser_import_button_id())
    .boxed();

    let import_actions_row = row![import_text_btn, paste_btn, file_btn, local_browser_btn]
        .spacing(6)
        .align_y(Alignment::Center)
        .wrap()
        .boxed();

    let import_body = column![
        text("Target Plugin Scope")
            .size(13)
            .color(p.text_primary)
            .boxed(),
        scope_row.wrap().boxed(),
        text("Optional Domain Scope (for hostless Cookie: strings)")
            .size(11)
            .color(p.text_muted)
            .boxed(),
        dom_scope_row.wrap().boxed(),
        import_text_box,
        import_actions_row,
    ]
    .spacing(8)
    .width(Length::Fill)
    .boxed();

    let import_card = container(settings_card(
        "Import Cookies & Browser Clearance",
        Some(
            "Import Cloudflare clearance and session cookies from DevTools Copy as cURL, HTTP headers, Cookie-Editor JSON, Netscape cookies.txt, or local Firefox and Chromium profiles.",
        ),
        None,
        import_body,
        &p,
    ))
    .id(settings_privacy_import_card_id())
    .width(Length::Fill)
    .boxed();

    // 3. Stored Cookies & Per-Domain User-Agent Card
    let inspector_body: Element<'a, ShellSettingsMessage> = if vm.targets.is_empty() {
        text("No enabled plugins use cookie storage.")
            .size(12)
            .color(p.text_muted)
            .boxed()
    } else {
        let mut insp_col: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
            column![].spacing(10).width(Length::Fill);

        let mut plug_row = row![].spacing(6).align_y(Alignment::Center);
        for target in &vm.targets {
            let is_active = vm.active_plugin_id.as_deref() == Some(target.plugin_id.as_str());
            let warn_suffix = if target.has_warning { " ⚠" } else { "" };
            let lbl = format!(
                "{} ({}){}",
                target.plugin_name, target.total_cookies, warn_suffix
            );
            plug_row = plug_row.push(toolbar_toggle_button(
                lbl,
                is_active,
                &p,
                ShellSettingsMessage::SelectCookieInspectorPlugin(target.plugin_id.clone()),
            ));
        }
        if let Some(ref pid) = vm.active_plugin_id
            && vm.active_plugin_total_cookies > 0
        {
            plug_row = plug_row.push(settings_danger_button(
                "Clear Plugin Cookies",
                &p,
                ShellSettingsMessage::ClearPluginCookies {
                    plugin_id: pid.clone(),
                },
            ));
        }
        insp_col = insp_col.push(plug_row.wrap().boxed());

        if !vm.domains.is_empty() {
            let mut dom_row = row![].spacing(6).align_y(Alignment::Center);
            for dom in &vm.domains {
                let is_active = vm.active_domain.as_deref() == Some(dom.domain_key.as_str());
                let flag = if dom.is_cf_challenged {
                    " ⚠ CF"
                } else if dom.has_unverified_clearance_ua {
                    " ⚠ UA"
                } else {
                    ""
                };
                let lbl = format!("{} ({}){}", dom.domain_key, dom.cookie_count, flag);
                dom_row = dom_row.push(toolbar_toggle_button(
                    lbl,
                    is_active,
                    &p,
                    ShellSettingsMessage::SelectCookieInspectorDomain(dom.domain_key.clone()),
                ));
            }
            insp_col = insp_col.push(dom_row.wrap().boxed());
        }

        if let (Some(pid), Some(dom)) = (&vm.active_plugin_id, &vm.active_domain) {
            let mut badges_row = row![toolbar_pill(dom.clone(), &p)]
                .spacing(6)
                .align_y(Alignment::Center);
            if vm.active_domain_is_cf_challenged {
                badges_row = badges_row.push(privacy_colored_pill("⚠ CF Challenge", p.danger, &p));
            }
            if vm.active_domain_has_unverified_clearance_ua {
                badges_row = badges_row.push(privacy_colored_pill(
                    "⚠ Unmatched UA",
                    p.accent_orange,
                    &p,
                ));
            } else if vm.active_domain_has_custom_ua {
                badges_row = badges_row.push(privacy_colored_pill(
                    "✓ Bound User-Agent",
                    p.accent_green,
                    &p,
                ));
            } else {
                badges_row = badges_row.push(toolbar_pill("Global Default User-Agent", &p));
            }
            insp_col = insp_col.push(badges_row.wrap().boxed());

            if vm.active_domain_has_unverified_clearance_ua {
                let warn_box = container(
                    text(format!(
                        "⚠ cf_clearance is stored for {dom} without a matched browser User-Agent. Cloudflare binds cf_clearance to the exact User-Agent that solved the challenge — set this domain's User-Agent below or re-import via Copy as cURL or Import from Local Browser."
                    ))
                    .size(11)
                    .color(p.accent_orange),
                )
                .id(settings_privacy_unmatched_ua_warning_id())
                .width(Length::Fill)
                .padding(10)
                .style(move |_theme| container::Style {
                    background: Some(p.bg_input.into()),
                    border: Border {
                        color: p.accent_orange,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .boxed();
                insp_col = insp_col.push(warn_box);
            }

            let pid_for_ua = pid.clone();
            let dom_for_ua = dom.clone();
            let dom_ua_input = text_input(
                "Uses global default HTTP User-Agent",
                vm.active_domain_user_agent_draft.clone(),
            )
            .size(12)
            .padding([6, 10])
            .width(if detail_width < SETTINGS_ROW_STACK_BREAKPOINT {
                Length::Fill
            } else {
                Length::Fixed(260.0)
            })
            .style(move |_theme, status| text_input_style(&p, status))
            .on_input(move |val| ShellSettingsMessage::SetCookieDomainUserAgent {
                plugin_id: pid_for_ua.clone(),
                domain_key: dom_for_ua.clone(),
                user_agent: val,
            })
            .boxed();

            let mut dom_ua_ctrl_row = row![dom_ua_input].spacing(6).align_y(Alignment::Center);
            if vm.active_domain_has_custom_ua || !vm.active_domain_user_agent_draft.is_empty() {
                dom_ua_ctrl_row = dom_ua_ctrl_row.push(settings_reset_chip(
                    "Clear UA",
                    &p,
                    ShellSettingsMessage::ClearCookieDomainUserAgent {
                        plugin_id: pid.clone(),
                        domain_key: dom.clone(),
                    },
                ));
            }
            insp_col = insp_col.push(settings_row(
                "Domain HTTP User-Agent",
                Some("Overrides the global User-Agent strictly for requests to this domain."),
                dom_ua_ctrl_row.wrap().boxed(),
                detail_width,
                &p,
            ));

            if vm.cookies.is_empty() {
                insp_col = insp_col.push(
                    text(format!("No cookies stored for {dom}."))
                        .size(12)
                        .color(p.text_muted)
                        .boxed(),
                );
            } else {
                let mut cookies_col: iced::widget::Column<Element<'a, ShellSettingsMessage>> =
                    column![].spacing(6).width(Length::Fill);
                for cookie in &vm.cookies {
                    let class_btn = container(toolbar_toggle_button(
                        cookie.class.label(),
                        cookie.class == CookieClass::Access,
                        &p,
                        ShellSettingsMessage::ToggleCookieClass {
                            plugin_id: pid.clone(),
                            domain_key: dom.clone(),
                            cookie_name: cookie.name.clone(),
                        },
                    ))
                    .id(settings_privacy_cookie_class_button_id(&cookie.name))
                    .boxed();

                    let exp_pill = if cookie.is_expired {
                        privacy_colored_pill("⚠ Expired", p.danger, &p)
                    } else {
                        toolbar_pill(cookie.expiry_label.clone(), &p)
                    };

                    let del_btn = settings_reset_chip(
                        "✕",
                        &p,
                        ShellSettingsMessage::DeleteStoredCookie {
                            plugin_id: pid.clone(),
                            domain_key: dom.clone(),
                            cookie_name: cookie.name.clone(),
                        },
                    );

                    let mut crow = row![
                        text(cookie.name.clone()).size(13).color(p.text_primary),
                        text(cookie.value_preview.clone())
                            .size(11)
                            .color(p.text_muted),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center);
                    if cookie.path != "/" {
                        crow = crow.push(toolbar_pill(cookie.path.clone(), &p));
                    }
                    crow = crow.push(class_btn).push(exp_pill).push(del_btn);

                    let cookie_box = container(crow.wrap())
                        .width(Length::Fill)
                        .padding([6, 10])
                        .style(move |_theme| container::Style {
                            background: Some(p.bg_surface.into()),
                            border: Border {
                                color: p.border_subtle,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        })
                        .boxed();
                    cookies_col = cookies_col.push(cookie_box);
                }
                insp_col = insp_col.push(cookies_col.boxed());
            }

            if !vm.cookies.is_empty() || vm.active_domain_has_custom_ua {
                let clear_dom_btn = container(toolbar_button(
                    "Clear Domain",
                    &p,
                    ShellSettingsMessage::ClearCookieDomain {
                        plugin_id: pid.clone(),
                        domain_key: dom.clone(),
                    },
                ))
                .id(settings_privacy_clear_domain_button_id())
                .boxed();
                insp_col = insp_col.push(clear_dom_btn);
            }
        }

        insp_col.boxed()
    };

    let inspector_card = container(settings_card(
        "Stored Cookies & Per-Domain User-Agent",
        Some(
            "Inspect per-plugin origin jars, verify Cloudflare User-Agent bindings, and toggle cookies between Access and Account privacy classes.",
        ),
        None,
        inspector_body,
        &p,
    ))
    .id(settings_privacy_inspector_card_id())
    .width(Length::Fill)
    .boxed();

    // 4. Fallback External Browser Command Card
    let fallback_val = ctx.fallback_browser_draft.to_string();
    let browser_input = text_input("e.g. firefox --new-tab %u", fallback_val)
        .size(13)
        .padding([6, 10])
        .width(input_w)
        .style(move |_theme, status| text_input_style(&p, status))
        .on_input(ShellSettingsMessage::SetFallbackBrowser)
        .boxed();

    let browser_card = settings_card(
        "Fallback External Browser Command",
        Some(
            "Used when opening unclaimed links and prevents recursive OS default-browser loops when Bough handles HTTP links.",
        ),
        None,
        settings_row(
            "Browser Command",
            Some("Optional explicit command (for example: firefox or chromium %u)."),
            browser_input,
            detail_width,
            &p,
        ),
        &p,
    );

    // 5. Closed Tabs & Windows History Card
    let history_card = settings_card(
        "Closed Tabs & Windows History",
        Some(
            "Private tabs and private windows never touch disk and automatically purge RAM caches when closed.",
        ),
        None,
        settings_row(
            "Recently Closed History",
            Some("Clears recently closed tabs and windows from the current session."),
            toolbar_button(
                "Clear Closed History",
                &p,
                ShellSettingsMessage::ClearClosedHistory,
            ),
            detail_width,
            &p,
        ),
        &p,
    );

    scrollable(
        column![
            policy_card,
            import_card,
            inspector_card,
            browser_card,
            history_card
        ]
        .spacing(14)
        .padding(20),
    )
    .auto_scroll(true)
    .smooth_scroll(ctx.shell_settings.smooth_wheel_scrolling)
    .width(Length::Fill)
    .height(Length::Fill)
    .boxed()
}

fn view_plugins_section<'a>(
    plugins: &[PluginSettingsSummary],
    detail_width: f32,
    smooth_wheel_scrolling: bool,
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

        col = col.push(settings_card(
            format!("#{} {}", idx + 1, plug.plugin_name),
            None,
            None,
            card_inner,
            &p,
        ));
    }

    scrollable(col)
        .auto_scroll(true)
        .smooth_scroll(smooth_wheel_scrolling)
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

    let default_backup_str = ctx
        .profile
        .default_settings_backup_path()
        .to_string_lossy()
        .into_owned();
    let show_backup_reset = backup_ui.backup_path.trim() != default_backup_str;

    let backup_path_row = settings_path_row(
        SettingsPathRowSpec::new(
            "Settings Bundle Backup File",
            "Path to settings-backup.json...",
            backup_ui.backup_path,
            &default_backup_str,
            ShellSettingsMessage::BackupPathChanged,
            ShellSettingsMessage::BrowseSettingsBackupFile,
        )
        .on_open_folder(ShellSettingsMessage::OpenBackupFolder)
        .on_reset(show_backup_reset.then_some(ShellSettingsMessage::ResetSettingsBackupPath)),
        &p,
    );

    let bundle_body = column![
        backup_path_row,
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
    .spacing(10)
    .boxed();

    let bundle_card = settings_card(
        "Export & Import Settings Bundle",
        Some("Saves or restores Browser Shell preferences and every registered plugin's configuration in a single portable JSON file. Authentication cookies, open tab sessions, and downloaded archives are never exported or overwritten."),
        None,
        bundle_body,
        &p,
    );

    let default_config_str = ctx.profile.default_config_dir.to_string_lossy().into_owned();
    let default_data_str = ctx.profile.default_data_dir.to_string_lossy().into_owned();
    let default_session_str = ctx
        .profile
        .default_session_file_path()
        .to_string_lossy()
        .into_owned();

    let active_config_str = ctx.profile.config_dir.to_string_lossy().into_owned();
    let active_data_str = ctx.profile.data_dir.to_string_lossy().into_owned();
    let active_session_str = ctx
        .profile
        .session_file_path()
        .to_string_lossy()
        .into_owned();

    let is_config_custom = ctx.profile.config_dir != ctx.profile.default_config_dir;
    let is_data_custom = ctx.profile.data_dir != ctx.profile.default_data_dir;
    let is_session_custom = ctx.profile.custom_session_file.is_some();

    let show_config_reset = is_config_custom || ctx.config_dir_draft.trim() != default_config_str;
    let show_data_reset = is_data_custom || ctx.data_dir_draft.trim() != default_data_str;
    let show_session_reset =
        is_session_custom || ctx.session_file_draft.trim() != default_session_str;

    let profile_paths_body = column![
        settings_path_row(
            SettingsPathRowSpec::new(
                "Config Directory",
                "Path to config directory...",
                ctx.config_dir_draft,
                &active_config_str,
                ShellSettingsMessage::ProfileConfigDirChanged,
                ShellSettingsMessage::BrowseProfileConfigDir,
            )
            .show_active_caption(is_config_custom)
            .on_save(ShellSettingsMessage::SaveProfileConfigDir)
            .on_open_folder(ShellSettingsMessage::OpenProfileConfigFolder)
            .on_reset(show_config_reset.then_some(ShellSettingsMessage::ResetProfileConfigDir)),
            &p,
        ),
        settings_path_row(
            SettingsPathRowSpec::new(
                "Data Directory",
                "Path to data directory...",
                ctx.data_dir_draft,
                &active_data_str,
                ShellSettingsMessage::ProfileDataDirChanged,
                ShellSettingsMessage::BrowseProfileDataDir,
            )
            .show_active_caption(is_data_custom)
            .on_save(ShellSettingsMessage::SaveProfileDataDir)
            .on_open_folder(ShellSettingsMessage::OpenProfileDataFolder)
            .on_reset(show_data_reset.then_some(ShellSettingsMessage::ResetProfileDataDir)),
            &p,
        ),
        settings_path_row(
            SettingsPathRowSpec::new(
                "Session File",
                "Path to tab_tree_session.json...",
                ctx.session_file_draft,
                &active_session_str,
                ShellSettingsMessage::ProfileSessionFileChanged,
                ShellSettingsMessage::BrowseProfileSessionFile,
            )
            .show_active_caption(is_session_custom)
            .on_save(ShellSettingsMessage::SaveProfileSessionFile)
            .on_open_folder(ShellSettingsMessage::OpenProfileSessionFolder)
            .on_reset(show_session_reset.then_some(ShellSettingsMessage::ResetProfileSessionFile)),
            &p,
        ),
    ]
    .spacing(12)
    .boxed();

    let profile_paths_card = settings_card(
        "Active Profile Paths",
        Some("Configure where Browser Shell preferences, plugin data, and Tree Style Tab sessions are stored for this profile."),
        None,
        profile_paths_body,
        &p,
    );

    let is_confirming_all = matches!(ctx.pending_reset, Some(PendingSettingsReset::AllSettings));

    let reset_controls: Element<'a, ShellSettingsMessage> = if is_confirming_all {
        column![
            text("Confirm resetting all Browser Shell and plugin settings to factory defaults?")
                .size(13)
                .color(p.danger),
            row![
                settings_danger_button(
                    "Confirm Reset All",
                    &p,
                    ShellSettingsMessage::ConfirmPendingReset,
                ),
                toolbar_button(
                    "Cancel",
                    &p,
                    ShellSettingsMessage::CancelPendingReset,
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
        ]
        .spacing(8)
        .boxed()
    } else {
        settings_danger_button(
            "Reset All Settings to Default",
            &p,
            ShellSettingsMessage::RequestResetAllSettings,
        )
    };

    let reset_card = settings_card(
        "Reset All Settings to Default",
        Some("Restores factory defaults across Browser Shell themes, keybindings, plugin routing, profile paths, and all registered plugin settings immediately. Cookies, open tabs, and local archives are preserved."),
        None,
        reset_controls,
        &p,
    );

    let body_col: iced::widget::Column<Element<'a, ShellSettingsMessage>> = column![
        bundle_card,
        profile_paths_card,
        reset_card,
    ]
    .spacing(14)
    .padding(20);

    scrollable(body_col)
        .auto_scroll(true)
        .smooth_scroll(ctx.shell_settings.smooth_wheel_scrolling)
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}
