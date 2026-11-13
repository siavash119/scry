use std::path::{Path, PathBuf};
use std::time::Duration;
use iced::widget::{button, column, container, image, mouse_area, row, scrollable, text, Column, Row, Space};
use iced::{Alignment, ContentFit, Element, Length, Widget};

use crate::gui::app::state::matches_filter;
use crate::gui::components::rich_comment::render_collapsible_op_comment;
use crate::gui::components::toolbar::{
    toolbar_button, toolbar_button_style, toolbar_toggle_button_style, Toolbar,
};
use crate::gui::components::ViewContext;
use crate::gui::media::{calculate_expanded_image_size, calculate_thumbnail_size};
use crate::model::archive_store::ArchiveStore;
use crate::model::db::ArchivedThreadRecord;

pub const ARCHIVE_SCROLLABLE_ID: &str = "archive_scrollable";

pub fn archive_thread_card_id(thread_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("archive_thread_{}", thread_no))
}

#[derive(Debug, Clone)]
pub enum ArchiveMessage {
    OpenThread { board_code: String, thread_no: u64, title: String },
    OpenThreadBackground { board_code: String, thread_no: u64, title: String },
    DeleteThread { board_code: String, thread_no: u64 },
    FilterChanged(String),
    BoardSelected(String),
    ToggleBoardPicker,
    CloseBoardPicker,
    ToggleFullMediaOnly,
    RescanArchive,
    RebuildDatabase,
    ThreadFocused(usize),
    ToggleExpandMedia(u64),
    ToggleExpandComment(u64),
    CommentAction {
        path: Vec<u64>,
        thread_no: u64,
        action: iced::widget::text_editor::Action,
    },
    Scrolled(iced::widget::scrollable::Viewport),
}

pub struct ArchiveView;

impl ArchiveView {
    pub fn view<'a>(
        board_filter: Option<&'a str>,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, ArchiveMessage> {
        let palette = ctx.palette;
        let p = *palette;
        let font_scale = ctx.font_scale;
        let storage_dir = ctx.storage_dir;
        let gif_cache = ctx.gif_cache;
        let elapsed = ctx.elapsed;
        let viewport_width = ctx.viewport_width;
        let viewport_height = ctx.viewport_height;
        let highlight_matches = ctx.highlight_matches;
        let threads = ctx.tab_state.archive_threads.as_deref();
        let all_boards = &ctx.tab_state.archive_boards;
        let search_filter = &ctx.tab_state.search_filter;
        let full_media_only = ctx.tab_state.archive_full_media_only;
        let is_board_picker_open = ctx.tab_state.archive_board_picker_open;
        let board_picker_focused_idx = ctx.tab_state.archive_board_picker_idx;
        let is_scanning = ctx.tab_state.is_scanning;
        let scan_status_message = ctx.tab_state.scan_status_message.as_deref();
        let focused_idx = ctx.tab_state.focused_idx;
        let expanded_media = &ctx.tab_state.expanded_media;
        let scale = font_scale.clamp(0.5, 3.0);
        let s_title = (14.0 * scale).round();
        let s_body = (13.0 * scale).round();
        let s_meta = (11.0 * scale).round();

        // 1. Build Toolbar
        let title_text = if let Some(b) = board_filter {
            format!("/{}/ - Local Archive", b)
        } else {
            "💾 Local Archive".to_string()
        };

        let mut board_options = vec!["All Boards".to_string()];
        for b in all_boards {
            board_options.push(b.trim_start_matches('/').to_string());
        }

        let selected_board_display = if let Some(b) = board_filter {
            b.trim_start_matches('/').to_string()
        } else {
            "All Boards".to_string()
        };

        let board_btn = button(
            row![
                text(selected_board_display.clone())
                    .size(12)
                    .wrapping(iced::widget::text::Wrapping::None),
                text(if is_board_picker_open { " ▲" } else { " ▼" })
                    .size(10)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(if is_board_picker_open {
                        p.accent
                    } else {
                        p.text_secondary
                    }),
            ]
            .align_y(Alignment::Center),
        )
        .padding([4, 8])
        .style(move |_theme, status| toolbar_toggle_button_style(&p, is_board_picker_open, status))
        .on_press(ArchiveMessage::ToggleBoardPicker);

