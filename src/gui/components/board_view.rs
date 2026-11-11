use iced::Widget;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, text_editor, Space};
use iced::{Alignment, Element, Length};

use crate::gui::components::post_card::{build_thread_post_media, PostCard};
use crate::gui::components::rich_comment::{chan_highlighter_format, render_comment_static, ChanHighlighter};
use crate::gui::components::toolbar::Toolbar;
use crate::gui::gif::GifAnimation;
use crate::gui::theme::AppPalette;
use crate::model::api::index::IndexPage;
use crate::model::api::post::Post;

#[derive(Debug, Clone)]
pub enum BoardMessage {
    OpenThread { board_code: String, thread_no: u64, title: String },
    OpenThreadBackground { board_code: String, thread_no: u64, title: String },
    OpenCatalog(String),
    OpenArchive(String),
    FilterChanged(String),
    NextPage,
    PrevPage,
    Refresh,
    ThreadFocused(usize),
    ToggleExpandMedia(u64),
    CommentAction {
        path: Vec<u64>,
        post_no: u64,
        action: iced::widget::text_editor::Action,
    },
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
        comment_contents: &'a HashMap<Vec<u64>, text_editor::Content>,
        filters: &'a [crate::model::filter::FilterRule],
    ) -> Element<'a, BoardMessage> {
        let p = *palette;
        let scale = font_scale.clamp(0.5, 3.0);
        let s_body = (13.0 * scale).round();

        let prev_btn: Element<'_, BoardMessage> = if page > 1 {
            button(text("◀ Prev")).on_press(BoardMessage::PrevPage).boxed()
        } else {
            button(text("◀ Prev")).style(move |_theme, _status| iced::widget::button::Style {
                text_color: p.text_muted,
                ..Default::default()
            }).boxed()
        };
        let next_btn = button(text("Next ▶")).on_press(BoardMessage::NextPage);
        let catalog_btn = button(text("📋 Catalog"))
            .padding([4, 8])
            .on_press(BoardMessage::OpenCatalog(board_code.to_string()));
        let archive_btn = button(text("💾 Archive"))
            .padding([4, 8])
            .on_press(BoardMessage::OpenArchive(board_code.to_string()));

        let toolbar_container = Toolbar::new(palette)
            .title(format!("/{}/ - Board Index", board_code))
            .push_pill(format!("Page {}", page))
            .push_left(catalog_btn)
            .push_left(archive_btn)
            .search("Filter", search_filter, BoardMessage::FilterChanged)
            .push_right(prev_btn)
            .push_right(next_btn)
            .refresh(is_refreshing, BoardMessage::Refresh)
            .view();

        // Thread List
        let mut thread_list = column![].spacing(8).padding(12);

        if let Some(index) = index_page {
            for (idx, thread) in index.threads.iter().enumerate() {
                if !crate::gui::app::state::is_thread_visible(thread, board_code, search_filter, filters) {
                    continue;
                }
                if let Some(op) = thread.op() {

                    let is_focused = idx == focused_idx;
                    let is_matched = highlight_matches.map(|m| m.contains(&idx)).unwrap_or(false);
                    let thread_no = op.no;
                    let tab_title = format!("/{}/ - {}", board_code, op.tab_title(36));
                    let b_code = board_code.to_string();

                    let open_btn = mouse_area(
                        button(text("Open Thread →"))
                            .on_press(BoardMessage::OpenThread {
                                board_code: b_code.clone(),
                                thread_no,
                                title: tab_title.clone(),
                            })
                            .style(move |_theme, _status| iced::widget::button::Style {
                                background: Some(p.accent.into()),
                                text_color: p.text_primary,
                                border: iced::Border {
                                    radius: 4.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            })
                    )
                    .on_middle_press(BoardMessage::OpenThreadBackground {
                        board_code: b_code.clone(),
                        thread_no,
                        title: tab_title.clone(),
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
                        &[op.no],
                        is_expanded,
                        gif_cache,
                        elapsed,
                        viewport_width,
                        viewport_height,
                        175.0,
                        palette,
                        BoardMessage::ToggleExpandMedia(op.no),
                        None,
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
                                .boxed(),
                        );
                    }

                    // Render nested replies under the OP
                    for reply in thread.replies() {
                        let indented_reply = Self::view_board_reply(
                            reply,
                            board_code,
                            op.no,
                            storage_dir,
                            font_scale,
                            palette,
                            comment_contents,
                            expanded_media,
                            gif_cache,
                            elapsed,
                            viewport_height,
                            viewport_width,
                        );
                        extra_children.push(indented_reply);
                    }

                    let op_path = vec![op.no];
                    let comment_element: Option<Element<'a, BoardMessage>> = if let Some(com) = &op.com {
                        if let Some(content) = comment_contents.get(&op_path) {
                            let post_no = op.no;
                            let path_cloned = op_path.clone();
                            let editor = text_editor(content)
                                .size(s_body)
                                .padding(0)
                                .highlight_with::<ChanHighlighter>((), chan_highlighter_format)
                                .style(move |_theme, _status| iced::widget::text_editor::Style {
                                    background: iced::Background::Color(iced::Color::TRANSPARENT),
                                    border: iced::Border::default(),
                                    placeholder: p.text_muted,
                                    value: p.text_primary,
                                    selection: p.accent,
                                })
                                .on_action(move |action| BoardMessage::CommentAction { path: path_cloned.clone(), post_no, action });

                            Some(editor.boxed())
                        } else {
                            Some(render_comment_static(com, font_scale, palette))
                        }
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
                        .on_press(BoardMessage::ThreadFocused(idx))
                        .on_middle_press(BoardMessage::OpenThreadBackground {
                            board_code: b_code,
                            thread_no,
                            title: tab_title,
                        });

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
                    .center_x(Length::Fill)
                    .boxed(),
            );
        }

        let body_content = scrollable(thread_list)
            .id(iced::widget::Id::new(BOARD_SCROLLABLE_ID))
            .on_scroll(|scroll| BoardMessage::Scrolled(scroll.viewport))
            .height(Length::Fill);

        crate::gui::components::page_layout::PageLayout::view(
            toolbar_container,
            body_content.boxed(),
            palette,
        )
    }

    /// Renders an indented preview reply post under an OP on the board index.
    #[allow(clippy::too_many_arguments)]
    fn view_board_reply<'a>(
        reply: &'a Post,
        board_code: &'a str,
        thread_no: u64,
        storage_dir: &'a Path,
        font_scale: f32,
        palette: &'a AppPalette,
        comment_contents: &'a HashMap<Vec<u64>, text_editor::Content>,
        expanded_media: &'a [Vec<u64>],
        gif_cache: &'a HashMap<PathBuf, GifAnimation>,
        elapsed: Duration,
        viewport_height: f32,
        viewport_width: f32,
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
            let flag_widget = crate::gui::components::render_flag_badge(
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
                .color(p.text_secondary)
                .boxed(),
        );

        if let Some(now) = &reply.now {
            reply_header = reply_header.push(
                text(now)
                    .size((10.0 * scale).round())
                    .color(p.text_muted)
                    .boxed(),
            );
        }

        let mut reply_top_col = column![reply_header].spacing(1);

        let is_expanded = reply.has_file() && expanded_media.contains(&vec![reply.no]);
        let indent_offset = 48.0;
        let nested_available_w = (viewport_width - indent_offset).max(200.0);
        let available_h = (viewport_height - 110.0).max(200.0);

        let (reply_file_info, reply_media, should_push_down) = build_thread_post_media(
            storage_dir,
            board_code,
            thread_no,
            reply,
            &[reply.no],
            is_expanded,
            gif_cache,
            elapsed,
            nested_available_w,
            available_h,
            90.0,
            palette,
            BoardMessage::ToggleExpandMedia(reply.no),
            None,
        );

        if let Some(f_info) = reply_file_info {
            reply_top_col = reply_top_col.push(f_info);
        }

        let mut reply_card_col = column![reply_top_col].spacing(6).width(Length::Fill);

        let reply_path = vec![reply.no];
        let reply_com_column: Element<'a, BoardMessage> = if let Some(com) = &reply.com {
            if let Some(content) = comment_contents.get(&reply_path) {
                let post_no = reply.no;
                let path_cloned = reply_path.clone();
                let editor = text_editor(content)
                    .size(s_nested)
                    .padding(0)
                    .highlight_with::<ChanHighlighter>((), chan_highlighter_format)
                    .style(move |_theme, _status| iced::widget::text_editor::Style {
                        background: iced::Background::Color(iced::Color::TRANSPARENT),
                        border: iced::Border::default(),
                        placeholder: p.text_muted,
                        value: p.text_primary,
                        selection: p.accent,
                    })
                    .on_action(move |action| BoardMessage::CommentAction { path: path_cloned.clone(), post_no, action });

                editor.boxed()
            } else {
                render_comment_static(com, font_scale * 0.85, palette)
            }
        } else {
            iced::widget::Space::new().width(0).height(0).boxed()
        };

        if let Some(media) = reply_media {
            if should_push_down {
                reply_card_col = reply_card_col.push(media);
                reply_card_col = reply_card_col.push(reply_com_column);
            } else {
                let reply_body_row = row![media, reply_com_column].spacing(6).align_y(Alignment::Start);
                reply_card_col = reply_card_col.push(reply_body_row.boxed());
            }
        } else {
            reply_card_col = reply_card_col.push(reply_com_column);
        }

        let reply_box = container(reply_card_col)
            .id(crate::gui::components::thread_view::post_card_id(reply.no))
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
        .boxed()
    }
}
