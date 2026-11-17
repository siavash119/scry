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

/// In-page search match counter and active match index reported by a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SearchStatus {
    pub match_count: usize,
    pub current_match_idx: Option<usize>,
}

/// Per-tab in-page search bar query and highlight toggle state owned by the shell.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TabSearchState {
    pub query: String,
    pub highlight_enabled: bool,
}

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
        let p = *palette;
        let icon = text("🔍").size(14).color(p.text_muted);

        let input = text_input("Search", query)
            .id(bottom_search_input_id(window_id))
            .on_input(SearchBarMessage::QueryChanged)
            .on_submit(SearchBarMessage::Submit)
            .padding([4, 8])
            .width(Length::Fixed(280.0))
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

        let indicator = text(indicator_str).size(12).color(
            if match_count == 0 && !query.trim().is_empty() {
                p.danger
            } else {
                p.text_secondary
            },
        );

        let prev_btn = button(text("▲").size(11))
            .on_press(SearchBarMessage::Prev)
            .padding([3, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_input.into()),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            });

        let next_btn = button(text("▼").size(11))
            .on_press(SearchBarMessage::Next)
            .padding([3, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.bg_input.into()),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            });

        let highlight_label = if highlight_enabled {
            "Highlight [ON]"
        } else {
            "Highlight [OFF]"
        };

        let highlight_btn = button(text(highlight_label).size(11).color(if highlight_enabled {
            crate::theme::contrast_text_on_highlight(&p)
        } else {
            p.text_primary
        }))
        .on_press(SearchBarMessage::ToggleHighlight)
        .padding([3, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(if highlight_enabled {
                p.match_highlight.into()
            } else {
                p.bg_input.into()
            }),
            border: iced::Border {
                color: if highlight_enabled {
                    p.match_highlight
                } else {
                    p.border_color
                },
                width: 1.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        });

        let close_btn = button(text("✕").size(12).color(p.text_muted))
            .on_press(SearchBarMessage::Close)
            .padding([2, 6])
            .style(|_theme, _status| iced::widget::button::Style {
                background: None,
                border: iced::Border::default(),
                ..Default::default()
            });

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
