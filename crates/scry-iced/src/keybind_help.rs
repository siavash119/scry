//! Native Iced centered `KeybindCheatSheet` modal overlay and offscreen PNG poster renderer.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::text::Wrapping;
use iced::widget::{
    Id, Space, Stack, button, column, container, mouse_area, opaque, row, scrollable, text,
    text_input,
};
use iced::{Alignment, Border, Color, Element, Length, Padding, Shadow, Vector, Widget};
use scry_runtime::{
    KeybindCheatSheetAction, KeybindCheatSheetEntry, KeybindCheatSheetGroup,
    KeybindCheatSheetSectionKind, KeybindCheatSheetState, RenderedScreenshot,
};

use crate::input_capture::capture_focused_keyboard;
use crate::screenshot::render_element_to_rendered_screenshot;
use crate::theme::{AppPalette, contrast_text_on_color, text_input_style};
use crate::toolbar::{toolbar_button_style, toolbar_toggle_button_style};

const KEYBIND_HELP_INPUT_ID_PREFIX: &str = "keybind_help_input";
const MODAL_MAX_WIDTH: f32 = 1120.0;

/// Returns the deterministic widget [`Id`] for the `KeybindCheatSheet` filter input
/// associated with `window_id`.
pub fn keybind_help_input_id(window_id: impl Into<Option<iced::window::Id>>) -> Id {
    match window_id.into() {
        Some(wid) => Id::from(format!("{KEYBIND_HELP_INPUT_ID_PREFIX}_{wid}")),
        None => Id::new(KEYBIND_HELP_INPUT_ID_PREFIX),
    }
}

fn section_accent_color(kind: KeybindCheatSheetSectionKind, p: &AppPalette) -> Color {
    match kind {
        KeybindCheatSheetSectionKind::Shell => p.accent,
        KeybindCheatSheetSectionKind::Stream => p.accent_green,
        KeybindCheatSheetSectionKind::Plugin => p.accent_orange,
    }
}

fn build_keycap_pill<'a, M: 'a>(
    chord: &str,
    customized: bool,
    ui_font_size: u16,
    p: AppPalette,
) -> Element<'a, M> {
    let border_col = if customized { p.accent } else { p.border_color };
    let text_col = if customized {
        p.accent
    } else {
        p.text_primary
    };
    container(
        text(chord.to_string())
            .size(crate::toolbar::scaled_toolbar_pt(11.0, ui_font_size))
            .wrapping(Wrapping::None)
            .color(text_col),
    )
    .padding([2, 6])
    .style(move |_theme| container::Style {
        background: Some(p.bg_input.into()),
        border: Border {
            color: border_col,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    })
    .boxed()
}

fn build_entry_row<'a, M: 'a>(
    entry: &KeybindCheatSheetEntry,
    ui_font_size: u16,
    p: AppPalette,
) -> Element<'a, M> {
    let label_pt = crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size);
    let micro_pt = crate::toolbar::scaled_toolbar_pt(10.0, ui_font_size);
    let mut label_row = row![
        text(entry.label.clone())
            .size(label_pt)
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_primary)
            .boxed()
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    if let Some(scope) = entry.scope_badge.as_deref() {
        let fg = p.text_secondary;
        label_row = label_row.push(
            container(
                text(scope.to_string())
                    .size(micro_pt)
                    .wrapping(Wrapping::None)
                    .color(fg),
            )
            .padding([1, 5])
            .style(move |_theme| container::Style {
                background: Some(p.bg_input.into()),
                border: Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            })
            .boxed(),
        );
    }

    let mut chords_row: iced::widget::Row<Element<'a, M>> =
        row![].spacing(4).align_y(Alignment::Center);
    if entry.chords.is_empty() {
        chords_row = chords_row.push(
            text("unbound")
                .size(micro_pt)
                .wrapping(Wrapping::None)
                .color(p.text_muted)
                .boxed(),
        );
    } else {
        for chord in &entry.chords {
            chords_row =
                chords_row.push(build_keycap_pill(chord, entry.is_customized, ui_font_size, p));
        }
    }

    row![label_row, chords_row]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .boxed()
}

