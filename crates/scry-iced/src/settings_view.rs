use scry_core::{ImageScalingMode, SidebarTabStyle};
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length, Size, Widget};

use crate::page_layout::PageLayout;
pub use crate::plugin::SettingsStatus;
use crate::theme::{AppPalette, text_input_style};
use crate::toolbar::Toolbar;

/// Settings surface width threshold below which the `210px` left rail collapses into a wrapping top bar.
pub const SETTINGS_TOP_NAV_BREAKPOINT: f32 = 680.0;

/// Fixed height reserved at the bottom of `SettingsWindow` / `SettingsTab` for non-shifting status notifications.
pub const SETTINGS_STATUS_FOOTER_HEIGHT: f32 = 28.0;

/// Stable widget identifier for the main settings content area above the status footer.
pub const SETTINGS_DETAIL_PANE_ID: &str = "scry_settings_detail_pane";

/// Stable widget identifier for the fixed-height persistent bottom status footer.
pub const SETTINGS_STATUS_FOOTER_ID: &str = "scry_settings_status_footer";

/// Stable widget identifier for the `SettingsWindow` toolbar `SettingsSearch` input.
pub const SETTINGS_WINDOW_SEARCH_ID: &str = "scry_settings_window_search";

/// Stable widget identifier for the `SettingsTab` toolbar `SettingsSearch` input.
pub const SETTINGS_TAB_SEARCH_ID: &str = "scry_settings_tab_search";

/// Returns the stable `iced::widget::Id` for the `SettingsSearch` toolbar input on either surface.
pub fn settings_search_input_id(is_window: bool) -> iced::widget::Id {
    iced::widget::Id::new(if is_window {
        SETTINGS_WINDOW_SEARCH_ID
    } else {
        SETTINGS_TAB_SEARCH_ID
    })
}

/// Stable widget identifier for an [`ImageScalingMode`] selector button inside `SettingsWindow` / `SettingsTab`.
pub fn settings_image_scaling_button_id(mode: ImageScalingMode) -> iced::widget::Id {
    iced::widget::Id::from(format!("scry_settings_image_scaling_{}", mode.id()))
}

/// Stable widget identifier for a [`SidebarTabStyle`] selector button inside `SettingsWindow` / `SettingsTab`.
pub fn settings_sidebar_tab_style_button_id(style: SidebarTabStyle) -> iced::widget::Id {
    iced::widget::Id::from(format!("scry_settings_sidebar_tab_style_{}", style.id()))
}

/// Stable widget identifier for the mouse-wheel smooth scrolling toggle container inside `SettingsWindow` / `SettingsTab`.
pub fn settings_smooth_wheel_scrolling_id() -> iced::widget::Id {
    iced::widget::Id::new("scry_settings_smooth_wheel_scrolling")
}

/// Stable widget identifier for the keyboard/navigation smooth scrolling toggle container inside `SettingsWindow` / `SettingsTab`.
pub fn settings_smooth_keyboard_scrolling_id() -> iced::widget::Id {
    iced::widget::Id::new("scry_settings_smooth_keyboard_scrolling")
}

/// Stable widget identifier for the Privacy & HTTP User-Agent Policy card in `Session & Privacy`.
pub fn settings_privacy_policy_card_id() -> iced::widget::Id {
    iced::widget::Id::new("scry_settings_privacy_policy_card")
}

/// Stable widget identifier for the Import Cookies & Browser Clearance card in `Session & Privacy`.
pub fn settings_privacy_import_card_id() -> iced::widget::Id {
    iced::widget::Id::new("scry_settings_privacy_import_card")
}

/// Stable widget identifier for the Stored Cookies & Per-Domain User-Agent card in `Session & Privacy`.
pub fn settings_privacy_inspector_card_id() -> iced::widget::Id {
    iced::widget::Id::new("scry_settings_privacy_inspector_card")
}

/// Stable widget identifier for the `"Use Account Cookies in Private Tabs"` checkbox in `Session & Privacy`.
pub fn settings_privacy_account_in_private_toggle_id() -> iced::widget::Id {
    iced::widget::Id::new("scry_settings_privacy_account_in_private_toggle")
}

/// Stable widget identifier for the `"Paste & Import Clipboard"` button in `Session & Privacy`.
pub fn settings_privacy_paste_import_button_id() -> iced::widget::Id {
    iced::widget::Id::new("scry_settings_privacy_paste_import_btn")
}

