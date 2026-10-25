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
        let back_btn = button(text("◀").shaping(text::Shaping::Advanced)).on_press(Message::NavigateBack);
        let forward_btn = button(text("▶").shaping(text::Shaping::Advanced)).on_press(Message::NavigateForward);
        let refresh_btn = button(text("⟳").shaping(text::Shaping::Advanced)).on_press(Message::RefreshCurrentTab);

        let nav_controls = row![back_btn, forward_btn, refresh_btn].spacing(4);

        let content = row![
            nav_controls,
            text("rschan").size(16),
        ]
        .spacing(12)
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
