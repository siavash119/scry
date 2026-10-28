use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use iced::widget::{button, column, container, image, row, scrollable, text, Space};
use iced::{Alignment, ContentFit, Element, Length};

use crate::iced_ui::components::post_card::{build_thread_post_media, PostCard};
use crate::iced_ui::components::rich_comment::render_comment_static;
use crate::iced_ui::components::toolbar::Toolbar;
use crate::iced_ui::gif::GifAnimation;
use crate::iced_ui::media::{calculate_thumbnail_size, resolve_board_thumbnail};
use crate::iced_ui::theme::AppPalette;
use crate::model::api::index::IndexPage;
use crate::model::api::post::Post;

#[derive(Debug, Clone)]
pub enum BoardMessage {
    OpenThread { board_code: String, thread_no: u64, title: String },
    FilterChanged(String),
    NextPage,
    PrevPage,
    Refresh,
    ThreadFocused(usize),
    ToggleExpandMedia(u64),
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
        palette: &'a AppPalette,
        expanded_media: &'a [Vec<u64>],
        gif_cache: &'a HashMap<PathBuf, GifAnimation>,
        elapsed: Duration,
        viewport_height: f32,
        viewport_width: f32,
    ) -> Element<'a, BoardMessage> {
        let p = *palette;
        let prev_btn = if page > 1 {
            button(text("◀ Prev")).on_press(BoardMessage::PrevPage)
        } else {
            button(text("◀ Prev")).style(move |_theme, _status| iced::widget::button::Style {
                text_color: p.text_muted,
                ..Default::default()
            })
        };
        let next_btn = button(text("Next ▶")).on_press(BoardMessage::NextPage);

        let toolbar_container = Toolbar::new(palette)
            .title(format!("/{}/ - Board Index", board_code))
            .push_pill(format!("Page {}", page))
            .search("Filter threads on page...", search_filter, BoardMessage::FilterChanged)
            .push_right(prev_btn)
            .push_right(next_btn)
            .refresh(is_refreshing, BoardMessage::Refresh)
            .view();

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
                        .style(move |_theme, _status| iced::widget::button::Style {
                            background: Some(p.accent.into()),
                            text_color: p.text_primary,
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
                        .color(p.text_muted);

                    let is_expanded = op.has_file() && expanded_media.contains(&vec![op.no]);
                    let (file_info, media, should_push_down) = build_thread_post_media(
                        storage_dir,
                        board_code,
                        op.no,
                        op,
                        is_expanded,
                        gif_cache,
                        elapsed,
                        viewport_width,
                        viewport_height,
                        175.0,
                        palette,
                        BoardMessage::ToggleExpandMedia(op.no),
                    );

                    let mut extra_children = Vec::new();

                    // If posts are omitted, show an informational note
                    let omitted_posts = op.omitted_posts.unwrap_or(0);
                    let omitted_images = op.omitted_images.unwrap_or(0);
                    if omitted_posts > 0 {
                        let omitted_str = if omitted_images > 0 {
                            format!("… {} posts and {} images omitted. Click to view.", omitted_posts, omitted_images)
                        } else {
                            format!("… {} posts omitted. Click to view.", omitted_posts)
                        };
                        extra_children.push(
                            text(omitted_str)
                                .size(11)
                                .color(p.text_muted)
                                .into(),
                        );
                    }

                    // Render nested replies under the OP
                    for reply in thread.replies() {
                        let indented_reply = Self::view_board_reply(
                            reply,
                            board_code,
                            storage_dir,
                            font_scale,
                            palette,
                        );
                        extra_children.push(indented_reply);
                    }

                    let comment_element = if !com.is_empty() {
                        Some(render_comment_static(&com, font_scale, palette))
                    } else {
                        None
                    };

                    let mut op_card = PostCard::new(op, storage_dir, idx, palette)
                        .id(thread_card_id(op.no))
                        .focused(is_focused)
                        .matched(is_matched)
                        .font_scale(font_scale)
                        .number_color(if is_focused { p.accent } else { p.text_muted })
                        .padding(12.0)
                        .background(p.bg_card)
                        .push_trailing_header(stats_badge)
                        .push_trailing_header(Space::new().width(Length::Fill))
                        .push_trailing_header(open_btn)
                        .file_info(file_info)
                        .media(media, should_push_down)
                        .comment(comment_element)
                        .on_press(BoardMessage::ThreadFocused(idx));

                    for child in extra_children {
                        op_card = op_card.push_extra_child(child);
                    }

                    thread_list = thread_list.push(op_card.view());
                }
            }
        } else {
            thread_list = thread_list.push(
                container(text("Loading board index...").size(14).color(p.text_muted))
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
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_base.into()),
                ..Default::default()
            })
            .into()
    }

    /// Renders an indented preview reply post under an OP on the board index.
    fn view_board_reply<'a>(
        reply: &'a Post,
        board_code: &'a str,
        storage_dir: &'a Path,
        font_scale: f32,
        palette: &'a AppPalette,
    ) -> Element<'a, BoardMessage> {
        let p = *palette;
        let scale = font_scale.clamp(0.5, 3.0);
        let s_nested = (11.0 * scale).round();

        let mut reply_header = row![
            text(format!("↳ #{}", reply.no)).size(s_nested).color(p.accent),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        if let Some(code) = &reply.country {
            let flag_widget = crate::iced_ui::components::render_flag_badge(
                storage_dir,
                code,
                reply.country_name.as_deref(),
                palette,
            );
            reply_header = reply_header.push(flag_widget);
        }

        reply_header = reply_header.push(
            text(reply.clean_name())
                .size(s_nested)
                .color(p.text_secondary),
        );

        if let Some(now) = &reply.now {
            reply_header = reply_header.push(
                text(now)
                    .size((10.0 * scale).round())
                    .color(p.text_muted),
            );
        }

        let mut reply_top_col = column![reply_header].spacing(1);

        let (reply_file_info, reply_media): (Option<Element<'a, BoardMessage>>, Option<Element<'a, BoardMessage>>) = if reply.has_file() {
            let fname = reply.clean_filename().unwrap_or_else(|| "file".to_string());
            let ext = reply.ext.clone().unwrap_or_default();
            let dim = format!("{}x{}", reply.w.unwrap_or(0), reply.h.unwrap_or(0));
            let file_info = text(format!("📁 {}{} ({})", fname, ext, dim))
                .size((10.0 * scale).round())
                .color(p.text_muted);

            let media_widget: Element<'a, BoardMessage> = if let Some(thumb_path) = resolve_board_thumbnail(storage_dir, board_code, reply) {
                let (t_w, t_h) = calculate_thumbnail_size(reply.tn_w, reply.tn_h, reply.w, reply.h, 90.0);
                let img_widget = image(thumb_path)
                    .width(t_w)
                    .height(t_h)
                    .content_fit(ContentFit::Contain);

                container(img_widget).into()
            } else {
                container(text("📷").size(11).color(p.text_muted))
                    .width(Length::Fixed(80.0))
                    .height(Length::Fixed(80.0))
                    .center_x(Length::Fixed(80.0))
                    .center_y(Length::Fixed(80.0))
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.bg_input.into()),
                        border: iced::Border {
                            color: p.border_color,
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

        let reply_com_column: Element<'a, BoardMessage> = if let Some(com) = &reply.com {
            render_comment_static(com, font_scale * 0.85, palette)
        } else {
            column![].into()
        };

        let mut reply_body_row = row![].spacing(6).align_y(Alignment::Start);
        if let Some(media) = reply_media {
            reply_body_row = reply_body_row.push(media);
        }
        reply_body_row = reply_body_row.push(reply_com_column);

        reply_card_col = reply_card_col.push(reply_body_row);

        let reply_box = container(reply_card_col)
            .padding(8)
            .width(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_input.into()),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            });

        row![
            Space::new().width(Length::Fixed(24.0)),
            reply_box,
        ]
        .spacing(4)
        .width(Length::Fill)
        .into()
    }
}
