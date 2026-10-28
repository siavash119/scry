use iced::widget::{button, column, container, image, mouse_area, row, scrollable, text, text_input, Id, Space};
use iced::{Alignment, ContentFit, Element, Length};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::iced_ui::components::thread_view::{calculate_expanded_image_size, calculate_thumbnail_size};
use crate::iced_ui::gif::GifAnimation;
use crate::iced_ui::media::{resolve_thread_media, resolve_thread_thumbnail};
use crate::iced_ui::theme::{
    ACCENT, ACCENT_GREEN, BG_BASE, BG_CARD, BG_CARD_ALT, BG_INPUT, BG_SURFACE, BORDER_COLOR, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::model::api::post::Post;

pub const CONTAINER_SCROLLABLE_ID: &str = "container_scrollable";

pub fn container_post_card_id(post_no: u64) -> Id {
    Id::from(format!("container_post_card_{}", post_no))
}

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
    PostFocused(usize),
    ToggleExpandMedia(u64),
    RequestLoadGif(PathBuf),
    OpenThread {
        board_code: String,
        thread_no: u64,
        post_no: u64,
    },
}

pub struct ContainerMergedView;

impl ContainerMergedView {
    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(
        container_title: &'a str,
        child_thread_count: usize,
        merged_posts: &'a [MergedPostItem],
        search_filter: &'a str,
        is_refreshing: bool,
        focused_idx: usize,
        storage_dir: &'a Path,
        expanded_media: &'a [Vec<u64>],
        gif_cache: &'a HashMap<PathBuf, GifAnimation>,
        elapsed: Duration,
        viewport_height: f32,
        viewport_width: f32,
        highlight_matches: Option<&[usize]>,
        font_scale: f32,
    ) -> Element<'a, ContainerMessage> {
        let scale = font_scale.clamp(0.5, 3.0);
        let s_body = (13.0 * scale).round();
        let s_sub = (15.0 * scale).round();
        let s_meta = (12.0 * scale).round();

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

