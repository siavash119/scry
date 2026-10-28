use std::path::Path;
use iced::widget::{button, column, container, image, row, scrollable, text, text_input, Space};
use iced::{Alignment, ContentFit, Element, Length};
use crate::iced_ui::media::resolve_board_thumbnail;
use crate::iced_ui::theme::{
    ACCENT, ACCENT_GREEN, BG_BASE, BG_CARD, BG_INPUT, BG_SURFACE, BORDER_COLOR, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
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

pub fn thread_card_id(thread_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("thread_card_{}", thread_no))
}

pub struct BoardView;

impl BoardView {
    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(
        board_code: &'a str,
        page: usize,
        index_page: Option<&'a IndexPage>,
        search_filter: &'a str,
        is_refreshing: bool,
        storage_dir: &'a Path,
        focused_idx: usize,
        highlight_matches: Option<&[usize]>,
        font_scale: f32,
    ) -> Element<'a, BoardMessage> {
        let scale = font_scale.clamp(0.5, 3.0);
        let s_body = (13.0 * scale).round();
        let s_sub = (15.0 * scale).round();
        let s_meta = (12.0 * scale).round();
        let s_nested = (11.0 * scale).round();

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

        let prev_btn = if page > 1 {
            button(text("◀ Prev")).on_press(BoardMessage::PrevPage)
        } else {
            button(text("◀ Prev")).style(|_theme, _status| iced::widget::button::Style {
                text_color: TEXT_MUTED,
                ..Default::default()
            })
        };
        let next_btn = button(text("Next ▶")).on_press(BoardMessage::NextPage);
        let refresh_btn = button(text(if is_refreshing { "🔄 Refreshing..." } else { "🔄 Refresh" }))
            .on_press(BoardMessage::Refresh);