fn build_group_card<'a, M: 'a>(
    group: &KeybindCheatSheetGroup,
    ui_font_size: u16,
    p: AppPalette,
) -> Element<'a, M> {
    let accent = section_accent_color(group.section_kind, &p);
    let header_fg = contrast_text_on_color(&p, accent);
    let header = container(
        text(group.title.clone())
            .size(crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size))
            .wrapping(Wrapping::WordOrGlyph)
            .color(header_fg),
    )
    .width(Length::Fill)
    .padding([4, 8])
    .style(move |_theme| container::Style {
        background: Some(accent.into()),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    });

    let mut rows = column![header.boxed()].spacing(5).width(Length::Fill);
    for entry in &group.entries {
        rows = rows.push(build_entry_row(entry, ui_font_size, p));
    }

    container(rows)
        .width(Length::Fill)
        .padding(8)
        .style(move |_theme| container::Style {
            background: Some(p.bg_card.into()),
            border: Border {
                color: p.border_color,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        })
        .boxed()
}

fn build_multi_column_grid<'a, M: 'a>(
    groups: &[KeybindCheatSheetGroup],
    num_cols: usize,
    ui_font_size: u16,
    p: AppPalette,
) -> Element<'a, M> {
    let cols = scry_runtime::balance_keybind_groups_into_columns(groups, num_cols);
    let mut grid_row = row![].spacing(10).width(Length::Fill);
    for col_groups in cols {
        let mut col = column![].spacing(10).width(Length::FillPortion(1));
        for g in col_groups {
            col = col.push(build_group_card(g, ui_font_size, p));
        }
        grid_row = grid_row.push(col);
    }
    grid_row.boxed()
}

/// Renders the centered `KeybindCheatSheet` modal overlay over a full-window dimmed backdrop.
pub fn view_keybind_help<'a>(
    window_id: impl Into<Option<iced::window::Id>>,
    state: &'a KeybindCheatSheetState,
    palette: AppPalette,
) -> Element<'a, KeybindCheatSheetAction> {
    view_keybind_help_scaled(
        window_id,
        state,
        scry_core::DEFAULT_UI_FONT_SIZE_PT,
        palette,
    )
}

