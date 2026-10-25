use iced::widget::{button, column, container, row, scrollable, text, text_input, Space};
use iced::{Alignment, Element, Length};
use crate::iced_ui::theme::{
    ACCENT, ACCENT_GREEN, BG_BASE, BG_CARD, BG_INPUT, BG_SURFACE, BORDER_COLOR, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};
use crate::model::api::post::Post;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedPostItem {
    pub post: Post,
    pub board_code: String,
    pub thread_no: u64,
}

#[derive(Debug, Clone)]
pub enum ContainerMessage {
    FilterChanged(String),
    Refresh,
    ExpandImage(u64),
}

pub struct ContainerMergedView;

impl ContainerMergedView {
    pub fn view<'a>(
        container_title: &'a str,
        child_thread_count: usize,
        merged_posts: &'a [MergedPostItem],
        search_filter: &'a str,
        is_refreshing: bool,
    ) -> Element<'a, ContainerMessage> {
        let title_text = text(format!("Container: {}", container_title))
            .size(18)
            .color(TEXT_PRIMARY);

        let threads_badge = container(
            text(format!("{} threads", child_thread_count))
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
        });

        let posts_badge = container(
            text(format!("{} merged posts", merged_posts.len()))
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
        });

        let refresh_btn = button(text(if is_refreshing { "🔄 Refreshing..." } else { "🔄 Refresh" }))
            .on_press(ContainerMessage::Refresh);

        let search_input = text_input("Search merged posts...", search_filter)
            .on_input(ContainerMessage::FilterChanged)
            .padding(6)
            .width(Length::Fixed(240.0));

        let toolbar = row![
            title_text,
            threads_badge,
            posts_badge,
            Space::new().width(Length::Fill),
            search_input,
            refresh_btn,
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .padding(12);

        let toolbar_container = container(toolbar)
            .width(Length::Fill)
            .style(|_theme| iced::widget::container::Style {
                background: Some(BG_SURFACE.into()),
                border: iced::Border {
                    color: BORDER_COLOR,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            });

        let mut post_list = column![].spacing(12).padding(12);

        if merged_posts.is_empty() {
            post_list = post_list.push(
                container(
                    text(if child_thread_count == 0 {
                        "No child threads inside this container. Add threads to view merged posts!"
                    } else {
                        "Loading merged child thread posts..."
                    })
                    .size(14)
                    .color(TEXT_MUTED),
                )
                .padding(24)
                .center_x(Length::Fill),
            );
        } else {
            let q = search_filter.trim().to_lowercase();
            for item in merged_posts {
                let p = &item.post;
                let sub = p.clean_sub().unwrap_or_default();
                let com = p.clean_com().unwrap_or_default();
                let name = p.clean_name();

                if !q.is_empty()
                    && !sub.to_lowercase().contains(&q)
                    && !com.to_lowercase().contains(&q)
                    && !name.to_lowercase().contains(&q)
                    && !p.no.to_string().contains(&q)
                {
                    continue;
                }

                let source_badge = text(format!("/{}/#{}", item.board_code, item.thread_no))
                    .size(12)
                    .color(ACCENT);

                let post_no_badge = text(format!("#{}", p.no))
                    .size(13)
                    .color(TEXT_PRIMARY);

                let header_row = row![
                    source_badge,
                    post_no_badge,
                    text(name).size(13).color(TEXT_SECONDARY),
                    if let Some(now) = &p.now {
                        text(now).size(12).color(TEXT_MUTED)
                    } else {
                        text("").size(12)
                    },
                ]
                .spacing(8)
                .align_y(Alignment::Center);

                let mut card_content = column![header_row].spacing(8);

                if !sub.is_empty() {
                    card_content = card_content.push(
                        text(sub)
                            .size(15)
                            .color(TEXT_PRIMARY),
                    );
                }

                if let Some(com_text) = &p.com {
                    let clean = crate::model::api::clean_html_comment(com_text);
                    let mut com_column = column![].spacing(2);

                    for line in clean.lines() {
                        let trimmed = line.trim();
                        if trimmed.starts_with('>') && !trimmed.starts_with(">>") {
                            com_column = com_column.push(
                                text(line.to_string())
                                    .size(13)
                                    .color(ACCENT_GREEN),
                            );
                        } else if trimmed.starts_with(">>") {
                            com_column = com_column.push(
                                text(line.to_string())
                                    .size(13)
                                    .color(ACCENT),
                            );
                        } else {
                            com_column = com_column.push(
                                text(line.to_string())
                                    .size(13)
                                    .color(TEXT_PRIMARY),
                            );
                        }
                    }

                    card_content = card_content.push(com_column);
                }

                let card = container(card_content)
                    .padding(12)
                    .width(Length::Fill)
                    .style(|_theme| iced::widget::container::Style {
                        background: Some(BG_CARD.into()),
                        border: iced::Border {
                            color: BORDER_COLOR,
                            width: 1.0,
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    });

                post_list = post_list.push(card);
            }
        }

        let main_layout = column![
            toolbar_container,
            scrollable(post_list).height(Length::Fill),
        ]
        .width(Length::Fill)
        .height(Length::Fill);

        container(main_layout)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_theme| iced::widget::container::Style {
                background: Some(BG_BASE.into()),
                ..Default::default()
            })
            .into()
    }
}