        let toolbar = row![
            title_text,
            page_pill,
            Space::new().width(Length::Fill),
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

                    let matches_op = q.is_empty()
                        || sub.to_lowercase().contains(&q)
                        || com.to_lowercase().contains(&q)
                        || name.to_lowercase().contains(&q)
                        || op.no.to_string().contains(&q);

                    let matches_reply = !q.is_empty() && thread.replies().iter().any(|r| {
                        r.clean_com().unwrap_or_default().to_lowercase().contains(&q)
                            || r.clean_name().to_lowercase().contains(&q)
                            || r.no.to_string().contains(&q)
                    });

                    if !matches_op && !matches_reply {
                        continue;
                    }

                    let is_focused = idx == focused_idx;
                    let is_matched = highlight_matches.map(|m| m.contains(&idx)).unwrap_or(false);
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

                    let replies_count = op.replies.unwrap_or(thread.replies().len() as u32);
                    let images_count = op.images.unwrap_or(0);
                    let stats_badge = text(format!("💬 {}  🖼 {}", replies_count, images_count))
                        .size(11)
                        .color(TEXT_MUTED);

                    let mut op_header = row![
                        text(format!("#{}", op.no)).size(s_body).color(if is_focused { ACCENT } else { TEXT_MUTED }),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center);

                    if let Some(code) = &op.country {
                        let flag_widget = crate::iced_ui::components::render_flag_badge(storage_dir, code, op.country_name.as_deref());
                        op_header = op_header.push(flag_widget);
                    }

                    op_header = op_header.push(text(name).size(s_body).color(TEXT_SECONDARY));
                    if let Some(now) = &op.now {
                        op_header = op_header.push(text(now).size(s_meta).color(TEXT_MUTED));
                    }

                    if is_matched {
                        op_header = op_header.push(
                            container(text("MATCH").size(10).color(iced::Color::BLACK))
                                .padding([2, 5])
                                .style(|_theme| iced::widget::container::Style {
                                    background: Some(crate::iced_ui::theme::MATCH_HIGHLIGHT.into()),
                                    border: iced::Border {
                                        radius: 3.0.into(),
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                }),
                        );
                    }

                    op_header = op_header.push(stats_badge);
                    op_header = op_header.push(Space::new().width(Length::Fill));
                    op_header = op_header.push(open_btn);

                    let mut top_header_col = column![op_header].spacing(1);

                    let (file_info_element, media_element): (Option<Element<'a, BoardMessage>>, Option<Element<'a, BoardMessage>>) = if op.has_file() {
                        let fname = op.clean_filename().unwrap_or_else(|| "file".to_string());
                        let ext = op.ext.clone().unwrap_or_default();
                        let dim = format!("{}x{}", op.w.unwrap_or(0), op.h.unwrap_or(0));
                        let file_info = text(format!("📁 {}{} ({})", fname, ext, dim))
                            .size((11.0 * scale).round())
                            .color(TEXT_MUTED);

                        let media_widget: Element<'a, BoardMessage> = if let Some(thumb_path) = resolve_board_thumbnail(storage_dir, board_code, op) {
                            let (t_w, t_h) = crate::iced_ui::components::thread_view::calculate_thumbnail_size(op.tn_w, op.tn_h, op.w, op.h, 175.0);
                            let img_widget = image(thumb_path)
                                .width(t_w)
                                .height(t_h)
                                .content_fit(ContentFit::Contain);

                            container(img_widget).into()
                        } else {
                            container(text("📷 Loading...").size(11).color(TEXT_MUTED))
                                .width(Length::Fixed(175.0))
                                .height(Length::Fixed(175.0))
                                .center_x(Length::Fixed(175.0))
                                .center_y(Length::Fixed(175.0))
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
                        };

                        (Some(file_info.into()), Some(media_widget))
                    } else {
                        (None, None)
                    };

                    if let Some(f_info) = file_info_element {
                        top_header_col = top_header_col.push(f_info);
                    }

                    let mut card_content = column![top_header_col].spacing(6);

                    let mut right_col = column![].spacing(4).width(Length::Fill);

                    if !sub.is_empty() {
                        right_col = right_col.push(
                            text(sub)
                                .size(s_sub)
                                .color(TEXT_PRIMARY),
                        );
                    }

                    if !com.is_empty() {
                        right_col = right_col.push(
                            text(com)
                                .size(s_body)
                                .color(TEXT_SECONDARY),
                        );
                    }

                    let mut op_body_row = row![].spacing(8).align_y(Alignment::Start);
                    if let Some(media) = media_element {
                        op_body_row = op_body_row.push(media);
                    }
                    op_body_row = op_body_row.push(right_col);

                    card_content = card_content.push(op_body_row);

                    // If posts are omitted, show an informational note
                    let omitted_posts = op.omitted_posts.unwrap_or(0);
                    let omitted_images = op.omitted_images.unwrap_or(0);
                    if omitted_posts > 0 {
                        let omitted_str = if omitted_images > 0 {
                            format!("… {} posts and {} images omitted. Click to view.", omitted_posts, omitted_images)
                        } else {
                            format!("… {} posts omitted. Click to view.", omitted_posts)
                        };
                        card_content = card_content.push(
                            text(omitted_str)
                                .size(11)
                                .color(TEXT_MUTED),
                        );
                    }

                    // Render nested replies under the OP
                    for reply in thread.replies() {
                        let mut reply_header = row![
                            text(format!("↳ #{}", reply.no)).size(s_nested).color(ACCENT),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center);

                        if let Some(code) = &reply.country {
                            let flag_widget = crate::iced_ui::components::render_flag_badge(storage_dir, code, reply.country_name.as_deref());
                            reply_header = reply_header.push(flag_widget);
                        }

                        reply_header = reply_header.push(text(reply.clean_name()).size(s_nested).color(TEXT_SECONDARY));

                        if let Some(now) = &reply.now {
                            reply_header = reply_header.push(text(now).size((10.0 * scale).round()).color(TEXT_MUTED));
                        }

                        let mut reply_top_col = column![reply_header].spacing(1);

                        let (reply_file_info, reply_media): (Option<Element<'a, BoardMessage>>, Option<Element<'a, BoardMessage>>) = if reply.has_file() {
                            let fname = reply.clean_filename().unwrap_or_else(|| "file".to_string());
                            let ext = reply.ext.clone().unwrap_or_default();
                            let dim = format!("{}x{}", reply.w.unwrap_or(0), reply.h.unwrap_or(0));
                            let file_info = text(format!("📁 {}{} ({})", fname, ext, dim))
                                .size((10.0 * scale).round())
                                .color(TEXT_MUTED);

                            let media_widget: Element<'a, BoardMessage> = if let Some(thumb_path) = resolve_board_thumbnail(storage_dir, board_code, reply) {
                                let (t_w, t_h) = crate::iced_ui::components::thread_view::calculate_thumbnail_size(reply.tn_w, reply.tn_h, reply.w, reply.h, 90.0);
                                let img_widget = image(thumb_path)
                                    .width(t_w)
                                    .height(t_h)
                                    .content_fit(ContentFit::Contain);

                                container(img_widget).into()
                            } else {
                                container(text("📷").size(11).color(TEXT_MUTED))
                                    .width(Length::Fixed(80.0))
                                    .height(Length::Fixed(80.0))
                                    .center_x(Length::Fixed(80.0))
                                    .center_y(Length::Fixed(80.0))
                                    .style(|_theme| iced::widget::container::Style {
                                        background: Some(BG_INPUT.into()),
                                        border: iced::Border {
                                            color: BORDER_COLOR,
                                            width: 1.0,
                                            radius: 3.0.into(),
                                        },
                                        ..Default::default()
                                    })
                                    .into()
                            };

                            (Some(file_info.into()), Some(media_widget))
                        } else {
                            (None, None)
                        };

                        if let Some(f_info) = reply_file_info {
                            reply_top_col = reply_top_col.push(f_info);
                        }

                        let mut reply_card_col = column![reply_top_col].spacing(6).width(Length::Fill);

                        let mut reply_com_column = column![].spacing(2).width(Length::Fill);
                        if let Some(com) = &reply.com {
                            let clean = crate::model::api::clean_html_comment(com);
                            for line in clean.lines() {
                                let trimmed = line.trim();
                                if trimmed.starts_with('>') && !trimmed.starts_with(">>") {
                                    reply_com_column = reply_com_column.push(
                                        text(line.to_string())
                                            .size(s_nested)
                                            .color(ACCENT_GREEN),
                                    );
                                } else if trimmed.starts_with(">>") {
                                    reply_com_column = reply_com_column.push(
                                        text(line.to_string())
                                            .size(s_nested)
                                            .color(ACCENT),
                                    );
                                } else {
                                    reply_com_column = reply_com_column.push(
                                        text(line.to_string())
                                            .size(s_nested)
                                            .color(TEXT_PRIMARY),
                                    );
                                }
                            }
                        }

                        let mut reply_body_row = row![].spacing(6).align_y(Alignment::Start);
                        if let Some(media) = reply_media {
                            reply_body_row = reply_body_row.push(media);
                        }
                        reply_body_row = reply_body_row.push(reply_com_column);

                        reply_card_col = reply_card_col.push(reply_body_row);

                        let reply_box = container(reply_card_col)
                            .padding(8)
                            .width(Length::Fill)
                            .style(|_theme| iced::widget::container::Style {
                                background: Some(BG_INPUT.into()),
                                border: iced::Border {
                                    color: BORDER_COLOR,
                                    width: 1.0,
                                    radius: 4.0.into(),
                                },
                                ..Default::default()
                            });

                        let indented_reply = row![
                            Space::new().width(Length::Fixed(24.0)),
                            reply_box,
                        ]
                        .spacing(4)
                        .width(Length::Fill);

                        card_content = card_content.push(indented_reply);
                    }

                    let card = container(card_content)
                        .id(thread_card_id(op.no))
                        .padding(12)
                        .width(Length::Fill)
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(BG_CARD.into()),
                            border: iced::Border {
                                color: if is_focused {
                                    ACCENT
                                } else if is_matched {
                                    crate::iced_ui::theme::MATCH_HIGHLIGHT
                                } else {
                                    BORDER_COLOR
                                },
                                width: if is_focused || is_matched { 2.0 } else { 1.0 },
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
                .id(iced::widget::Id::new(BOARD_SCROLLABLE_ID))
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