/// Renders the centered `KeybindCheatSheet` modal overlay scaled to `ui_font_size`.
pub fn view_keybind_help_scaled<'a>(
    window_id: impl Into<Option<iced::window::Id>>,
    state: &'a KeybindCheatSheetState,
    ui_font_size: u16,
    palette: AppPalette,
) -> Element<'a, KeybindCheatSheetAction> {
    let p = palette;
    let title_pt = crate::toolbar::scaled_toolbar_pt(16.0, ui_font_size);
    let body_pt = crate::toolbar::scaled_toolbar_pt(13.0, ui_font_size);
    let btn_pt = crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size);
    let small_pt = crate::toolbar::scaled_toolbar_pt(11.0, ui_font_size);

    let context_label = match (&state.active_plugin_label, state.show_all_plugins) {
        (_, true) => "Scope: All Plugins".to_string(),
        (Some(lbl), false) => format!("Scope: Shell + Stream + {lbl}"),
        (None, false) => "Scope: Shell + Stream".to_string(),
    };

    let scope_btn = button(
        text(if state.show_all_plugins {
            "All Plugins"
        } else {
            "Current Context"
        })
        .size(btn_pt)
        .wrapping(Wrapping::None)
        .align_x(iced::alignment::Horizontal::Center)
        .width(Length::Fill),
    )
    .width(Length::Fixed(crate::toolbar::scaled_toolbar_width(
        112.0,
        ui_font_size,
    )))
    .padding([4, 10])
    .style(move |_theme, status| toolbar_toggle_button_style(&p, state.show_all_plugins, status))
    .on_press(KeybindCheatSheetAction::ToggleShowAll);

    let export_btn = button(text("Export PNG").size(btn_pt).wrapping(Wrapping::None))
        .padding([4, 10])
        .style(move |_theme, status| toolbar_button_style(&p, status))
        .on_press(KeybindCheatSheetAction::RequestExportPng);

    let settings_btn = button(text("Edit in Settings").size(btn_pt).wrapping(Wrapping::None))
        .padding([4, 10])
        .style(move |_theme, status| toolbar_button_style(&p, status))
        .on_press(KeybindCheatSheetAction::OpenKeybindSettings);

    let close_btn = crate::icons::toolbar_icon_button(
        scry_core::IconId::Xmark,
        small_pt,
        &p,
        None,
        "Close",
        KeybindCheatSheetAction::Close,
    );

    let header_bar = row![
        column![
            text("Keyboard Shortcuts")
                .size(title_pt)
                .wrapping(Wrapping::None)
                .color(p.text_primary),
            text(context_label)
                .size(small_pt)
                .wrapping(Wrapping::None)
                .color(p.text_secondary),
        ]
        .spacing(2)
        .width(Length::Fill),
        scope_btn,
        export_btn,
        settings_btn,
        close_btn,
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let input = text_input(
        "Filter shortcuts by action, category, or key...",
        &state.query,
    )
    .id(keybind_help_input_id(window_id))
    .size(body_pt)
    .on_input(KeybindCheatSheetAction::SetQuery)
    .padding([8, 10])
    .width(Length::Fill)
    .style(move |_theme, status| text_input_style(&p, status));

    let count_badge = text(format!("{} / {}", state.matched_count, state.total_count))
        .size(small_pt)
        .wrapping(Wrapping::None)
        .color(p.text_secondary);

    let search_row = row![input, count_badge]
        .spacing(10)
        .align_y(Alignment::Center)
        .width(Length::Fill);

    let mut content_col = column![header_bar.boxed(), search_row.boxed()]
        .spacing(10)
        .width(Length::Fill)
        .height(Length::Shrink);

    if let Some(status) = &state.export_status {
        let (msg, col) = match status {
            Ok(ok_msg) => (ok_msg.as_str(), p.accent_green),
            Err(err_msg) => (err_msg.as_str(), p.danger),
        };
        content_col = content_col.push(
            text(msg.to_string())
                .size(small_pt)
                .wrapping(Wrapping::WordOrGlyph)
                .color(col)
                .boxed(),
        );
    }

    let body: Element<'a, KeybindCheatSheetAction> = if state.groups.is_empty() {
        container(
            text("No matching keybindings.")
                .size(body_pt)
                .color(p.text_secondary),
        )
        .width(Length::Fill)
        .padding([24, 12])
        .center_x(Length::Fill)
        .boxed()
    } else {
        scrollable(build_multi_column_grid(&state.groups, 2, ui_font_size, p))
            .direction(crate::scroll_ops::slim_vertical_scrollbar())
            .width(Length::Fill)
            .height(Length::Fill)
            .boxed()
    };

    content_col = content_col.push(body);

    let modal_card = container(content_col.height(Length::Fill))
        .width(Length::Fill.max(MODAL_MAX_WIDTH))
        .height(Length::Fill)
        .padding(14)
        .style(move |_theme| container::Style {
            background: Some(p.bg_surface.into()),
            border: Border {
                color: p.accent,
                width: 1.5,
                radius: 10.0.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.45),
                offset: Vector::new(0.0, 10.0),
                blur_radius: 28.0,
            },
            ..Default::default()
        });

    let backdrop = mouse_area(
        container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_theme| container::Style {
                background: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.58).into()),
                ..Default::default()
            }),
    )
    .on_press(KeybindCheatSheetAction::Close)
    .boxed();

    let centered_modal = container(opaque(capture_focused_keyboard(modal_card.boxed())))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Top)
        .padding(Padding {
            top: 24.0,
            right: 20.0,
            bottom: 24.0,
            left: 20.0,
        })
        .boxed();

    Stack::with_children(vec![backdrop, centered_modal])
        .width(Length::Fill)
        .height(Length::Fill)
        .boxed()
}

/// Renders a chrome-free, multi-column `KeybindCheatSheet` poster offscreen via `vello-cpu`.
pub fn render_keybind_cheat_sheet_png(
    title: &str,
    subtitle: &str,
    groups: &[KeybindCheatSheetGroup],
    width: f32,
    palette: AppPalette,
) -> Result<RenderedScreenshot, String> {
    let clamped_w = width.clamp(640.0, 3200.0);
    let num_cols = if clamped_w >= 1320.0 {
        3
    } else if clamped_w >= 860.0 {
        2
    } else {
        1
    };
    let p = palette;
    let header = column![
        text(title.to_string())
            .size(20)
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_primary),
        text(subtitle.to_string())
            .size(12)
            .wrapping(Wrapping::WordOrGlyph)
            .color(p.text_secondary),
    ]
    .spacing(3)
    .width(Length::Fill);

    let grid: Element<'_, ()> =
        build_multi_column_grid(groups, num_cols, scry_core::DEFAULT_UI_FONT_SIZE_PT, p);
    let root: Element<'_, ()> = container(
        column![header.boxed(), grid]
            .spacing(14)
            .padding(18)
            .width(Length::Fixed(clamped_w)),
    )
    .width(Length::Fixed(clamped_w))
    .style(move |_theme| container::Style {
        background: Some(p.bg_base.into()),
        ..Default::default()
    })
    .boxed();

    render_element_to_rendered_screenshot(root, clamped_w, false, &p)
}