        let full_media_btn = button(
            text(if full_media_only {
                "✓ 💾 Full Media"
            } else {
                "💾 Full Media"
            })
            .size(12)
            .wrapping(iced::widget::text::Wrapping::None),
        )
        .padding([4, 8])
        .style(move |_theme, status| toolbar_toggle_button_style(&p, full_media_only, status))
        .on_press(ArchiveMessage::ToggleFullMediaOnly);

        let rescan_btn = button(
            text(if is_scanning {
                "⏳ Scanning..."
            } else {
                "🔄 Rescan Archive"
            })
            .size(12)
            .wrapping(iced::widget::text::Wrapping::None),
        )
            .padding([4, 8])
            .style(move |_theme, status| {
                if is_scanning {
                    toolbar_toggle_button_style(&p, true, status)
                } else {
                    toolbar_button_style(&p, status)
                }
            })
            .on_press(ArchiveMessage::RescanArchive);

        let rebuild_btn = toolbar_button("↺ Rebuild DB", palette, ArchiveMessage::RebuildDatabase);

        let visible_count = threads
            .map(|records| {
                records
                    .iter()
                    .filter(|r| {
                        if full_media_only && !r.is_fully_archived {
                            return false;
                        }
                        if !search_filter.trim().is_empty() {
                            let no_str = r.thread_no.to_string();
                            matches_filter(search_filter, &[
                                &r.board,
                                &no_str,
                                r.subject.as_deref().unwrap_or_default(),
                                r.comment.as_deref().unwrap_or_default(),
                                r.author.as_deref().unwrap_or_default(),
                            ])
                        } else {
                            true
                        }
                    })
                    .count()
            })
            .unwrap_or(0);

        let mut toolbar = Toolbar::new(palette)
            .title(title_text)
            .push_pill(format!("{} Threads", visible_count))
            .push_left(board_btn)
            .push_left(full_media_btn)
            .search("Filter", search_filter, ArchiveMessage::FilterChanged)
            .push_right(rescan_btn)
            .push_right(rebuild_btn);

        if let Some(status) = scan_status_message {
            toolbar = toolbar.push_pill(status);
        }

        let toolbar_container = toolbar.view();

        // 2. Thread List / Cards
        let mut thread_list = column![].spacing(12).padding(12);

