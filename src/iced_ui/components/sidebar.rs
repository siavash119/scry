use iced::widget::{button, column, container, row, scrollable, text, text_input, Container, Space};
use iced::{Alignment, Element, Length};
use crate::iced_ui::theme::{
    ACCENT, BG_CARD, BG_SURFACE, BORDER_COLOR, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::model::tab::{TabId, TabTree};

#[derive(Debug, Clone)]
pub enum SidebarMessage {
    TabSelected(TabId),
    UrlInputChanged(String),
    UrlSubmitted,
    OpenArchives,
}

pub struct Sidebar;

impl Sidebar {
    pub fn view<'a>(
        tab_tree: &'a TabTree,
        url_input: &'a str,
    ) -> Element<'a, SidebarMessage> {
        let input_widget = text_input("Open /board/ or URL...", url_input)
            .on_input(SidebarMessage::UrlInputChanged)
            .on_submit(SidebarMessage::UrlSubmitted)
            .padding([5, 8])
            .size(12)
            .width(Length::Fill);

        let go_btn = button(text("→").size(12))
            .on_press(SidebarMessage::UrlSubmitted)
            .padding([4, 8])
            .style(|_theme, _status| iced::widget::button::Style {
                background: Some(ACCENT.into()),
                text_color: TEXT_PRIMARY,
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });

        let nav_box = row![input_widget, go_btn]
            .spacing(4)
            .align_y(Alignment::Center);

        let archives_btn = button(text("📁 Local Archives").size(11))
            .on_press(SidebarMessage::OpenArchives)
            .width(Length::Fill)
            .padding([4, 6])
            .style(|_theme, _status| iced::widget::button::Style {
                background: Some(BG_CARD.into()),
                text_color: TEXT_SECONDARY,
                border: iced::Border {
                    color: BORDER_COLOR,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            });

        let mut tab_list = column![].spacing(3);

        for tab in tab_tree.flatten_visible() {
            let is_active = tab.is_active;
            let id = tab.id;

            let prefix = if tab.is_container {
                if tab.is_collapsed { "📁 ▶ " } else { "📁 ▼ " }
            } else if tab.has_children {
                if tab.is_collapsed { "▶ " } else { "▼ " }
            } else if tab.depth > 0 {
                "↳ "
            } else {
                ""
            };

            let label = format!("{}{}", prefix, tab.title);

            let tab_btn = button(
                text(label)
                    .size(13)
                    .color(if is_active { TEXT_PRIMARY } else { TEXT_SECONDARY }),
            )
            .on_press(SidebarMessage::TabSelected(id))
            .width(Length::Fill)
            .padding([6, 8])
            .style(move |_theme, status| {
                let bg = if is_active {
                    Some(ACCENT.into())
                } else if matches!(status, iced::widget::button::Status::Hovered) {
                    Some(BG_CARD.into())
                } else {
                    None
                };

                iced::widget::button::Style {
                    background: bg,
                    border: iced::Border {
                        radius: 4.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            });

            let mut tab_entry = row![].align_y(Alignment::Center);
            if tab.depth > 0 {
                tab_entry = tab_entry.push(Space::new().width(Length::Fixed((tab.depth as f32) * 16.0)));
            }
            tab_entry = tab_entry.push(tab_btn);

            if tab.total_unread_count > 0 {
                let badge = container(
                    text(format!("+{}", tab.total_unread_count))
                        .size(10)
                        .color(TEXT_PRIMARY),
                )
                .padding([2, 5])
                .style(|_theme| iced::widget::container::Style {
                    background: Some(ACCENT.into()),
                    border: iced::Border {
                        radius: 10.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
                tab_entry = tab_entry.push(badge);
            }

            tab_list = tab_list.push(tab_entry);
        }

        let content = column![
            text("OPEN URL OR BOARD").size(10).color(TEXT_MUTED),
            nav_box,
            archives_btn,
            Space::new().height(Length::Fixed(6.0)),
            text("TABS").size(10).color(TEXT_MUTED),
            scrollable(tab_list),
        ]
        .spacing(6)
        .padding(8);

        Container::new(content)
            .width(Length::Fixed(250.0))
            .height(Length::Fill)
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