        let mut post_list = column![].spacing(8).padding(8);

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
            for (idx, item) in merged_posts.iter().enumerate() {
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

                let is_focused = idx == focused_idx;
                let is_matched = highlight_matches.map(|m| m.contains(&idx)).unwrap_or(false);

                let source_badge = mouse_area(
                    container(text(format!("/{}/#{}", item.board_code, item.thread_no)).size(11).color(ACCENT))
                        .padding([1, 4])
                        .style(|_theme| iced::widget::container::Style {
                            background: Some(BG_INPUT.into()),
                            border: iced::Border {
                                color: BORDER_COLOR,
                                width: 1.0,
                                radius: 3.0.into(),
                            },
                            ..Default::default()
                        }),
                )
                .on_press(ContainerMessage::OpenThread {
                    board_code: item.board_code.clone(),
                    thread_no: item.thread_no,
                    post_no: p.no,
                })
                .interaction(iced::mouse::Interaction::Pointer);

                let post_no_badge = text(format!("#{}", p.no))
                    .size(s_body)
                    .color(TEXT_PRIMARY);

                let mut header_row = row![
                    source_badge,
                    post_no_badge,
                ]
                .spacing(8)
                .align_y(Alignment::Center);

                if let Some(code) = &p.country {
                    let flag_widget = crate::iced_ui::components::render_flag_badge(storage_dir, code, p.country_name.as_deref());
                    header_row = header_row.push(flag_widget);
                }

                header_row = header_row.push(text(name).size(s_body).color(TEXT_SECONDARY));
                if let Some(now) = &p.now {
                    header_row = header_row.push(text(now).size(s_meta).color(TEXT_MUTED));
                }

                if is_matched {
                    header_row = header_row.push(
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

                let mut top_header_col = column![header_row].spacing(1);

                let is_expanded = p.has_file() && expanded_media.contains(&vec![p.no]);
                let available_w = (viewport_width - 48.0).max(200.0);
                let available_h = (viewport_height - 110.0).max(200.0);
                let (img_w, img_h) = calculate_expanded_image_size(p.w, p.h, available_w, available_h);
                let exp_pixel_w = match img_w {
                    Length::Fixed(w) => w,
                    _ => 0.0,
                };
                let should_push_down = is_expanded && (exp_pixel_w > available_w * 0.55 || (available_w - exp_pixel_w - 8.0) < 300.0);

                // Render media / thumbnail if the post has a file
                let media_widget: Option<Element<'a, ContainerMessage>> = if p.has_file() {
                    let fname = p.clean_filename().unwrap_or_else(|| "file".to_string());
                    let ext = p.ext.clone().unwrap_or_default();
                    let dim = format!("{}x{}", p.w.unwrap_or(0), p.h.unwrap_or(0));
                    let is_video = p.is_video();

                    let file_info = text(format!("📁 {}{} ({})", fname, ext, dim))
                        .size(11)
                        .color(TEXT_MUTED);

                    top_header_col = top_header_col.push(file_info);

                    let (t_w, t_h) = calculate_thumbnail_size(p.tn_w, p.tn_h, p.w, p.h, 175.0);

                    if is_video {
                        let thumb_content: Element<'a, ContainerMessage> = if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, &item.board_code, item.thread_no, p) {
                            image(thumb_path)
                                .width(t_w)
                                .height(t_h)
                                .content_fit(ContentFit::Contain)
                                .into()
                        } else {
                            container(text("▶ Video").size(12).color(TEXT_MUTED))
                                .width(t_w)
                                .height(t_h)
                                .center_x(t_w)
                                .center_y(t_h)
                                .into()
                        };

                        let thumb_btn = button(thumb_content)
                            .on_press(ContainerMessage::ToggleExpandMedia(p.no))
                            .padding(0)
                            .style(|_theme, _status| iced::widget::button::Style {
                                background: None,
                                border: iced::Border::default(),
                                ..Default::default()
                            });

                        let video_tag = container(
                            text(if p.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".mp4")).unwrap_or(false) {
                                "▶ MP4"
                            } else {
                                "▶ WEBM"
                            })
                            .size(11)
                            .color(TEXT_PRIMARY),
                        )
                        .padding([2, 6])
                        .style(|_theme| iced::widget::container::Style {
                            background: Some(ACCENT.into()),
                            border: iced::Border {
                                radius: 3.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        });

                        Some(column![thumb_btn, video_tag].spacing(4).into())
                    } else if is_expanded {
                        let (local_path, _) = resolve_thread_media(storage_dir, &item.board_code, item.thread_no, p);

                        let is_gif = p.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".gif")).unwrap_or(false);
                        let exp_widget: Element<'a, ContainerMessage> = if is_gif {
                            if let Some(anim) = local_path.as_ref().and_then(|path| gif_cache.get(path)) {
                                let handle = anim.frame_at(elapsed);
                                image(handle.clone()).width(img_w).height(img_h).content_fit(ContentFit::ScaleDown).into()
                            } else if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, &item.board_code, item.thread_no, p) {
                                image(thumb_path).width(img_w).height(img_h).content_fit(ContentFit::ScaleDown).into()
                            } else {
                                Space::new().into()
                            }
                        } else if let Some(path) = local_path {
                            image(path).width(img_w).height(img_h).content_fit(ContentFit::ScaleDown).into()
                        } else if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, &item.board_code, item.thread_no, p) {
                            image(thumb_path).width(img_w).height(img_h).content_fit(ContentFit::ScaleDown).into()
                        } else {
                            Space::new().into()
                        };

                        let exp_btn = button(exp_widget)
                            .on_press(ContainerMessage::ToggleExpandMedia(p.no))
                            .padding(0)
                            .style(|_theme, _status| iced::widget::button::Style::default());

                        Some(exp_btn.into())
                    } else if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, &item.board_code, item.thread_no, p) {
                        let img_widget = image(thumb_path)
                            .width(t_w)
                            .height(t_h)
                            .content_fit(ContentFit::Contain);

                        let thumb_btn = button(img_widget)
                            .on_press(ContainerMessage::ToggleExpandMedia(p.no))
                            .padding(0)
                            .style(|_theme, _status| iced::widget::button::Style {
                                background: None,
                                border: iced::Border::default(),
                                ..Default::default()
                            });

                        Some(thumb_btn.into())
                    } else {
                        Some(
                            container(text("📷 Loading...").size(11).color(TEXT_MUTED))
                                .width(t_w)
                                .height(t_h)
                                .center_x(t_w)
                                .center_y(t_h)
                                .into(),
                        )
                    }
                } else {
                    None
                };

                let mut right_col = column![].spacing(4).width(Length::Fill);

                if !sub.is_empty() {
                    right_col = right_col.push(
                        text(sub)
                            .size(s_sub)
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
                                    .size(s_body)
                                    .color(ACCENT_GREEN),
                            );
                        } else if trimmed.starts_with(">>") {
                            com_column = com_column.push(
                                text(line.to_string())
                                    .size(s_body)
                                    .color(ACCENT),
                            );
                        } else {
                            com_column = com_column.push(
                                text(line.to_string())
                                    .size(s_body)
                                    .color(TEXT_PRIMARY),
                            );
                        }
                    }

                    right_col = right_col.push(com_column);
                }

                let mut card_content = column![top_header_col].spacing(6);

                if let Some(media) = media_widget {
                    if should_push_down {
                        card_content = card_content.push(media);
                        card_content = card_content.push(right_col);
                    } else {
                        let body_row = row![media, right_col].spacing(8).align_y(Alignment::Start);
                        card_content = card_content.push(body_row);
                    }
                } else {
                    card_content = card_content.push(right_col);
                }

                let post_bg = if idx % 2 == 0 { BG_CARD } else { BG_CARD_ALT };

                let card = container(card_content)
                    .id(container_post_card_id(p.no))
                    .padding(8)
                    .width(Length::Fill)
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(post_bg.into()),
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

                let clickable_card = mouse_area(card)
                    .on_press(ContainerMessage::PostFocused(idx));

                post_list = post_list.push(clickable_card);
            }
        }

        let main_layout = column![
            toolbar_container,
            scrollable(post_list)
                .id(Id::new(CONTAINER_SCROLLABLE_ID))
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
