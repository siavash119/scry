use iced::widget::{button, container, row, text, text_input, Id, Space};
use iced::{Alignment, Element, Length};

use crate::iced_ui::theme::{
    BG_INPUT, BG_SURFACE, BORDER_COLOR, MATCH_HIGHLIGHT, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

pub const BOTTOM_SEARCH_INPUT_ID: &str = "bottom_search_input";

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
    ) -> Element<'a, SearchBarMessage> {
        let icon = text("🔍").size(14).color(TEXT_MUTED);

        let input = text_input("Find in page (regex supported)...", query)
            .id(Id::new(BOTTOM_SEARCH_INPUT_ID))
            .on_input(SearchBarMessage::QueryChanged)
            .on_submit(SearchBarMessage::Submit)
            .padding([4, 8])
            .width(Length::Fixed(280.0));

        let indicator_str = if query.trim().is_empty() {
            String::new()
        } else if match_count == 0 {
            "No matches".to_string()
        } else if let Some(idx) = current_match_idx {
            format!("{}/{}", idx + 1, match_count)
        } else {
            format!("0/{}", match_count)
        };

        let indicator = text(indicator_str).size(12).color(if match_count == 0 && !query.trim().is_empty() {
            crate::iced_ui::theme::DANGER
        } else {
            TEXT_SECONDARY
        });

        let prev_btn = button(text("▲").size(11))
            .on_press(SearchBarMessage::Prev)
            .padding([3, 8])
            .style(|_theme, _status| iced::widget::button::Style {
                background: Some(BG_INPUT.into()),
                border: iced::Border {
                    color: BORDER_COLOR,
                    width: 1.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            });

        let next_btn = button(text("▼").size(11))
            .on_press(SearchBarMessage::Next)
            .padding([3, 8])
            .style(|_theme, _status| iced::widget::button::Style {
                background: Some(BG_INPUT.into()),
                border: iced::Border {
                    color: BORDER_COLOR,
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
            iced::Color::BLACK
        } else {
            TEXT_PRIMARY
        }))
        .on_press(SearchBarMessage::ToggleHighlight)
        .padding([3, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(if highlight_enabled {
                MATCH_HIGHLIGHT.into()
            } else {
                BG_INPUT.into()
            }),
            border: iced::Border {
                color: if highlight_enabled {
                    MATCH_HIGHLIGHT
                } else {
                    BORDER_COLOR
                },
                width: 1.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        });

        let close_btn = button(text("✕").size(12).color(TEXT_MUTED))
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
            .style(|_theme| iced::widget::container::Style {
                background: Some(BG_SURFACE.into()),
                border: iced::Border {
                    color: BORDER_COLOR,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            })
            .into()
    }
}