/// Stable widget identifier for the `"Import from Local Browser"` button in `Session & Privacy`.
pub fn settings_privacy_local_browser_import_button_id() -> iced::widget::Id {
    iced::widget::Id::new("scry_settings_privacy_local_browser_import_btn")
}

/// Stable widget identifier for the missing-`User-Agent` warning callout in `Session & Privacy`.
pub fn settings_privacy_unmatched_ua_warning_id() -> iced::widget::Id {
    iced::widget::Id::new("scry_settings_privacy_unmatched_ua_warning")
}

/// Stable widget identifier for a stored cookie's `Access` / `Account` class toggle button.
pub fn settings_privacy_cookie_class_button_id(cookie_name: &str) -> iced::widget::Id {
    iced::widget::Id::from(format!("scry_settings_cookie_class_{cookie_name}"))
}

/// Stable widget identifier for the `"Clear Domain"` button in `Session & Privacy`.
pub fn settings_privacy_clear_domain_button_id() -> iced::widget::Id {
    iced::widget::Id::new("scry_settings_privacy_clear_domain_btn")
}

pub use scry_runtime::{
    ALL_PLUGINS_COOKIE_SCOPE, KeybindDraftKey, KeybindScopeFilter, KeybindTarget,
    PendingSettingsReset, PluginSettingsSummary, RecordingTarget, SettingsBackupStatus,
    ShellSettingsMessage, UNIFIED_FEED_KEYBIND_SCOPE, ordered_settings_sections,
};

