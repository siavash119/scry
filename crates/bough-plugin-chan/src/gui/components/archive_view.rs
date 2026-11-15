use iced::widget::{button, column, container, mouse_area, row, scrollable, text, Row, Space};
use iced::{Alignment, Element, Length, Widget};

use crate::gui::components::post_card::{
    build_thread_post_media_configured, resolve_post_card_width, HeaderItemSpec, PostCard,
    PostCardWidthSpec, PostMediaLayoutConfig,
};
use crate::gui::components::rich_comment::{
    measure_exact_text_size, render_collapsible_op_comment,
};
use crate::gui::components::toolbar::{
    toolbar_button, toolbar_button_style, toolbar_toggle_button_style, Toolbar,
};
use crate::gui::components::ViewContext;
use crate::model::db::{format_unix_timestamp, ArchivedThreadRecord};
use crate::model::session::is_archive_record_visible_with_options;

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
                        is_archive_record_visible_with_options(r, search_filter, full_media_only)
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
                        is_archive_record_visible_with_options(r, search_filter, full_media_only)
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

                        let board_badge_label = format!("/{}/", board_code);
                        let board_badge = container(
                            text(board_badge_label.clone())
                                .size(s_meta)
                                .wrapping(iced::widget::text::Wrapping::None)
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
                        let delete_btn = button(
                            text("🗑 Delete")
                                .size(12)
                                .wrapping(iced::widget::text::Wrapping::None),
                        )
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

                        // Bottom Metadata Row
                        let replies_str = format!("💬 {} replies", record.replies_count);
                        let images_str = format!("🖼 {} images", record.images_count);
                        let folder_str = format!("📁 {}", record.folder_path);
                        let bumped_str = format!(
                            "Last bumped: {}",
                            format_unix_timestamp(record.last_modified)
                        );
                        let meta_row_min_w = measure_exact_text_size(&replies_str, s_meta, f32::INFINITY).width.ceil()
                            + measure_exact_text_size(&images_str, s_meta, f32::INFINITY).width.ceil()
                            + measure_exact_text_size(&folder_str, s_meta, f32::INFINITY).width.ceil()
                            + measure_exact_text_size(&bumped_str, s_meta, f32::INFINITY).width.ceil()
                            + 48.0;

                        let op_path = vec![thread_no];
                        let is_comment_expanded = ctx.tab_state.is_comment_expanded(thread_no);
                        let available_stream_w = (ctx.viewport_width - 24.0).max(240.0);
                        let max_archive_outer_w = ctx.effective_max_card_width(available_stream_w);
                        let max_archive_exp_h = (ctx.viewport_height - 140.0).max(200.0);

                        // Thumbnail / Media Element via unified post_card builder
                        let is_expanded = expanded_media.contains(&vec![thread_no]);
                        let mut post = record.to_op_post();
                        let (_file_info, media_widget, should_push_down, resolved_dims) =
                            build_thread_post_media_configured(
                                ctx.with_thumbnail_size(150.0),
                                &record.board,
                                thread_no,
                                &post,
                                &[thread_no],
                                ArchiveMessage::ToggleExpandMedia(thread_no),
                                None,
                                PostMediaLayoutConfig {
                                    max_inner_width: (max_archive_outer_w - 20.0).max(160.0),
                                    max_expanded_height: max_archive_exp_h,
                                    col_gap: 8.0,
                                    extra_min_text_width: meta_row_min_w,
                                },
                            );
                        if (post.w.is_none() || post.h.is_none())
                            && let Some((rw, rh)) = resolved_dims
                        {
                            post.w = Some(rw);
                            post.h = Some(rh);
                        }
                        let leading_items = [HeaderItemSpec {
                            label: &board_badge_label,
                            font_size: s_meta,
                            horizontal_padding: 12.0,
                        }];
                        let mut trailing_items = Vec::new();
                        if record.is_sticky {
                            trailing_items.push(HeaderItemSpec {
                                label: "📌 Sticky",
                                font_size: s_meta,
                                horizontal_padding: 0.0,
                            });
                        }
                        if record.is_closed {
                            trailing_items.push(HeaderItemSpec {
                                label: "🔒 Closed",
                                font_size: s_meta,
                                horizontal_padding: 0.0,
                            });
                        }
                        if record.is_dead {
                            trailing_items.push(HeaderItemSpec {
                                label: "💀 Dead",
                                font_size: s_meta,
                                horizontal_padding: 0.0,
                            });
                        }
                        if record.is_fully_archived {
                            trailing_items.push(HeaderItemSpec {
                                label: "💾 Full Media",
                                font_size: s_meta,
                                horizontal_padding: 0.0,
                            });
                        }
                        let right_items = [
                            HeaderItemSpec {
                                label: "Open Thread →",
                                font_size: 12.0,
                                horizontal_padding: 16.0,
                            },
                            HeaderItemSpec {
                                label: "🗑 Delete",
                                font_size: 12.0,
                                horizontal_padding: 16.0,
                            },
                        ];
                        let (card_len, _) = resolve_post_card_width(
                            ctx,
                            available_stream_w,
                            &PostCardWidthSpec {
                                post: &post,
                                font_scale,
                                is_compact: false,
                                horizontal_padding: 20.0,
                                max_outer_width: max_archive_outer_w,
                                max_stream_width: available_stream_w,
                                max_expanded_height: max_archive_exp_h,
                                max_thumb_box: 150.0,
                                is_expanded_media: is_expanded,
                                show_file_info: false,
                                replies_count: 0,
                                clean_comment: None,
                                number_prefix: "#",
                                has_number_button: false,
                                has_select_button: false,
                                has_delete_button: false,
                                is_you: false,
                                quotes_you: false,
                                is_matched,
                                show_op_badge: false,
                                show_sticky_badge: false,
                                show_deleted_badge: false,
                                leading_header_items: &leading_items,
                                trailing_header_items: &trailing_items,
                                right_header_items: &right_items,
                                min_inner_width: meta_row_min_w.max(420.0),
                                body_footer_min_width: meta_row_min_w,
                            },
                        );

                        let comment_element = record.comment.as_ref().map(|com| {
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
                            )
                        });

                        let replies_stat = text(replies_str)
                            .size(s_meta)
                            .color(p.text_muted);
                        let images_stat = text(images_str)
                            .size(s_meta)
                            .color(p.text_muted);
                        let folder_stat = text(folder_str)
                            .size(s_meta)
                            .color(p.text_muted);
                        let bumped_stat = text(bumped_str)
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

                        let mut card = PostCard::new(&post, ctx.storage_dir, visible_idx, palette)
                            .id(archive_thread_card_id(thread_no))
                            .card_width(card_len)
                            .focused(is_focused)
                            .matched(is_matched)
                            .font_scale(font_scale)
                            .number_color(p.accent)
                            .subject_color(p.accent)
                            .padding(10.0)
                            .push_leading_header(board_badge)
                            .push_right_header(open_btn)
                            .push_right_header(delete_btn)
                            .media(media_widget, should_push_down)
                            .comment(comment_element)
                            .body_footer(meta_row)
                            .on_press(ArchiveMessage::ThreadFocused(orig_idx))
                            .on_middle_press(ArchiveMessage::OpenThreadBackground {
                                board_code: board_code.clone(),
                                thread_no,
                                title: open_title,
                            });

                        if record.is_sticky {
                            card = card.push_trailing_header(
                                text("📌 Sticky")
                                    .size(s_meta)
                                    .wrapping(iced::widget::text::Wrapping::None)
                                    .color(p.accent_green),
                            );
                        }
                        if record.is_closed {
                            card = card.push_trailing_header(
                                text("🔒 Closed")
                                    .size(s_meta)
                                    .wrapping(iced::widget::text::Wrapping::None)
                                    .color(p.accent_orange),
                            );
                        }
                        if record.is_dead {
                            card = card.push_trailing_header(
                                text("💀 Dead")
                                    .size(s_meta)
                                    .wrapping(iced::widget::text::Wrapping::None)
                                    .color(p.danger),
                            );
                        }
                        if record.is_fully_archived {
                            card = card.push_trailing_header(
                                text("💾 Full Media")
                                    .size(s_meta)
                                    .wrapping(iced::widget::text::Wrapping::None)
                                    .color(p.accent_green),
                            );
                        }

                        thread_list = thread_list.push(card.view());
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
