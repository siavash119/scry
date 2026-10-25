use std::path::Path;
use iced::widget::{button, column, container, image, row, scrollable, text, text_input, Space};
use iced::{Alignment, ContentFit, Element, Length};
use crate::iced_ui::media::resolve_board_thumbnail;
use crate::iced_ui::theme::{
    ACCENT, BG_BASE, BG_CARD, BG_INPUT, BG_SURFACE, BORDER_COLOR, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::model::api::index::IndexPage;

#[derive(Debug, Clone)]
pub enum BoardMessage {
    OpenThread { board_code: String, thread_no: u64, title: String },
    FilterChanged(String),
    NextPage,
    PrevPage,
    Refresh,
    ThreadFocused(usize),
    Scrolled(iced::widget::scrollable::Viewport),
}

pub const BOARD_SCROLLABLE_ID: &str = "board_scrollable";

pub fn thread_card_id(thread_no: u64) -> iced::widget::container::Id {
    iced::widget::container::Id::new(format!("thread_card_{}", thread_no))
}

pub struct BoardView;

impl BoardView {
    pub fn view<'a>(
        board_code: &'a str,
        page: usize,
        index_page: Option<&'a IndexPage>,
        search_filter: &'a str,
        is_refreshing: bool,
        storage_dir: &'a Path,
        focused_idx: usize,
    ) -> Element<'a, BoardMessage> {
        let title_text = text(format!("/{}/ - Board Index", board_code))
            .size(18)
            .color(TEXT_PRIMARY);

        let page_pill = container(
            text(format!("Page {}", page))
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

        let search_input = text_input("Filter threads on page...", search_filter)
            .on_input(BoardMessage::FilterChanged)
            .padding(6)
            .width(Length::Fixed(240.0));

        let prev_btn = button(text("◀ Prev")).on_press(BoardMessage::PrevPage);
        let next_btn = button(text("Next ▶")).on_press(BoardMessage::NextPage);
        let refresh_btn = button(text(if is_refreshing { "🔄 Refreshing..." } else { "🔄 Refresh" }))
            .on_press(BoardMessage::Refresh);

        let toolbar = row![
            title_text,
            page_pill,
            Space::with_width(Length::Fill),
            search_input,
            prev_btn,
            next_btn,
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

        // Thread List
        let mut thread_list = column![].spacing(8).padding(12);

        if let Some(index) = index_page {
            let q = search_filter.trim().to_lowercase();
            for (idx, thread) in index.threads.iter().enumerate() {
                if let Some(op) = thread.op() {
                    let sub = op.clean_sub().unwrap_or_default();
                    let com = op.clean_com().unwrap_or_default();
                    let name = op.clean_name();

                    if !q.is_empty()
                        && !sub.to_lowercase().contains(&q)
                        && !com.to_lowercase().contains(&q)
                        && !name.to_lowercase().contains(&q)
                        && !op.no.to_string().contains(&q)
                    {
                        continue;
                    }

                    let is_focused = idx == focused_idx;
                    let thread_no = op.no;
                    let tab_title = format!("/{}/ - {}", board_code, op.tab_title(36));
                    let b_code = board_code.to_string();

                    let open_btn = button(text("Open Thread →"))
                        .on_press(BoardMessage::OpenThread {
                            board_code: b_code.clone(),
                            thread_no,
                            title: tab_title,
                        })
                        .style(|_theme, _status| iced::widget::button::Style {
                            background: Some(ACCENT.into()),
                            text_color: TEXT_PRIMARY,
                            border: iced::Border {
                                radius: 4.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        });

                    let op_header = row![
                        text(format!("#{}", op.no)).size(13).color(if is_focused { ACCENT } else { TEXT_MUTED }),
                        text(name).size(13).color(TEXT_SECONDARY),
                        if let Some(now) = &op.now {
                            text(now).size(12).color(TEXT_MUTED)
                        } else {
                            text("").size(12)
                        },
                        Space::with_width(Length::Fill),
                        open_btn,
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center);

                    let mut text_col = column![op_header].spacing(6).width(Length::Fill);

                    if !sub.is_empty() {
                        text_col = text_col.push(
                            text(sub)
                                .size(15)
                                .color(TEXT_PRIMARY),
                        );
                    }

                    if !com.is_empty() {
                        text_col = text_col.push(
                            text(com)
                                .size(13)
                                .color(TEXT_SECONDARY),
                        );
                    }

                    let mut card_row = row![].spacing(12).align_y(Alignment::Start);

                    if op.has_file() {
                        if let Some(thumb_path) = resolve_board_thumbnail(storage_dir, board_code, op) {
                            let img_widget = image(thumb_path)
                                .width(Length::Fixed(100.0))
                                .height(Length::Fixed(100.0))
                                .content_fit(ContentFit::Contain);

                            card_row = card_row.push(
                                container(img_widget)
                                    .width(Length::Fixed(100.0))
                                    .height(Length::Fixed(100.0))
                                    .style(|_theme| iced::widget::container::Style {
                                        background: Some(BG_INPUT.into()),
                                        border: iced::Border {
                                            color: BORDER_COLOR,
                                            width: 1.0,
                                            radius: 4.0.into(),
                                        },
                                        ..Default::default()
                                    }),
                            );
                        } else {
                            card_row = card_row.push(
                                container(text("📷 Loading...").size(11).color(TEXT_MUTED))
                                    .width(Length::Fixed(100.0))
                                    .height(Length::Fixed(100.0))
                                    .center_x(Length::Fixed(100.0))
                                    .center_y(Length::Fixed(100.0))
                                    .style(|_theme| iced::widget::container::Style {
                                        background: Some(BG_INPUT.into()),
                                        border: iced::Border {
                                            color: BORDER_COLOR,
                                            width: 1.0,
                                            radius: 4.0.into(),
                                        },
                                        ..Default::default()
                                    }),
                            );
                        }
                    }

                    card_row = card_row.push(text_col);

                    let card = container(card_row)
                        .id(thread_card_id(op.no))
                        .padding(12)
                        .width(Length::Fill)
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(BG_CARD.into()),
                            border: iced::Border {
                                color: if is_focused { ACCENT } else { BORDER_COLOR },
                                width: if is_focused { 2.0 } else { 1.0 },
                                radius: 6.0.into(),
                            },
                            ..Default::default()
                        });

                    let clickable_card = button(card)
                        .on_press(BoardMessage::ThreadFocused(idx))
                        .padding(0)
                        .style(|_theme, _status| iced::widget::button::Style::default())
                        .width(Length::Fill);

                    thread_list = thread_list.push(clickable_card);
                }
            }
        } else {
            thread_list = thread_list.push(
                container(text("Loading board index...").size(14).color(TEXT_MUTED))
                    .padding(24)
                    .center_x(Length::Fill),
            );
        }

        let main_layout = column![
            toolbar_container,
            scrollable(thread_list)
                .id(scrollable::Id::new(BOARD_SCROLLABLE_ID))
                .on_scroll(BoardMessage::Scrolled)
                .height(Length::Fill),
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
