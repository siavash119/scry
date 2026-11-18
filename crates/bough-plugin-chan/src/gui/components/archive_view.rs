use std::hash::{Hash, Hasher};
use std::sync::Arc;

use iced::widget::{button, column, container, mouse_area, row, scrollable, text, Row, Space};
use iced::{Alignment, Element, Length, Widget};

use crate::gui::components::post_card::{
    build_thread_post_media_configured, compute_fitted_expanded_image_dims,
    resolve_post_card_width, should_push_down_expanded_media, HeaderItemSpec, PostCard,
    PostCardWidthSpec, PostMediaLayoutConfig,
};
use crate::gui::components::post_stream_view::KeyedPostColumn;
use crate::gui::components::rich_comment::{
    compute_collapsible_comment_metrics, measure_exact_text_height, measure_exact_text_size,
    render_collapsible_op_comment,
};
use crate::gui::media::compute_thumbnail_pixel_dims;
use bough_iced::{
    PageLayout, Toolbar, toolbar_button, toolbar_button_style, toolbar_toggle_button_style,
};
use crate::gui::components::ViewContext;
use crate::model::db::{format_unix_timestamp, ArchivedThreadRecord};
use crate::model::session::{
    compute_virtual_stream_plan, is_archive_record_visible_with_options,
};
use crate::model::settings::PostCardWidthMode;

fn archive_card_cache_key(board: &str, thread_no: u64) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    "archive".hash(&mut hasher);
    board.hash(&mut hasher);
    thread_no.hash(&mut hasher);
    hasher.finish().min(u64::MAX - 17)
}

