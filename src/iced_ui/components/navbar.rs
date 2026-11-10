use iced::Widget;
use iced::widget::{button, row, text, Container};
use iced::{Element, Length};
use crate::iced_ui::app::Message;
use crate::iced_ui::theme::AppPalette;

pub struct Navbar {
    pub url_input: String,
}

impl Navbar {
    pub fn new() -> Self {
        Self {
            url_input: String::new(),
        }
    }

    pub fn view(&self, palette: &AppPalette) -> Element<'_, Message> {
        let p = *palette;
        let back_btn = button(text("◀")).on_press(Message::NavigateBack);
        let forward_btn = button(text("▶")).on_press(Message::NavigateForward);
        let refresh_btn = button(text("⟳")).on_press(Message::RefreshCurrentTab);

        let nav_controls = row![back_btn, forward_btn, refresh_btn].spacing(4);

        let archive_btn = button(
            row![text("💾").size(13), text("Archive").size(12)]
                .spacing(4)
                .align_y(iced::Alignment::Center),
        )
        .padding([4, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            text_color: p.text_primary,
            ..Default::default()
        })
        .on_press(Message::OpenArchive { board_code: None });

        let settings_btn = button(
            row![text("⚙").size(13), text("Settings").size(12)]
                .spacing(4)
                .align_y(iced::Alignment::Center),
        )
        .padding([4, 8])
        .style(move |_theme, _status| iced::widget::button::Style {
            background: Some(p.bg_card.into()),
            border: iced::Border {
                color: p.border_color,
                width: 1.0,
                radius: 4.0.into(),
            },
            text_color: p.text_primary,
            ..Default::default()
        })
        .on_press(Message::OpenSettings);

        let content = row![
            nav_controls,
            text("rschan").size(16).color(p.text_primary),
            iced::widget::Space::new().width(Length::Fill),
            archive_btn,
            settings_btn,
        ]
        .spacing(12)
        .align_y(iced::Alignment::Center)
        .padding(8);

        Container::new(content)
            .width(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_surface.into()),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                text_color: Some(p.text_primary),
                ..Default::default()
            })
            .boxed()
    }
}

impl Default for Navbar {
    fn default() -> Self {
        Self::new()
    }
}
