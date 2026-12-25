//! `scry-iced` visual widgets for **`HintMode`** — floating bottom status pill and high-contrast
//! corner `HintLabel` badge pills for catalog tiles and action chips.

use iced::widget::{container, row, text};
use iced::{Alignment, Element, Length, Widget as _};
use scry_core::{HintBadgeView, HintModeState};

use crate::theme::{AppPalette, contrast_text_on_color};

/// Renders a crisp inline or corner `HintLabel` badge pill (`[sa]`) for `scry-iced`.
pub fn view_hint_badge<'a, Message: 'a>(
    badge: HintBadgeView<'_>,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let p = *palette;
    let bg = if badge.is_dimmed {
        p.bg_surface
    } else {
        p.accent_orange
    };
    let fg = if badge.is_dimmed {
        p.text_muted
    } else {
        contrast_text_on_color(&p, bg)
    };
    let border_col = if badge.is_dimmed {
        p.border_subtle
    } else {
        p.accent_orange
    };
    container(
        text(badge.label.to_string())
            .size(10.5)
            .font(iced::Font {
                weight: if badge.is_dimmed {
                    iced::font::Weight::Normal
                } else {
                    iced::font::Weight::Bold
                },
                ..iced::Font::DEFAULT
            })
            .color(fg)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding([1, 5])
    .style(move |_| container::Style {
        background: Some(bg.into()),
        border: iced::Border {
            radius: 3.0.into(),
            width: 1.0,
            color: border_col,
        },
        ..Default::default()
    })
    .boxed()
}

/// Renders the floating bottom-left `HintMode` status pill overlay for `scry-iced`.
pub fn view_hint_mode_status_pill<'a, Message: 'a>(
    hint_mode: &HintModeState,
    palette: &AppPalette,
) -> Element<'a, Message> {
    view_hint_mode_status_pill_scaled(hint_mode, scry_core::DEFAULT_UI_FONT_SIZE_PT, palette)
}

/// Renders the floating bottom-left `HintMode` status pill overlay scaled to `ui_font_size`.
pub fn view_hint_mode_status_pill_scaled<'a, Message: 'a>(
    hint_mode: &HintModeState,
    ui_font_size: u16,
    palette: &AppPalette,
) -> Element<'a, Message> {
    let p = *palette;
    let remaining = hint_mode.remaining_count();
    let prefix_label = if hint_mode.typed.is_empty() {
        "HINT".to_string()
    } else {
        format!("HINT: {}", hint_mode.typed)
    };
    let count_label = if remaining == 1 {
        "1 target".to_string()
    } else {
        format!("{remaining} targets")
    };
    let pill = container(
        row![
            text(prefix_label)
                .size(crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size))
                .font(iced::Font {
                    weight: iced::font::Weight::Bold,
                    ..iced::Font::DEFAULT
                })
                .color(p.accent_orange),
            text(format!("· {count_label}"))
                .size(crate::toolbar::scaled_toolbar_pt(11.0, ui_font_size))
                .color(p.text_secondary),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([6, 12])
    .style(move |_| container::Style {
        background: Some(p.bg_surface.into()),
        border: iced::Border {
            radius: 6.0.into(),
            width: 1.5,
            color: p.accent_orange,
        },
        shadow: iced::Shadow {
            color: iced::Color::from_rgba(0.0, 0.0, 0.0, 0.45),
            offset: iced::Vector::new(0.0, 2.0),
            blur_radius: 8.0,
        },
        ..Default::default()
    });

    container(pill)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Left)
        .align_y(iced::alignment::Vertical::Bottom)
        .padding(14)
        .boxed()
}