fn archive_geometry_key(ctx: ViewContext<'_, '_>, selected_board: Option<&str>) -> (u32, u32, bool, u64) {
    let vw = ctx.viewport_width.max(1.0).round() as u32;
    let fs = (ctx.font_scale.clamp(0.5, 3.0) * 100.0).round() as u32;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    "archive_view".hash(&mut hasher);
    selected_board.hash(&mut hasher);
    ctx.tab_state.archive_full_media_only().hash(&mut hasher);
    ctx.tab_state.expanded_media.hash(&mut hasher);
    ctx.tab_state.expanded_comments.hash(&mut hasher);
    ctx.tab_state.in_page_search_highlight.hash(&mut hasher);
    ctx.post_card_width_mode.hash(&mut hasher);
    (ctx.post_card_max_width.max(0.0).round() as u32).hash(&mut hasher);
    (ctx.op_comment_max_height.max(0.0).round() as u32).hash(&mut hasher);
    if !ctx.tab_state.expanded_media.is_empty() {
        (ctx.viewport_height.max(1.0).round() as u32).hash(&mut hasher);
    }
    (vw, fs, false, hasher.finish())
}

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
        let threads = ctx.tab_state.archive_threads();
        let all_boards = ctx.tab_state.archive_boards();
        let search_filter = &ctx.tab_state.search_filter;
        let full_media_only = ctx.tab_state.archive_full_media_only();
        let is_board_picker_open = ctx.tab_state.archive_board_picker_open();
        let board_picker_focused_idx = ctx.tab_state.archive_board_picker_idx();
        let is_scanning = ctx.tab_state.is_scanning();
        let scan_status_message = ctx.tab_state.scan_status_message();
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
            .search_for_tab(ctx.tab_id, "Filter", search_filter, ArchiveMessage::FilterChanged)
            .push_right(rescan_btn)
            .push_right(rebuild_btn);

        if let Some(status) = scan_status_message {
            toolbar = toolbar.push_pill(status);
        }

        let toolbar_container = toolbar.view();

        // 2. Thread List / Cards (virtualized + cached via KeyedPostColumn)
        let geometry_key = archive_geometry_key(ctx, board_filter);
        if let Ok(mut guard) = ctx.tab_state.measured_layout_cache.write()
            && guard.geometry_key != geometry_key
        {
            guard.geometry_key = geometry_key;
            guard.card_heights.clear();
            guard.card_widths.clear();
            guard.card_y_offsets.clear();
            guard.total_content_height = 0.0;
        }
        let mut thread_list =
            KeyedPostColumn::new(Arc::clone(&ctx.tab_state.measured_layout_cache), geometry_key)
                .spacing(12.0)
                .padding(12.0);

        match threads {
            None => {
                let loading = container(
                    text("Loading local archive database...")
                        .size(14)
                        .color(p.text_muted),
                )
                .padding(24)
                .center_x(Length::Fill);
                thread_list.push(u64::MAX - 5, loading.boxed());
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

                    thread_list.push(u64::MAX - 4, empty_container.boxed());
                } else if filtered.len() <= 80 {
                    for (visible_idx, &(orig_idx, record)) in filtered.iter().enumerate() {
                        let key = archive_card_cache_key(&record.board, record.thread_no);
                        let card = Self::view_archive_card(
                            visible_idx,
                            orig_idx,
                            record,
                            focused_idx,
                            expanded_media,
                            highlight_matches,
                            s_meta,
                            font_scale,
                            ctx,
                        );
                        thread_list.push(key, card);
                    }
                } else {
                    let focused_vis_idx = filtered
                        .binary_search_by_key(&focused_idx, |&(orig_i, _)| orig_i)
                        .ok();
                    let est_heights: Vec<f32> = filtered
                        .iter()
                        .enumerate()
                        .map(|(vis_i, &(orig_idx, record))| {
                            let near_focus = focused_vis_idx
                                .map_or(vis_i < 48, |fi| vis_i.abs_diff(fi) <= 48);
                            Self::estimate_archive_card_height(
                                orig_idx,
                                record,
                                expanded_media,
                                highlight_matches,
                                s_meta,
                                font_scale,
                                geometry_key,
                                near_focus,
                                ctx,
                            )
                        })
                        .collect();

                    let effective_scroll_y = if ctx.tab_state.content_height > 0.0
                        && ctx.tab_state.scroll_y + ctx.viewport_height + 60.0
                            >= ctx.tab_state.content_height
                    {
                        f32::MAX
                    } else {
                        ctx.tab_state.scroll_y
                    };
                    let vplan = compute_virtual_stream_plan(
                        &est_heights,
                        effective_scroll_y,
                        ctx.viewport_height,
                        focused_vis_idx,
                    );

                    // Refine any uncached cards inside the mounted virtualized slices before layout
                    let mut heights_refined = false;
                    let mut est_heights = est_heights;
                    for range in [Some(vplan.first_range.clone()), vplan.second_range.clone()]
                        .into_iter()
                        .flatten()
                    {
                        for vis_i in range {
                            let (orig_idx, record) = filtered[vis_i];
                            let exact_h = Self::estimate_archive_card_height(
                                orig_idx,
                                record,
                                expanded_media,
                                highlight_matches,
                                s_meta,
                                font_scale,
                                geometry_key,
                                true,
                                ctx,
                            );
                            if (est_heights[vis_i] - exact_h).abs() >= 0.5 {
                                est_heights[vis_i] = exact_h;
                                heights_refined = true;
                            }
                        }
                    }
                    let vplan = if heights_refined {
                        compute_virtual_stream_plan(
                            &est_heights,
                            effective_scroll_y,
                            ctx.viewport_height,
                            focused_vis_idx,
                        )
                    } else {
                        vplan
                    };

                    if vplan.top_spacer_px > 0.0 {
                        thread_list.push(
                            u64::MAX - 1,
                            Space::new()
                                .width(Length::Fill)
                                .height(Length::Fixed(vplan.top_spacer_px))
                                .boxed(),
                        );
                    }
                    for vis_i in vplan.first_range.clone() {
                        let (orig_idx, record) = filtered[vis_i];
                        let key = archive_card_cache_key(&record.board, record.thread_no);
                        let card = Self::view_archive_card(
                            vis_i,
                            orig_idx,
                            record,
                            focused_idx,
                            expanded_media,
                            highlight_matches,
                            s_meta,
                            font_scale,
                            ctx,
                        );
                        thread_list.push(key, card);
                    }
                    if let Some(second_range) = vplan.second_range {
                        if vplan.middle_spacer_px > 0.0 {
                            thread_list.push(
                                u64::MAX - 2,
                                Space::new()
                                    .width(Length::Fill)
                                    .height(Length::Fixed(vplan.middle_spacer_px))
                                    .boxed(),
                            );
                        }
                        for vis_i in second_range {
                            let (orig_idx, record) = filtered[vis_i];
                            let key = archive_card_cache_key(&record.board, record.thread_no);
                            let card = Self::view_archive_card(
                                vis_i,
                                orig_idx,
                                record,
                                focused_idx,
                                expanded_media,
                                highlight_matches,
                                s_meta,
                                font_scale,
                                ctx,
                            );
                            thread_list.push(key, card);
                        }
                    }
                    if vplan.bottom_spacer_px > 0.0 {
                        thread_list.push(
                            u64::MAX - 3,
                            Space::new()
                                .width(Length::Fill)
                                .height(Length::Fixed(vplan.bottom_spacer_px))
                                .boxed(),
                        );
                    }
                }
            }
        }

        let prev_scroll_y = ctx.tab_state.scroll_y;
        let prev_vp_h = ctx.tab_state.viewport_height;
        let prev_vp_w = ctx.tab_state.viewport_width;
        let scroller = scrollable(thread_list.into_element())
            .id(iced::widget::Id::new(ARCHIVE_SCROLLABLE_ID))
            .auto_scroll(true)
            .width(Length::Fill)
            .height(Length::Fill)
            .on_scroll(move |scroll| {
                let vp = scroll.viewport;
                let new_y = vp.absolute_offset().y;
                if scroll.origin.is_none()
                    || (prev_scroll_y - new_y).abs() >= 0.5
                    || (prev_vp_h - vp.bounds.height).abs() >= 0.5
                    || (prev_vp_w - vp.bounds.width).abs() >= 0.5
                {
                    Some(ArchiveMessage::Scrolled(vp))
                } else {
                    None
                }
            });

        let page = PageLayout::view(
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
                        color: p.accent,
                        width: if is_focused { 1.0 } else { 0.0 },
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
                        color: iced::Color { a: 0.45, ..p.bg_base },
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

    #[allow(clippy::too_many_arguments)]
    fn estimate_archive_card_height(
        orig_idx: usize,
        record: &ArchivedThreadRecord,
        expanded_media: &[Vec<u64>],
        highlight_matches: Option<&[usize]>,
        s_meta: f32,
        font_scale: f32,
        geometry_key: (u32, u32, bool, u64),
        exact_shaping: bool,
        ctx: ViewContext<'_, '_>,
    ) -> f32 {
        let cache_key = archive_card_cache_key(&record.board, record.thread_no);
        if let Ok(guard) = ctx.tab_state.measured_layout_cache.read()
            && guard.geometry_key == geometry_key
            && let Some(&h) = guard.card_heights.get(&cache_key)
        {
            return h;
        }

        let scale = font_scale.clamp(0.5, 3.0);
        let s_body = (13.0 * scale).round();
        let s_sub = (15.0 * scale).round();
        let line_h = s_body * 1.3;
        let sub_line_h = s_sub * 1.3;
        let thread_no = record.thread_no;
        let is_matched = highlight_matches.is_some_and(|m| m.contains(&orig_idx));
        let is_expanded = expanded_media.contains(&vec![thread_no]);
        let is_comment_expanded = ctx.tab_state.is_comment_expanded(thread_no);
        let available_stream_w = (ctx.viewport_width - 24.0).max(240.0);
        let max_archive_outer_w = ctx.effective_max_card_width(available_stream_w);
        let max_archive_exp_h = (ctx.viewport_height - 140.0).max(200.0);
        let post = record.to_op_post();

        let (card_outer_w, meta_row_min_w) = if exact_shaping {
            let replies_str = format!("💬 {} replies", record.replies_count);
            let images_str = format!("🖼 {} images", record.images_count);
            let folder_str = format!("📁 {}", record.folder_path);
            let bumped_str = format!("Last bumped: {}", format_unix_timestamp(record.last_modified));
            let meta_w = measure_exact_text_size(&replies_str, s_meta, f32::INFINITY)
                .width
                .ceil()
                + measure_exact_text_size(&images_str, s_meta, f32::INFINITY)
                    .width
                    .ceil()
                + measure_exact_text_size(&folder_str, s_meta, f32::INFINITY)
                    .width
                    .ceil()
                + measure_exact_text_size(&bumped_str, s_meta, f32::INFINITY)
                    .width
                    .ceil()
                + 48.0;
            let w = match ctx.post_card_width_mode {
                PostCardWidthMode::Expand => available_stream_w,
                PostCardWidthMode::Fixed => {
                    if ctx.post_card_max_width > 0.0 {
                        max_archive_outer_w
                    } else {
                        available_stream_w
                    }
                }
                PostCardWidthMode::Tight => {
                    let board_badge_label = format!("/{}/", record.board);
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
                    let clean_com_owned = record
                        .comment
                        .as_deref()
                        .map(crate::model::api::clean_html_comment);
                    let (_, tw) = resolve_post_card_width(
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
                            clean_comment: clean_com_owned.as_deref(),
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
                            min_inner_width: meta_w.max(420.0),
                            body_footer_min_width: meta_w,
                        },
                    );
                    tw
                }
            };
            (w, meta_w)
        } else {
            (max_archive_outer_w, 420.0)
        };

        let max_inner_w = (max_archive_outer_w - 20.0).max(160.0);
        let inner_w = (card_outer_w - 20.0).max(160.0);

        let is_exp_image = is_expanded && post.has_file() && !post.is_video();
        let (media_w, media_h) = if post.has_file() {
            if is_exp_image {
                let (tw, th) = match (post.w, post.h, post.tn_w, post.tn_h) {
                    (Some(w), Some(h), _, _) if w > 0 && h > 0 => (w, h),
                    (_, _, Some(tw), Some(th)) if tw > 0 && th > 0 => (tw, th),
                    _ => (150, 112),
                };
                compute_fitted_expanded_image_dims(tw, th, max_inner_w, max_archive_exp_h)
            } else {
                let (tw, th) =
                    compute_thumbnail_pixel_dims(post.tn_w, post.tn_h, post.w, post.h, 150.0);
                (tw, th + if post.is_video() { 22.3 } else { 0.0 })
            }
        } else {
            (0.0, 0.0)
        };

        let push_down = is_exp_image
            && should_push_down_expanded_media(max_inner_w, media_w, 8.0, scale, meta_row_min_w);
        let right_col_w = if post.has_file() && !push_down {
            (inner_w - media_w - 8.0).max(40.0)
        } else {
            inner_w
        };

        let mut right_items = 0usize;
        let mut right_h = 0.0f32;
        if let Some(sub) = post.clean_sub()
            && !sub.is_empty()
        {
            let h = if exact_shaping {
                measure_exact_text_height(&sub, s_sub, right_col_w).max(sub_line_h)
            } else {
                sub_line_h
            };
            right_h += h;
            right_items += 1;
        }
        if let Some(ref raw_com) = record.comment
            && !raw_com.is_empty()
        {
            let full_com_h = if exact_shaping {
                let clean = crate::model::api::clean_html_comment(raw_com);
                if clean.is_empty() {
                    line_h
                } else {
                    measure_exact_text_height(&clean, s_body, right_col_w).max(line_h) + 2.0
                }
            } else {
                let approx_lines = (raw_com.len().div_ceil(70)).clamp(1, 8) as f32;
                approx_lines * line_h + 2.0
            };
            let max_op_h = if ctx.op_comment_max_height > 0.0 && ctx.op_comment_max_height.is_finite() {
                (ctx.op_comment_max_height * scale).round()
            } else {
                f32::INFINITY
            };
            let btn_h = (11.0 * scale).round() * 1.3 + 8.0;
            let (_, _, total_com_h) = compute_collapsible_comment_metrics(
                full_com_h,
                btn_h,
                max_op_h,
                4.0,
                is_comment_expanded,
            );
            right_h += total_com_h;
            right_items += 1;
        }
        // Bottom metadata footer row (`meta_row`)
        right_h += (s_meta * 1.3).max(16.0);
        right_items += 1;
        if right_items > 1 {
            right_h += ((right_items - 1) as f32) * 4.0;
        }

        let body_h = if post.has_file() {
            if push_down {
                media_h + 6.0 + right_h
            } else {
                media_h.max(right_h)
            }
        } else {
            right_h
        };

        // Top header row (buttons with [4, 8] padding -> ~24.0px) + 6.0 spacing + body_h + 20.0 outer padding
        let est_total_h = 20.0 + 24.0 + 6.0 + body_h;

        if exact_shaping && let Ok(mut guard) = ctx.tab_state.measured_layout_cache.write() {
            if guard.geometry_key != geometry_key {
                guard.geometry_key = geometry_key;
                guard.card_heights.clear();
                guard.card_widths.clear();
                guard.card_y_offsets.clear();
                guard.total_content_height = 0.0;
            }
            guard.card_heights.insert(cache_key, est_total_h);
            guard.card_widths.insert(cache_key, card_outer_w);
        }

        est_total_h
    }

    #[allow(clippy::too_many_arguments)]
    fn view_archive_card<'a>(
        visible_idx: usize,
        orig_idx: usize,
        record: &'a ArchivedThreadRecord,
        focused_idx: usize,
        expanded_media: &[Vec<u64>],
        highlight_matches: Option<&[usize]>,
        s_meta: f32,
        font_scale: f32,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, ArchiveMessage> {
        let palette = ctx.palette;
        let p = *palette;
        let is_focused = orig_idx == focused_idx;
        let is_matched = highlight_matches.is_some_and(|m| m.contains(&orig_idx));
        let thread_no = record.thread_no;
        let board_code = record.board.clone();
        let cache_key = archive_card_cache_key(&record.board, thread_no);

        let raw_title = record
            .subject
            .as_deref()
            .or(record.comment.as_deref())
            .unwrap_or("Thread");
        let single_line_title = raw_title
            .replace("\r\n", " ")
            .replace(['\n', '\r'], " ");
        let clean_title = single_line_title
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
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

        let open_btn = mouse_area(
            button(
                text("Open Thread →")
                    .size(12)
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .padding([4, 8])
            .style(move |_theme, status| {
                let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                iced::widget::button::Style {
                    background: Some(if is_hovered { p.bg_card_hover } else { p.bg_input }.into()),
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

        let replies_str = format!("💬 {} replies", record.replies_count);
        let images_str = format!("🖼 {} images", record.images_count);
        let folder_str = format!("📁 {}", record.folder_path);
        let bumped_str = format!("Last bumped: {}", format_unix_timestamp(record.last_modified));

        let op_path = vec![thread_no];
        let is_comment_expanded = ctx.tab_state.is_comment_expanded(thread_no);
        let available_stream_w = (ctx.viewport_width - 24.0).max(240.0);
        let max_archive_outer_w = ctx.effective_max_card_width(available_stream_w);
        let max_archive_exp_h = (ctx.viewport_height - 140.0).max(200.0);
        let is_expanded = expanded_media.contains(&vec![thread_no]);
        let mut post = record.to_op_post();

        let cached_tight_w = if ctx.post_card_width_mode == PostCardWidthMode::Tight
            && let Ok(guard) = ctx.tab_state.measured_layout_cache.read()
        {
            guard.card_widths.get(&cache_key).copied()
        } else {
            None
        };

        let need_meta_measure = (is_expanded && !post.is_video())
            || (ctx.post_card_width_mode == PostCardWidthMode::Tight && cached_tight_w.is_none());
        let meta_row_min_w = if need_meta_measure {
            measure_exact_text_size(&replies_str, s_meta, f32::INFINITY)
                .width
                .ceil()
                + measure_exact_text_size(&images_str, s_meta, f32::INFINITY)
                    .width
                    .ceil()
                + measure_exact_text_size(&folder_str, s_meta, f32::INFINITY)
                    .width
                    .ceil()
                + measure_exact_text_size(&bumped_str, s_meta, f32::INFINITY)
                    .width
                    .ceil()
                + 48.0
        } else {
            0.0
        };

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

        let card_len = match ctx.post_card_width_mode {
            PostCardWidthMode::Expand => Length::Fill,
            PostCardWidthMode::Fixed => {
                if ctx.post_card_max_width > 0.0 {
                    Length::Fixed(max_archive_outer_w)
                } else {
                    Length::Fill
                }
            }
            PostCardWidthMode::Tight => {
                let tight_w = if let Some(w) = cached_tight_w {
                    w
                } else {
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
                    let clean_com_owned = record
                        .comment
                        .as_deref()
                        .map(crate::model::api::clean_html_comment);
                    let (_, w) = resolve_post_card_width(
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
                            clean_comment: clean_com_owned.as_deref(),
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
                    if let Ok(mut guard) = ctx.tab_state.measured_layout_cache.write() {
                        guard.card_widths.insert(cache_key, w);
                    }
                    w
                };
                Length::Fixed(tight_w)
            }
        };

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

        let replies_stat = text(replies_str).size(s_meta).color(p.text_muted);
        let images_stat = text(images_str).size(s_meta).color(p.text_muted);
        let folder_stat = text(folder_str).size(s_meta).color(p.text_muted);
        let bumped_stat = text(bumped_str).size(s_meta).color(p.text_muted);

        let meta_row: Row<Element<'a, ArchiveMessage>> = row![
            replies_stat.boxed(),
            images_stat.boxed(),
            folder_stat.boxed(),
            Space::new().width(Length::Fill).boxed(),
            bumped_stat.boxed(),
        ]
        .spacing(12)
        .align_y(Alignment::Center);

        let mut card = PostCard::new(&post, visible_idx, palette)
            .flag_from_ctx(ctx)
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

        card.view()
    }
}