/// Borrowed outer chrome state required to render `SettingsWindow` or `scry://settings` (`SettingsTab`).
pub(crate) struct SettingsViewContext<'a> {
    pub active_section: &'a str,
    pub surface_size: Size,
    pub is_standalone: bool,
    pub is_standalone_window: bool,
    pub active_plugin: Option<(&'a str, &'a str)>,
    pub pending_reset: Option<&'a PendingSettingsReset>,
    pub settings_status: Option<&'a SettingsStatus>,
    pub smooth_wheel_scrolling: bool,
    pub ui_font_size: u16,
    pub plugins: &'a [PluginSettingsSummary],
    pub search_query: &'a str,
    pub search_results_active: bool,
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
    section_body: Element<'a, M>,
    map_shell_msg: impl Fn(ShellSettingsMessage) -> M + Copy + 'a,
    palette: &AppPalette,
) -> Element<'a, M> {
    let p = *palette;
    let use_top_nav = ctx.surface_size.width < SETTINGS_TOP_NAV_BREAKPOINT;

    let header_pill = if ctx.search_results_active {
        "Search".to_string()
    } else {
        active_section_title(ctx.active_section, ctx.plugins)
    };
    let ui_font_size = ctx.ui_font_size;
    let tb_title_pt = crate::toolbar::scaled_toolbar_pt(14.0, ui_font_size);
    let tb_input_pt = crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size);
    let tb_icon_pt = crate::toolbar::scaled_toolbar_pt(11.0, ui_font_size);
    let mut tb = Toolbar::new(palette)
        .ui_font_size(ui_font_size)
        .push_left(crate::icons::icon_label(
            scry_core::IconId::Gear,
            tb_title_pt,
            p.text_primary,
            "Settings",
            tb_title_pt,
            p.text_primary,
        ))
        .push_pill(header_pill);

    let search_w = crate::toolbar::scaled_toolbar_width(
        if use_top_nav { 148.0 } else { 196.0 },
        ui_font_size,
    );
    let search_input = text_input("Search settings…", ctx.search_query.to_string())
        .id(settings_search_input_id(ctx.is_standalone_window))
        .size(tb_input_pt)
        .padding([4, 8])
        .width(Length::Fixed(search_w))
        .style(move |_theme, status| text_input_style(&p, status))
        .on_input(move |q| map_shell_msg(ShellSettingsMessage::SetSettingsSearchQuery(q)))
        .on_submit(map_shell_msg(ShellSettingsMessage::ShowSettingsSearchResults));
    let clear_w = crate::toolbar::scaled_toolbar_width(26.0, ui_font_size);
    let clear_slot: Element<'a, M> = if !ctx.search_query.is_empty() {
        container(crate::icons::toolbar_icon_button(
            scry_core::IconId::Xmark,
            tb_icon_pt,
            &p,
            None,
            "Clear Search",
            map_shell_msg(ShellSettingsMessage::ClearSettingsSearch),
        ))
        .width(Length::Fixed(clear_w))
        .align_x(iced::alignment::Horizontal::Center)
        .boxed()
    } else {
        Space::new().width(Length::Fixed(clear_w)).boxed()
    };
    let search_group = row![search_input, clear_slot]
        .spacing(4)
        .align_y(Alignment::Center);
    tb = tb.push_right(search_group.boxed());

    if let Some((pid, pname)) = ctx.active_plugin {
        tb = tb.push_right_button(
            format!("Reset {pname}…"),
            map_shell_msg(ShellSettingsMessage::RequestResetPluginSettings {
                plugin_id: pid.to_string(),
                plugin_name: pname.to_string(),
            }),
        );
    }
    tb = tb.push_right_button(
        "Reset All…",
        map_shell_msg(ShellSettingsMessage::RequestResetAllSettings),
    );
    if ctx.is_standalone_window {
        tb = tb.push_right(crate::icons::toolbar_icon_label_button(
            scry_core::IconId::Xmark,
            tb_icon_pt,
            "Close",
            tb_input_pt,
            &p,
            None,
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
                ui_font_size,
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
                ui_font_size,
                p,
            )
            .map(map_shell_msg)
            .boxed(),
        ),
        _ => None,
    };

    let body_content: Element<'a, M> = if !ctx.search_results_active && !ctx.search_query.trim().is_empty() {
        let back_banner = container(
            row![
                crate::icons::toolbar_icon_label_button(
                    scry_core::IconId::ArrowLeft,
                    tb_icon_pt,
                    "Back to search results",
                    tb_input_pt,
                    &p,
                    None,
                    map_shell_msg(ShellSettingsMessage::ShowSettingsSearchResults),
                ),
                text(format!("Query: \"{}\"", ctx.search_query.trim()))
                    .size(tb_input_pt)
                    .color(p.text_muted),
                Space::new().width(Length::Fill),
                crate::toolbar::toolbar_button_scaled(
                    "Clear",
                    &p,
                    ui_font_size,
                    map_shell_msg(ShellSettingsMessage::ClearSettingsSearch),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Length::Fill),
        )
        .padding([8, 12])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(p.bg_card.into()),
            border: iced::Border {
                color: p.accent,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        });
        column![back_banner, section_body]
            .spacing(12)
            .width(Length::Fill)
            .boxed()
    } else {
        section_body
    };

    let smooth_wheel = ctx.smooth_wheel_scrolling;
    let right_pane: Element<'a, M> = crate::scroll_ops::autoscroll_scrollable(
        scrollable(container(body_content).width(Length::Fill).padding(20))
            .smooth_scroll(smooth_wheel)
            .width(Length::Fill)
            .height(Length::Fill),
    );

    let main_area: Element<'a, M> = if use_top_nav {
        let top_nav = build_top_nav_bar(
            ctx.active_section,
            ctx.is_standalone,
            ctx.plugins,
            ui_font_size,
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
            ui_font_size,
            map_shell_msg,
            p,
        );
        row![left_nav, right_pane]
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    };

    // Always keep `main_area` at child index 1 so toggling `top_confirm_banner` preserves
    // `left_nav` and `right_pane` scrollable offsets in Iced's `Tree::diff`.
    let banner_slot: Element<'a, M> = match top_confirm_banner {
        Some(banner) => container(banner).width(Length::Fill).boxed(),
        None => container(Space::new().height(Length::Fixed(0.0)))
            .width(Length::Fill)
            .boxed(),
    };
    let body_with_banner: Element<'a, M> = column![banner_slot, main_area]
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed();

    let detail_pane = container(body_with_banner)
        .id(iced::widget::Id::new(SETTINGS_DETAIL_PANE_ID))
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed();

    let status_footer =
        view_settings_status_footer(ctx.settings_status, ui_font_size, map_shell_msg, p);
    let page_body = column![detail_pane, status_footer]
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed();

    PageLayout::view(toolbar, page_body, palette)
}

