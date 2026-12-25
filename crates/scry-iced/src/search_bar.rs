use iced::widget::{button, container, row, text, text_input, Id, Space};
use iced::{Alignment, Element, Length, Widget};

use crate::theme::{text_input_style, AppPalette};

pub const BOTTOM_SEARCH_INPUT_ID: &str = "bottom_search_input";

pub fn bottom_search_input_id(window_id: Option<iced::window::Id>) -> Id {
    match window_id {
        Some(wid) => Id::from(format!("{BOTTOM_SEARCH_INPUT_ID}_{wid}")),
        None => Id::new(BOTTOM_SEARCH_INPUT_ID),
    }
}

pub use scry_runtime::{SearchStatus, TabSearchState};

#[derive(Debug, Clone)]
pub enum SearchBarMessage {
    QueryChanged(String),
    Next,
    Prev,
    ToggleHighlight,
    Close,
    Submit,
}

pub struct SearchBar;

impl SearchBar {
    pub fn view<'a>(
        query: &'a str,
        match_count: usize,
        current_match_idx: Option<usize>,
        highlight_enabled: bool,
        palette: &AppPalette,
    ) -> Element<'a, SearchBarMessage> {
        Self::view_for_window(
            None,
            query,
            match_count,
            current_match_idx,
            highlight_enabled,
            palette,
        )
    }

    pub fn view_for_window<'a>(
        window_id: Option<iced::window::Id>,
        query: &'a str,
        match_count: usize,
        current_match_idx: Option<usize>,
        highlight_enabled: bool,
        palette: &AppPalette,
    ) -> Element<'a, SearchBarMessage> {
        Self::view_for_window_scaled(
            window_id,
            query,
            match_count,
            current_match_idx,
            highlight_enabled,
            scry_core::DEFAULT_UI_FONT_SIZE_PT,
            palette,
        )
    }

    pub fn view_for_window_scaled<'a>(
        window_id: Option<iced::window::Id>,
        query: &'a str,
        match_count: usize,
        current_match_idx: Option<usize>,
        highlight_enabled: bool,
        ui_font_size: u16,
        palette: &AppPalette,
    ) -> Element<'a, SearchBarMessage> {
        let p = *palette;
        let icon_pt = crate::toolbar::scaled_toolbar_pt(13.0, ui_font_size);
        let input_pt = crate::toolbar::scaled_toolbar_pt(13.0, ui_font_size);
        let ctrl_pt = crate::toolbar::scaled_toolbar_pt(12.0, ui_font_size);
        let small_pt = crate::toolbar::scaled_toolbar_pt(11.0, ui_font_size);
        let icon = crate::icons::icon(scry_core::IconId::MagnifyingGlass, icon_pt, p.text_muted);

        let input = text_input("Search", query)
            .id(bottom_search_input_id(window_id))
            .size(input_pt)
            .on_input(SearchBarMessage::QueryChanged)
            .on_submit(SearchBarMessage::Submit)
            .padding([4, 8])
            .width(Length::Fixed(crate::toolbar::scaled_toolbar_width(
                280.0,
                ui_font_size,
            )))
            .style(move |_theme, status| text_input_style(&p, status));

        let indicator_str = if query.trim().is_empty() {
            String::new()
        } else if match_count == 0 {
            "No matches".to_string()
        } else if let Some(idx) = current_match_idx {
            format!("{}/{}", idx + 1, match_count)
        } else {
            format!("0/{}", match_count)
        };

        let indicator = container(
            text(indicator_str).size(ctrl_pt).color(
                if match_count == 0 && !query.trim().is_empty() {
                    p.danger
                } else {
                    p.text_secondary
                },
            ),
        )
        .width(Length::Fixed(crate::toolbar::scaled_toolbar_width(
            82.0,
            ui_font_size,
        )))
        .align_x(iced::alignment::Horizontal::Center);

        let prev_btn = crate::icons::toolbar_icon_button(
            scry_core::IconId::ChevronUp,
            small_pt,
            &p,
            None,
            "Previous match",
            SearchBarMessage::Prev,
        );

        let next_btn = crate::icons::toolbar_icon_button(
            scry_core::IconId::ChevronDown,
            small_pt,
            &p,
            None,
            "Next match",
            SearchBarMessage::Next,
        );

        let highlight_label = if highlight_enabled {
            "Highlight [ON]"
        } else {
            "Highlight [OFF]"
        };

        let highlight_btn = button(
            text(highlight_label)
                .size(small_pt)
                .width(Length::Fill)
                .align_x(iced::alignment::Horizontal::Center),
        )
        .width(Length::Fixed(crate::toolbar::scaled_toolbar_width(
            98.0,
            ui_font_size,
        )))
        .on_press(SearchBarMessage::ToggleHighlight)
        .padding([3, 8])
        .style(move |_theme, status| {
            if highlight_enabled {
                iced::widget::button::Style {
                    background: Some(p.match_highlight.into()),
                    text_color: crate::theme::contrast_text_on_highlight(&p),
                    border: iced::Border {
                        color: p.match_highlight,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            } else {
                crate::toolbar::toolbar_toggle_button_style(&p, false, status)
            }
        });

        let close_btn = crate::icons::ghost_icon_button(
            scry_core::IconId::Xmark,
            ctrl_pt,
            &p,
            None,
            "Close search bar",
            SearchBarMessage::Close,
        );

        let bar = row![
            icon,
            input,
            indicator,
            prev_btn,
            next_btn,
            highlight_btn,
            Space::new().width(Length::Fill),
            close_btn,
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .padding([6, 12]);

        container(bar)
            .width(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_surface.into()),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            })
            .boxed()
    }
}