        match threads {
            None => {
                let loading = container(
                    text("Loading local archive database...")
                        .size(14)
                        .color(p.text_muted),
                )
                .padding(24)
                .center_x(Length::Fill);
                thread_list = thread_list.push(loading.boxed());
            }
            Some(records) => {
                let filtered: Vec<(usize, &ArchivedThreadRecord)> = records
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| {
                        if full_media_only && !r.is_fully_archived {
                            return false;
                        }
                        let no_str = r.thread_no.to_string();
                        matches_filter(search_filter, &[
                            &r.board,
                            &no_str,
                            r.subject.as_deref().unwrap_or_default(),
                            r.comment.as_deref().unwrap_or_default(),
                            r.author.as_deref().unwrap_or_default(),
                        ])
                    })
                    .collect();

                if filtered.is_empty() {
                    let empty_msg = if records.is_empty() {
                        "No archived threads found in local database. Click 'Rescan Archive' to scan local folders."
                    } else if full_media_only {
                        "No archived threads match the full media filter."
                    } else {
                        "No archived threads match the active search filter."
                    };

                    let empty_container = container(
                        column![
                            text(empty_msg).size(14).color(p.text_muted),
                            button(text("🔄 Rescan Archive Now"))
                                .padding([6, 12])
                                .on_press(ArchiveMessage::RescanArchive)
                        ]
                        .spacing(12)
                        .align_x(Alignment::Center),
                    )
                    .padding(32)
                    .center_x(Length::Fill);

                    thread_list = thread_list.push(empty_container.boxed());
                } else {
                    for (visible_idx, &(orig_idx, record)) in filtered.iter().enumerate() {
                        let is_focused = orig_idx == focused_idx;
                        let is_matched = highlight_matches.map(|m| m.contains(&orig_idx)).unwrap_or(false);
                        let thread_no = record.thread_no;
                        let board_code = record.board.clone();

                        let raw_title = record
                            .subject
                            .as_deref()
                            .or(record.comment.as_deref())
                            .unwrap_or("Thread");
                        let single_line_title = raw_title.replace("\r\n", " ").replace(['\n', '\r'], " ");
                        let clean_title = single_line_title.split_whitespace().collect::<Vec<_>>().join(" ");
                        let open_title = format!("/{}/ - {}", board_code, clean_title);

                        // Card Header Row
                        let board_badge = container(
                            text(format!("/{}/", board_code))
                                .size(s_meta)
                                .color(p.accent),
                        )
                        .padding([2, 6])
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(p.bg_input.into()),
                            border: iced::Border {
                                color: p.border_color,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        });

                        let thread_no_label = text(format!("#{}", thread_no))
                            .size(s_body)
                            .color(p.accent);

                        let author_label = text(record.author.as_deref().unwrap_or("Anonymous"))
                            .size(s_body)
                            .color(p.text_secondary);

                        let mut header_row: Row<Element<'a, ArchiveMessage>> = row![
                            board_badge.boxed(),
                            thread_no_label.boxed(),
                            author_label.boxed(),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center);

                        if let Some(ref trip) = record.tripcode {
                            header_row = header_row.push(
                                text(trip.clone()).size(s_body).color(p.accent_green).boxed(),
                            );
                        }

                        let formatted_time = format_unix_timestamp(record.op_time);
                        header_row = header_row.push(
                            text(formatted_time).size(s_meta).color(p.text_muted).boxed(),
                        );

                        if record.is_sticky {
                            header_row = header_row.push(
                                text("📌 Sticky").size(s_meta).color(p.accent_green).boxed(),
                            );
                        }
                        if record.is_closed {
                            header_row = header_row.push(
                                text("🔒 Closed").size(s_meta).color(p.accent_orange).boxed(),
                            );
                        }
                        if record.is_dead {
                            header_row = header_row.push(
                                text("💀 Dead").size(s_meta).color(p.danger).boxed(),
                            );
                        }

                        // Media status: only display Full Media if all original media is present in archive
                        if record.is_fully_archived {
                            header_row = header_row.push(
                                text("💾 Full Media").size(s_meta).color(p.accent_green).boxed(),
                            );
                        }

                        if is_matched {
                            let match_tag = container(
                                text("MATCH").size(10).color(p.bg_base)
                            )
                            .padding([1, 4])
                            .style(move |_theme| iced::widget::container::Style {
                                background: Some(p.match_highlight.into()),
                                border: iced::Border {
                                    radius: 3.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            });
                            header_row = header_row.push(match_tag.boxed());
                        }

                        header_row = header_row.push(Space::new().width(Length::Fill).boxed());

                        // Action Buttons: Open & Delete
                        let open_btn = mouse_area(
                            button(
                                text("Open Thread →")
                                    .size(12)
                                    .wrapping(iced::widget::text::Wrapping::None),
                            )
                            .padding([4, 8])
                            .style(move |_theme, status| {
                                let is_hovered =
                                    matches!(status, iced::widget::button::Status::Hovered);
                                iced::widget::button::Style {
                                    background: Some(
                                        if is_hovered { p.bg_card_hover } else { p.bg_input }
                                            .into(),
                                    ),
                                    text_color: if is_hovered { p.accent } else { p.text_primary },
                                    border: iced::Border {
                                        color: if is_hovered { p.accent } else { p.border_color },
                                        width: 1.0,
                                        radius: 4.0.into(),
                                    },
                                    ..Default::default()
                                }
                            })
                            .on_press(ArchiveMessage::OpenThread {
                                board_code: board_code.clone(),
                                thread_no,
                                title: open_title.clone(),
                            }),
                        )
                        .on_middle_press(ArchiveMessage::OpenThreadBackground {
                            board_code: board_code.clone(),
                            thread_no,
                            title: open_title.clone(),
                        });

                        let b_code_del = board_code.clone();
                        let delete_btn = button(text("🗑 Delete").size(12))
                            .padding([4, 8])
                            .style(move |_theme, _status| iced::widget::button::Style {
                                background: Some(p.bg_input.into()),
                                text_color: p.danger,
                                border: iced::Border {
                                    color: p.danger,
                                    width: 1.0,
                                    radius: 4.0.into(),
                                },
                                ..Default::default()
                            })
                            .on_press(ArchiveMessage::DeleteThread {
                                board_code: b_code_del,
                                thread_no,
                            });

                        header_row = header_row.push(open_btn.boxed()).push(delete_btn.boxed());

                        // Thumbnail / Media Element
                        let is_expanded = expanded_media.contains(&vec![thread_no]);
                        let post = record.to_op_post();
                        let is_video = post.is_video();
                        let is_gif = post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".gif")).unwrap_or(false);

