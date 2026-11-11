use iced::Widget;
use iced::widget::{button, container, row, text, text_input, Space};
use iced::{Alignment, Element, Length};
use crate::gui::theme::AppPalette;

/// Standard pill badge used in toolbars (e.g. "Page 1", "50 posts", "12 images").
pub fn toolbar_pill<'a, Message: 'a>(label: impl Into<String>, palette: &AppPalette) -> Element<'a, Message> {
    let p = *palette;
    container(
        text(label.into())
            .size(12)
            .color(p.text_secondary),
    )
    .padding([4, 8])
    .style(move |_theme| iced::widget::container::Style {
        background: Some(p.bg_input.into()),
        border: iced::Border {
            color: p.border_color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    })
    .boxed()
}

pub const FILTER_POSTS_INPUT_ID: &str = "filter_posts_input";

/// Standard toolbar search text input.
pub fn toolbar_search_input<'a, Message: 'a + Clone>(
    placeholder: &'a str,
    value: &'a str,
    palette: &AppPalette,
    on_change: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let p = *palette;
    text_input(placeholder, value)
        .id(iced::widget::Id::new(FILTER_POSTS_INPUT_ID))
        .on_input(on_change)
        .padding(6)
        .width(Length::Fixed(240.0))
        .style(move |_theme, status| crate::gui::theme::text_input_style(&p, status))
        .boxed()
}

/// Standard toolbar refresh button.
pub fn toolbar_refresh_button<'a, Message: 'a + Clone>(
    is_refreshing: bool,
    on_press: Message,
) -> Element<'a, Message> {
    button(text(if is_refreshing {
        "🔄 Refreshing..."
    } else {
        "🔄 Refresh"
    }))
    .on_press(on_press)
    .boxed()
}

/// Standard full-width toolbar container wrapping the toolbar row.
pub fn toolbar_container<'a, Message: 'a>(content: Element<'a, Message>, palette: &AppPalette) -> Element<'a, Message> {
    let p = *palette;
    container(content)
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

/// Builder for constructing uniform view toolbars across BoardView, ContainerView, and ThreadView.
pub struct Toolbar<'a, Message> {
    palette: &'a AppPalette,
    left_items: Vec<Element<'a, Message>>,
    right_items: Vec<Element<'a, Message>>,
}

impl<'a, Message: 'a + Clone> Toolbar<'a, Message> {
    pub fn new(palette: &'a AppPalette) -> Self {
        Self {
            palette,
            left_items: Vec::new(),
            right_items: Vec::new(),
        }
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        let t = text(title.into())
            .size(18)
            .color(self.palette.text_primary);
        self.left_items.push(t.boxed());
        self
    }

    pub fn push_left(mut self, element: impl Widget<Message> + 'a) -> Self {
        self.left_items.push(element.boxed());
        self
    }

    pub fn push_pill(mut self, label: impl Into<String>) -> Self {
        self.left_items.push(toolbar_pill(label, self.palette));
        self
    }

    pub fn push_right(mut self, element: impl Widget<Message> + 'a) -> Self {
        self.right_items.push(element.boxed());
        self
    }

    pub fn search(
        mut self,
        placeholder: &'a str,
        value: &'a str,
        on_change: impl Fn(String) -> Message + 'a,
    ) -> Self {
        self.right_items.push(toolbar_search_input(placeholder, value, self.palette, on_change));
        self
    }

    pub fn refresh(mut self, is_refreshing: bool, on_press: Message) -> Self {
        self.right_items.push(toolbar_refresh_button(is_refreshing, on_press));
        self
    }

    pub fn view(self) -> Element<'a, Message> {
        let mut row = row![].spacing(8).align_y(Alignment::Center).padding(12);

        for item in self.left_items {
            row = row.push(item);
        }

        row = row.push(Space::new().width(Length::Fill).boxed());

        for item in self.right_items {
            row = row.push(item);
        }

        toolbar_container(row.boxed(), self.palette)
    }
}
