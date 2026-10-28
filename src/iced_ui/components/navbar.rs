use iced::widget::{button, row, text, Container};
use iced::{Element, Length};
use crate::iced_ui::app::Message;
use crate::iced_ui::theme::{BG_SURFACE, BORDER_COLOR, TEXT_PRIMARY};

pub struct Navbar {
    pub url_input: String,
}

impl Navbar {
    pub fn new() -> Self {
        Self {
            url_input: String::new(),
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let back_btn = button(text("◀")).on_press(Message::NavigateBack);
        let forward_btn = button(text("▶")).on_press(Message::NavigateForward);
        let refresh_btn = button(text("⟳")).on_press(Message::RefreshCurrentTab);

        let nav_controls = row![back_btn, forward_btn, refresh_btn].spacing(4);

        let settings_btn = button(
            row![text("⚙").size(13), text("Settings").size(12)]
                .spacing(4)
                .align_y(iced::Alignment::Center),
        )
        .padding([4, 8])
        .style(|_theme, _status| iced::widget::button::Style {
            background: Some(crate::iced_ui::theme::BG_CARD.into()),
            border: iced::Border {
                color: BORDER_COLOR,
                width: 1.0,
                radius: 4.0.into(),
            },
            text_color: TEXT_PRIMARY,
            ..Default::default()
        })
        .on_press(Message::OpenSettings);

        let content = row![
            nav_controls,
            text("rschan").size(16),
            iced::widget::Space::new().width(Length::Fill),
            settings_btn,
        ]
        .spacing(12)
        .align_y(iced::Alignment::Center)
        .padding(8);

        Container::new(content)
            .width(Length::Fill)
            .style(|_theme| iced::widget::container::Style {
                background: Some(BG_SURFACE.into()),
                border: iced::Border {
                    color: BORDER_COLOR,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                text_color: Some(TEXT_PRIMARY),
                ..Default::default()
            })
            .into()
    }
}

impl Default for Navbar {
    fn default() -> Self {
        Self::new()
    }
}
