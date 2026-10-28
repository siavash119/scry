use iced::widget::{button, container, row, text, text_input, Space};
use iced::{Alignment, Element, Length};
use crate::iced_ui::theme::{BG_INPUT, BG_SURFACE, BORDER_COLOR, TEXT_PRIMARY, TEXT_SECONDARY};

/// Standard pill badge used in toolbars (e.g. "Page 1", "50 posts", "12 images").
pub fn toolbar_pill<'a, Message: 'a>(label: impl Into<String>) -> Element<'a, Message> {
    container(
        text(label.into())
            .size(12)
            .color(TEXT_SECONDARY),
    )
    .padding([4, 8])
    .style(|_theme| iced::widget::container::Style {
        background: Some(BG_INPUT.into()),
        border: iced::Border {
            color: BORDER_COLOR,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    })
    .into()
}

/// Standard toolbar search text input.
pub fn toolbar_search_input<'a, Message: 'a + Clone>(
    placeholder: &'a str,
    value: &'a str,
    on_change: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    text_input(placeholder, value)
        .on_input(on_change)
        .padding(6)
        .width(Length::Fixed(240.0))
        .into()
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
    .into()
}

/// Standard full-width toolbar container wrapping the toolbar row.
pub fn toolbar_container<'a, Message: 'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    container(content)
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

/// Builder for constructing uniform view toolbars across BoardView, ContainerView, and ThreadView.
pub struct Toolbar<'a, Message> {
    left_items: Vec<Element<'a, Message>>,
    right_items: Vec<Element<'a, Message>>,
}

impl<'a, Message: 'a + Clone> Default for Toolbar<'a, Message> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a, Message: 'a + Clone> Toolbar<'a, Message> {
    pub fn new() -> Self {
        Self {
            left_items: Vec::new(),
            right_items: Vec::new(),
        }
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        let t = text(title.into())
            .size(18)
            .color(TEXT_PRIMARY);
        self.left_items.push(t.into());
        self
    }

    pub fn push_left(mut self, element: impl Into<Element<'a, Message>>) -> Self {
        self.left_items.push(element.into());
        self
    }

    pub fn push_pill(mut self, label: impl Into<String>) -> Self {
        self.left_items.push(toolbar_pill(label));
        self
    }

    pub fn push_right(mut self, element: impl Into<Element<'a, Message>>) -> Self {
        self.right_items.push(element.into());
        self
    }

    pub fn search(
        mut self,
        placeholder: &'a str,
        value: &'a str,
        on_change: impl Fn(String) -> Message + 'a,
    ) -> Self {
        self.right_items.push(toolbar_search_input(placeholder, value, on_change));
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

        row = row.push(Space::new().width(Length::Fill));

        for item in self.right_items {
            row = row.push(item);
        }

        toolbar_container(row.into())
    }
}