                        let available_w = (viewport_width - 80.0).max(200.0);
                        let available_h = (viewport_height - 140.0).max(200.0);

                        let media_widget: Option<Element<'a, ArchiveMessage>> = if is_video {
                            let (t_w, t_h) = calculate_thumbnail_size(record.op_media_w, record.op_media_h, record.op_media_w, record.op_media_h, 150.0);
                            let thumb_path = resolve_thumbnail_path(storage_dir, record);
                            let thumb_content: Element<'a, ArchiveMessage> = if let Some(path) = thumb_path {
                                image(path.to_string_lossy().to_string())
                                    .width(t_w)
                                    .height(t_h)
                                    .content_fit(ContentFit::Contain)
                                    .boxed()
                            } else {
                                container(text("▶ Video").size(12).color(p.text_muted))
                                    .width(t_w)
                                    .height(t_h)
                                    .center_x(t_w)
                                    .center_y(t_h)
                                    .boxed()
                            };

                            let thumb_btn = button(thumb_content)
                                .on_press(ArchiveMessage::ToggleExpandMedia(thread_no))
                                .padding(0)
                                .style(|_theme, _status| iced::widget::button::Style {
                                    background: None,
                                    border: iced::Border::default(),
                                    ..Default::default()
                                });

                            let video_tag = container(
                                text(if post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".mp4")).unwrap_or(false) {
                                    "▶ MP4"
                                } else {
                                    "▶ WEBM"
                                })
                                .size(11)
                                .color(p.text_primary),
                            )
                            .padding([2, 6])
                            .style(move |_theme| iced::widget::container::Style {
                                background: Some(p.accent.into()),
                                border: iced::Border {
                                    radius: 3.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            });

                            Some(column![thumb_btn, video_tag].spacing(4).boxed())
                        } else if is_expanded {
                            let (img_w, img_h) = calculate_expanded_image_size(record.op_media_w, record.op_media_h, available_w, available_h);
                            let media_path = resolve_original_or_thumb_path(storage_dir, record);

                            if is_gif {
                                if let Some(anim) = media_path.as_ref().and_then(|p| gif_cache.get(p)) {
                                    let handle = anim.frame_at(elapsed);
                                    let gif_img = image(handle.clone())
                                        .width(img_w)
                                        .height(img_h)
                                        .content_fit(ContentFit::Contain);

                                    Some(button(gif_img)
                                        .on_press(ArchiveMessage::ToggleExpandMedia(thread_no))
                                        .padding(0)
                                        .style(|_theme, _status| iced::widget::button::Style::default())
                                        .boxed())
                                } else if let Some(path) = media_path {
                                    let full_img = image(path.to_string_lossy().to_string())
                                        .width(img_w)
                                        .height(img_h)
                                        .content_fit(ContentFit::Contain);

                                    Some(button(full_img)
                                        .on_press(ArchiveMessage::ToggleExpandMedia(thread_no))
                                        .padding(0)
                                        .style(|_theme, _status| iced::widget::button::Style::default())
                                        .boxed())
                                } else {
                                    None
                                }
                            } else if let Some(path) = media_path {
                                let full_img = image(path.to_string_lossy().to_string())
                                    .width(img_w)
                                    .height(img_h)
                                    .content_fit(ContentFit::Contain);

                                Some(button(full_img)
                                    .on_press(ArchiveMessage::ToggleExpandMedia(thread_no))
                                    .padding(0)
                                    .style(|_theme, _status| iced::widget::button::Style::default())
                                    .boxed())
                            } else {
                                None
                            }
                        } else {
                            let thumb_path = resolve_thumbnail_path(storage_dir, record);
                            if let Some(path) = thumb_path {
                                let (t_w, t_h) = calculate_thumbnail_size(None, None, record.op_media_w, record.op_media_h, 150.0);
                                let img = image(path.to_string_lossy().to_string())
                                    .width(t_w)
                                    .height(t_h)
                                    .content_fit(ContentFit::Contain);

                                let thumb_btn = button(img)
                                    .on_press(ArchiveMessage::ToggleExpandMedia(thread_no))
                                    .padding(0)
                                    .style(|_theme, _status| iced::widget::button::Style {
                                        background: None,
                                        border: iced::Border::default(),
                                        ..Default::default()
                                    });

                                Some(thumb_btn.boxed())
                            } else {
                                None
                            }
                        };

                        // Card Body: Subject, Comment & Footer Stats
                        let mut body_content: Column<Element<'a, ArchiveMessage>> = column![].spacing(6).width(Length::Fill);

                        if let Some(ref sub) = record.subject {
                            body_content = body_content.push(
                                text(sub.clone()).size(s_title).color(p.accent).boxed(),
                            );
                        }

                        if let Some(ref com) = record.comment {
                            let op_path = vec![thread_no];
                            let is_comment_expanded = ctx.tab_state.is_comment_expanded(thread_no);
                            body_content = body_content.push(
                                render_collapsible_op_comment(
                                    ctx,
                                    com,
                                    &op_path,
                                    thread_no,
                                    13.0,
                                    is_comment_expanded,
                                    ArchiveMessage::ToggleExpandComment(thread_no),
                                    |path, t_no, action| ArchiveMessage::CommentAction {
                                        path,
                                        thread_no: t_no,
                                        action,
                                    },
                                ),
                            );
                        }

                        // Bottom Metadata Row
                        let replies_stat = text(format!("💬 {} replies", record.replies_count))
                            .size(s_meta)
                            .color(p.text_muted);
                        let images_stat = text(format!("🖼 {} images", record.images_count))
                            .size(s_meta)
                            .color(p.text_muted);
                        let folder_stat = text(format!("📁 {}", record.folder_path))
                            .size(s_meta)
                            .color(p.text_muted);
                        let bumped_stat = text(format!("Last bumped: {}", format_unix_timestamp(record.last_modified)))
                            .size(s_meta)
                            .color(p.text_muted);

                        let meta_row: Row<Element<'a, ArchiveMessage>> = row![
                            replies_stat.boxed(),
                            images_stat.boxed(),
                            folder_stat.boxed(),
                            Space::new().width(Length::Fill).boxed(),
                            bumped_stat.boxed(),
                        ]
                        .spacing(12)
                        .align_y(Alignment::Center);

                        body_content = body_content.push(meta_row.boxed());

                        // Card Layout: Media + Body
                        let card_layout: Element<'_, ArchiveMessage> = if is_expanded {
                            if let Some(m) = media_widget {
                                column![header_row.boxed(), m, body_content.boxed()].spacing(8).boxed()
                            } else {
                                column![header_row.boxed(), body_content.boxed()].spacing(8).boxed()
                            }
                        } else {
                            let mut side_row: Row<Element<'a, ArchiveMessage>> = row![].spacing(12).width(Length::Fill);
                            if let Some(m) = media_widget {
                                side_row = side_row.push(m);
                            }
                            side_row = side_row.push(body_content.boxed());
                            column![header_row.boxed(), side_row.boxed()].spacing(8).boxed()
                        };

                        let bg_color = if visible_idx % 2 == 0 { p.bg_card } else { p.bg_card_alt };
                        let border_color = if is_matched {
                            p.match_highlight
                        } else if is_focused {
                            p.accent
                        } else {
                            p.border_color
                        };
                        let border_width = if is_matched || is_focused { 2.0 } else { 1.0 };

                        let card_container = container(card_layout)
                            .id(archive_thread_card_id(thread_no))
                            .padding(10)
                            .width(Length::Fill)
                            .style(move |_theme| iced::widget::container::Style {
                                background: Some(bg_color.into()),
                                border: iced::Border {
                                    color: border_color,
                                    width: border_width,
                                    radius: 6.0.into(),
                                },
                                ..Default::default()
                            });

                        let interactive_card = mouse_area(card_container)
                            .on_press(ArchiveMessage::ThreadFocused(orig_idx))
                            .on_middle_press(ArchiveMessage::OpenThreadBackground {
                                board_code: board_code.clone(),
                                thread_no,
                                title: open_title,
                            });

                        thread_list = thread_list.push(interactive_card.boxed());
                    }
                }
            }
        }

        let scroller = scrollable(thread_list)
            .id(iced::widget::Id::new(ARCHIVE_SCROLLABLE_ID))
            .auto_scroll(true)
            .width(Length::Fill)
            .height(Length::Fill)
            .on_scroll(|s| ArchiveMessage::Scrolled(s.viewport));

        let page = crate::gui::components::page_layout::PageLayout::view(
            toolbar_container,
            scroller.boxed(),
            palette,
        );

        let mut layers: Vec<Element<'a, ArchiveMessage>> = vec![page];

        if is_board_picker_open {
            let mut options_col = column![].spacing(2);
            for (idx, opt) in board_options.iter().enumerate() {
                let is_focused = idx == board_picker_focused_idx;
                let is_selected = opt == &selected_board_display;
                let opt_btn = button(
                    row![
                        text(if is_selected { "✓ " } else { "  " }).size(12).color(p.accent),
                        text(opt.clone()).size(12).color(if is_focused {
                            p.accent
                        } else if is_selected {
                            p.text_primary
                        } else {
                            p.text_secondary
                        }),
                    ]
                    .align_y(Alignment::Center),
                )
                .padding([6, 10])
                .width(Length::Fill)
                .style(move |_theme, status| iced::widget::button::Style {
                    background: if is_focused || matches!(status, iced::widget::button::Status::Hovered) {
                        Some(p.bg_card_alt.into())
                    } else {
                        Some(p.bg_card.into())
                    },
                    border: iced::Border {
                        color: if is_focused { p.accent } else { iced::Color::TRANSPARENT },
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                })
                .on_press(ArchiveMessage::BoardSelected(opt.clone()));

                options_col = options_col.push(opt_btn.boxed());
            }

            let dropdown_card = container(options_col)
                .padding(4)
                .width(Length::Fixed(160.0))
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_card.into()),
                    border: iced::Border {
                        color: p.accent,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    shadow: iced::Shadow {
                        color: iced::Color { a: 0.45, ..iced::Color::BLACK },
                        offset: iced::Vector::new(0.0, 4.0),
                        blur_radius: 10.0,
                    },
                    ..Default::default()
                });

            let backdrop = mouse_area(
                container(Space::new().width(Length::Fill).height(Length::Fill))
                    .style(|_theme| iced::widget::container::Style::default()),
            )
            .on_press(ArchiveMessage::CloseBoardPicker);

            let floating_dropdown = container(
                column![
                    Space::new().height(Length::Fixed(44.0)),
                    row![
                        Space::new().width(Length::Fixed(190.0)),
                        dropdown_card,
                    ],
                ]
            )
            .width(Length::Fill)
            .height(Length::Fill);

            layers.push(backdrop.boxed());
            layers.push(floating_dropdown.boxed());
        }

        iced::widget::Stack::with_children(layers).boxed()
    }
}

