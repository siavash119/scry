use iced::widget::{column, container};
use iced::{Element, Length, Widget};
use crate::iced_ui::theme::AppPalette;

pub struct PageLayout;

impl PageLayout {
    pub fn view<'a, Message: 'a>(
        toolbar: Element<'a, Message>,
        body: Element<'a, Message>,
        palette: &AppPalette,
    ) -> Element<'a, Message> {
        let p = *palette;
        let main_layout = column![
            toolbar,
            body,
        ]
        .width(Length::Fill)
        .height(Length::Fill);

        container(main_layout)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_base.into()),
                ..Default::default()
            })
            .boxed()
    }
}