fn view_settings_status_footer<'a, M: Clone + 'static>(
    status: Option<&SettingsStatus>,
    ui_font_size: u16,
    map_shell_msg: impl Fn(ShellSettingsMessage) -> M + Copy + 'a,
    p: AppPalette,
) -> Element<'a, M> {
    let msg_pt = crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size);
    let small_pt = crate::toolbar::scaled_toolbar_pt(11.0, ui_font_size);
    let inner: Element<'a, M> = if let Some(st) = status {
        let (icon_id, color) = match st {
            SettingsStatus::Success(_) => (scry_core::IconId::Check, p.accent_green),
            SettingsStatus::Error(_) => (scry_core::IconId::TriangleExclamation, p.danger),
        };
        let msg_box = container(crate::icons::icon_label(
            icon_id,
            msg_pt,
            color,
            st.message(),
            msg_pt,
            color,
        ))
        .width(Length::Fill)
        .clip(true);

        let dismiss_btn = crate::icons::ghost_icon_button(
            scry_core::IconId::Xmark,
            small_pt,
            &p,
            None,
            "Dismiss",
            map_shell_msg(ShellSettingsMessage::DismissSettingsStatus),
        );

        row![msg_box, dismiss_btn]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    } else {
        container(
            text("Changes are saved automatically.")
                .size(small_pt)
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
    ui_font_size: u16,
    p: AppPalette,
) -> Element<'a, ShellSettingsMessage> {
    let inner = row![
        text(prompt.to_string())
            .size(crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size))
            .color(p.text_primary),
        row![
            crate::settings_form::settings_danger_button_scaled(
                confirm_label,
                &p,
                ui_font_size,
                confirm_msg,
            ),
            crate::toolbar::toolbar_button_scaled("Cancel", &p, ui_font_size, cancel_msg),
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
    ui_font_size: u16,
    map_shell_msg: impl Fn(ShellSettingsMessage) -> M + Copy + 'a,
    p: AppPalette,
) -> Element<'a, M> {
    let ui_pt = f32::from(scry_core::normalize_ui_font_size(ui_font_size));
    let sec_hdr_pt = crate::toolbar::scaled_toolbar_pt(11.0, ui_font_size);
    let mut nav_col: iced::widget::Column<Element<'a, M>> = column![].spacing(4).padding(12);
    nav_col = nav_col.push(text("Shell").size(sec_hdr_pt).color(p.text_muted).boxed());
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
        "Media & Playback",
        active_section == "media",
        ui_pt,
        p,
        map_shell_msg(ShellSettingsMessage::SelectSection("media".to_string())),
    ));
    nav_col = nav_col.push(section_nav_btn(
        "Screenshots",
        active_section == "screenshots",
        ui_pt,
        p,
        map_shell_msg(ShellSettingsMessage::SelectSection(
            "screenshots".to_string(),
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
                .size(sec_hdr_pt)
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

    container(crate::scroll_ops::autoscroll_scrollable(
        scrollable(nav_col)
            .smooth_scroll(smooth_wheel_scrolling)
            .height(Length::Fill)
            .width(Length::Fill),
    ))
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
    ui_font_size: u16,
    map_shell_msg: impl Fn(ShellSettingsMessage) -> M + Copy + 'a,
    p: AppPalette,
) -> Element<'a, M> {
    let mut nav_row: iced::widget::Row<Element<'a, M>> =
        row![].spacing(4).align_y(Alignment::Center);

    let shell_items: &[(&str, &str, bool)] = &[
        ("appearance", "Appearance", true),
        ("media", "Media & Playback", true),
        ("screenshots", "Screenshots", true),
        ("keybindings", "Keybindings", true),
        ("privacy", "Session & Privacy", true),
        ("plugins", "Plugins", !is_standalone),
        ("backup", "Backup & Reset", true),
    ];
    for &(id, label, show) in shell_items {
        if !show {
            continue;
        }
        nav_row = nav_row.push(crate::toolbar::toolbar_toggle_button_scaled(
            label,
            active_section == id,
            &p,
            ui_font_size,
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
            nav_row = nav_row.push(crate::toolbar::toolbar_toggle_button_scaled(
                chip_label,
                is_sel,
                &p,
                ui_font_size,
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
    let norm = scry_runtime::normalize_settings_section_id(active_section);
    match norm.as_str() {
        "appearance" => "Appearance".to_string(),
        "media" => "Media & Playback".to_string(),
        "screenshots" => "Screenshots".to_string(),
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
    button(text(label.into()).size(font_size))
        .width(Length::Fill)
        .padding([7, 10])
        .style(move |_theme, status| {
            let hovered = matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            );
            let bg = if is_active {
                if hovered { p.accent_hover } else { p.accent }
            } else if hovered {
                p.bg_card_hover
            } else {
                p.bg_surface
            };
            let fg = if is_active {
                crate::theme::contrast_text_on_color(&p, bg)
            } else {
                p.text_primary
            };
            iced::widget::button::Style {
                background: Some(bg.into()),
                border: iced::Border {
                    color: bg,
                    width: 1.0,
                    radius: 5.0.into(),
                },
                text_color: fg,
                ..Default::default()
            }
        })
        .on_press(on_press)
        .boxed()
}