fn resolve_thumbnail_path(storage_dir: &Path, record: &ArchivedThreadRecord) -> Option<PathBuf> {
    let folder = storage_dir.join(&record.folder_path);
    if let Some(tim) = record.op_media_tim {
        let t1 = folder.join("thumbnails").join(format!("{}s.jpg", tim));
        if t1.exists() {
            return Some(t1);
        }
        let t2 = folder.join("thumbnails").join(format!("{}.jpg", tim));
        if t2.exists() {
            return Some(t2);
        }
        let t3 = folder.join("thumbnails").join(format!("{}s.png", tim));
        if t3.exists() {
            return Some(t3);
        }
        if let Some(ref ext) = record.op_media_ext {
            let m = folder.join(format!("{}{}", tim, ext));
            if m.exists() && (ext == ".jpg" || ext == ".png" || ext == ".gif") {
                return Some(m);
            }
        }
    }
    None
}

fn resolve_original_or_thumb_path(storage_dir: &Path, record: &ArchivedThreadRecord) -> Option<PathBuf> {
    let folder = storage_dir.join(&record.folder_path);
    if let (Some(tim), Some(ext)) = (record.op_media_tim, &record.op_media_ext) {
        let orig = folder.join(format!("{}{}", tim, ext));
        if ArchiveStore::is_real_media_file(&orig) {
            return Some(orig);
        }
    }
    resolve_thumbnail_path(storage_dir, record)
}

fn format_unix_timestamp(ts: u64) -> String {
    if let Some(dt) = std::time::UNIX_EPOCH.checked_add(Duration::from_secs(ts)) {
        httpdate::fmt_http_date(dt)
    } else {
        ts.to_string()
    }
}
