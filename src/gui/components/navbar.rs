use iced::Widget;
use iced::widget::{button, row, text, Container};
use iced::{Element, Length};
use crate::gui::app::Message;
use crate::gui::components::settings_modal::SettingsMessage;
use crate::gui::components::toolbar::{toolbar_button, toolbar_button_style};
use crate::gui::theme::AppPalette;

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
        let back_btn = toolbar_button("◀", palette, Message::NavigateBack);
        let forward_btn = toolbar_button("▶", palette, Message::NavigateForward);
        let refresh_btn = toolbar_button("⟳", palette, Message::RefreshCurrentTab);

        let nav_controls = row![back_btn, forward_btn, refresh_btn].spacing(4);

        let archive_btn = button(
            row![text("💾").size(13), text("Archive").size(12)]
                .spacing(4)
                .align_y(iced::Alignment::Center),
        )
        .padding([4, 8])
        .style(move |_theme, status| toolbar_button_style(&p, status))
        .on_press(Message::OpenArchive { board_code: None });

        let settings_btn = button(
            row![text("⚙").size(13), text("Settings").size(12)]
                .spacing(4)
                .align_y(iced::Alignment::Center),
        )
        .padding([4, 8])
        .style(move |_theme, status| toolbar_button_style(&p, status))
        .on_press(Message::Settings(SettingsMessage::Open));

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
