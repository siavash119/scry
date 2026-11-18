use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use bough_core::{
    VIRTUAL_STREAM_THRESHOLD, VirtualStream, clamp_stream_item_key, is_within_geometry_lookahead,
};
use bough_iced::{
    BOTTOM_SPACER_KEY, CardMediaSpec, HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, KeyedVirtualColumn,
    MIDDLE_SPACER_KEY, PLACEHOLDER_KEY, PageLayout, TOP_SPACER_KEY, Toolbar, UniversalCardSpec,
    compute_stream_geometry_key, compute_universal_card_geometry, measure_exact_text_size,
    toolbar_button, toolbar_button_style, toolbar_toggle_button_style,
};
use iced::widget::{Row, Space, button, column, container, mouse_area, row, scrollable, text};
use iced::{Alignment, Element, Length, Widget};

use crate::gui::components::ViewContext;
use crate::gui::components::post_card::{
    PostCard, PostMediaLayoutConfig, build_thread_post_media_with_zoom, configure_post_card_media,
};
use crate::gui::components::rich_comment::render_collapsible_op_comment;
use crate::model::db::{ArchivedThreadRecord, format_unix_timestamp};
use crate::model::session::is_archive_record_visible_with_options;
use crate::model::settings::PostCardWidthMode;

/// Deterministic collision-free item cache key (`< VIRTUAL_STREAM_SENTINEL_START`) for an archived
/// thread card inside [`KeyedVirtualColumn`] and [`bough_iced::MeasuredLayoutCache`].
pub fn archive_card_cache_key(board: &str, thread_no: u64) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    "archive".hash(&mut hasher);
    board.hash(&mut hasher);
    thread_no.hash(&mut hasher);
    clamp_stream_item_key(hasher.finish())
}

fn archive_geometry_key(
    ctx: ViewContext<'_, '_>,
    selected_board: Option<&str>,
    vstream: &VirtualStream<()>,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    "archive_view".hash(&mut hasher);
    selected_board.hash(&mut hasher);
    ctx.tab_state.archive_full_media_only().hash(&mut hasher);
    vstream.expansion_state_hash().hash(&mut hasher);
    ctx.tab_state.in_page_search_highlight.hash(&mut hasher);
    (ctx.op_comment_max_height.max(0.0).round() as u32).hash(&mut hasher);
    compute_stream_geometry_key(
        ctx.viewport_width,
        ctx.viewport_height,
        ctx.font_scale,
        ctx.post_card_width_mode,
        ctx.post_card_max_width,
        hasher.finish(),
        !vstream.expanded_media.is_empty(),
    )
}

pub const ARCHIVE_SCROLLABLE_ID: &str = "archive_scrollable";

pub fn archive_thread_card_id(thread_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("archive_thread_{}", thread_no))
}

#[derive(Debug, Clone)]
pub enum ArchiveMessage {
    OpenThread {
        board_code: String,
        thread_no: u64,
        title: String,
    },
    OpenThreadBackground {
        board_code: String,
        thread_no: u64,
        title: String,
    },
    DeleteThread {
        board_code: String,
        thread_no: u64,
    },
    FilterChanged(String),
    BoardSelected(String),
    ToggleBoardPicker,
    CloseBoardPicker,
    ToggleFullMediaOnly,
    RescanArchive,
    RebuildDatabase,
    ThreadFocused(usize),
    ToggleExpandMedia(u64),
    ToggleZoomMedia(u64),
    ToggleExpandComment(u64),
    CommentAction {
        path: Vec<u64>,
        thread_no: u64,
        action: iced::widget::text_editor::Action,
    },
    CommentBodyEvent {
        path: Vec<u64>,
        thread_no: u64,
        event: bough_iced::SelectableBodyEvent,
    },
    Scrolled(iced::widget::scrollable::Viewport),
}

pub struct ArchiveView;

impl ArchiveView {
    /// Fast $O(1)$ fallback height estimate for an unvisited archived thread card before layout.
    pub fn fast_archive_card_height_estimate(
        record: &ArchivedThreadRecord,
        font_scale: f32,
    ) -> f32 {
        let scale = font_scale.clamp(0.5, 3.0);
        let s_meta = (11.0 * scale).round();
        let mut header_items = Vec::with_capacity(6);
        header_items.push(bough_iced::HeaderItemSpec {
            label: Cow::Owned(format!("/{}/", record.board)),
            font_size: s_meta,
            horizontal_padding: 12.0,
        });
        header_items.push(bough_iced::HeaderItemSpec {
            label: Cow::Owned(format!("#{}", record.thread_no)),
            font_size: (13.0 * scale).round(),
            horizontal_padding: 0.0,
        });
        let media = if record.op_media_tim.is_some() {
            CardMediaSpec::Thumbnail {
                tn_w: None,
                tn_h: None,
                orig_w: record.op_media_w,
                orig_h: record.op_media_h,
                max_box: 150.0,
                extra_height: if record
                    .op_media_ext
                    .as_deref()
                    .is_some_and(|e| e.eq_ignore_ascii_case(".webm") || e.eq_ignore_ascii_case(".mp4"))
                {
                    24.0
                } else {
                    0.0
                },
            }
        } else {
            CardMediaSpec::None
        };
        let spec = UniversalCardSpec {
            font_scale: scale,
            is_compact: false,
            padding: 10.0.into(),
            header_items,
            right_header_items: Vec::new(),
            is_matched: false,
            sub_header_texts: Vec::new(),
            extra_header_height: 0.0,
            media,
            heading_text: record.subject.as_deref().map(Cow::Borrowed),
            wrapped_pills: None,
            body_text: record.comment.as_deref().map(Cow::Borrowed),
            body_max_collapsed_height: Some((180.0 * scale).round()),
            is_body_expanded: false,
            footer_min_width: 420.0,
            footer_height: (s_meta * 1.3).max(16.0),
            extra_children_height: 0.0,
            min_inner_width: 420.0,
        };
        let (_, _, h) = compute_universal_card_geometry(
            &spec,
            PostCardWidthMode::Expand,
            0.0,
            960.0,
            800.0,
            24.0,
            false,
        );
        h
    }

    fn measure_meta_footer_width(
        record: &ArchivedThreadRecord,
        s_meta: f32,
        exact_shaping: bool,
    ) -> f32 {
        let replies_str = format!("💬 {} replies", record.replies_count);
        let images_str = format!("🖼 {} images", record.images_count);
        let folder_str = format!("📁 {}", record.folder_path);
        let bumped_str = format!("Last bumped: {}", format_unix_timestamp(record.last_modified));
        if exact_shaping {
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
            let approx_chars =
                replies_str.len() + images_str.len() + folder_str.len() + bumped_str.len();
            (approx_chars as f32) * (s_meta * 0.56) + 48.0
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_archive_card_spec<'a>(
        orig_idx: usize,
        record: &'a ArchivedThreadRecord,
        vstream: &VirtualStream<()>,
        highlight_matches: Option<&[usize]>,
        s_meta: f32,
        font_scale: f32,
        exact_shaping: bool,
        ctx: ViewContext<'_, '_>,
    ) -> UniversalCardSpec<'a> {
        let scale = font_scale.clamp(0.5, 3.0);
        let s_body = (13.0 * scale).round();
        let thread_no = record.thread_no;
        let is_matched = highlight_matches.is_some_and(|m| m.contains(&orig_idx));
        let expansion_mode = vstream.root_media_expansion_mode(thread_no);
        let is_body_expanded = vstream.is_root_body_expanded(thread_no);
        let available_stream_w = (ctx.viewport_width - 24.0).max(240.0);
        let max_archive_outer_w = ctx.effective_max_card_width(available_stream_w);
        let max_archive_exp_h = (ctx.viewport_height - 140.0).max(200.0);
        let meta_w = Self::measure_meta_footer_width(record, s_meta, exact_shaping);

        let mut header_items = Vec::with_capacity(9);
        header_items.push(bough_iced::HeaderItemSpec {
            label: Cow::Owned(format!("/{}/", record.board)),
            font_size: s_meta,
            horizontal_padding: 12.0,
        });
        header_items.push(bough_iced::HeaderItemSpec {
            label: Cow::Owned(format!("#{}", thread_no)),
            font_size: s_body,
            horizontal_padding: 0.0,
        });
        let raw_author = record
            .author
            .as_deref()
            .filter(|a| !a.is_empty())
            .unwrap_or("Anonymous");
        header_items.push(bough_iced::HeaderItemSpec {
            label: if exact_shaping {
                Cow::Owned(crate::model::api::clean_html_comment(raw_author))
            } else {
                Cow::Borrowed(raw_author)
            },
            font_size: s_body,
            horizontal_padding: 0.0,
        });
        if let Some(trip) = record.tripcode.as_deref().filter(|t| !t.is_empty()) {
            header_items.push(bough_iced::HeaderItemSpec {
                label: Cow::Borrowed(trip),
                font_size: s_body,
                horizontal_padding: 0.0,
            });
        }
        header_items.push(bough_iced::HeaderItemSpec {
            label: Cow::Owned(format_unix_timestamp(record.op_time)),
            font_size: s_meta,
            horizontal_padding: 0.0,
        });
        if record.is_sticky {
            header_items.push(bough_iced::HeaderItemSpec {
                label: Cow::Borrowed("📌 Sticky"),
                font_size: s_meta,
                horizontal_padding: 0.0,
            });
        }
        if record.is_closed {
            header_items.push(bough_iced::HeaderItemSpec {
                label: Cow::Borrowed("🔒 Closed"),
                font_size: s_meta,
                horizontal_padding: 0.0,
            });
        }
        if record.is_dead {
            header_items.push(bough_iced::HeaderItemSpec {
                label: Cow::Borrowed("💀 Dead"),
                font_size: s_meta,
                horizontal_padding: 0.0,
            });
        }
        if record.is_fully_archived {
            header_items.push(bough_iced::HeaderItemSpec {
                label: Cow::Borrowed("💾 Full Media"),
                font_size: s_meta,
                horizontal_padding: 0.0,
            });
        }

        let right_header_items = vec![
            bough_iced::HeaderItemSpec {
                label: Cow::Borrowed("Open Thread →"),
                font_size: 12.0,
                horizontal_padding: 16.0,
            },
            bough_iced::HeaderItemSpec {
                label: Cow::Borrowed("🗑 Delete"),
                font_size: 12.0,
                horizontal_padding: 16.0,
            },
        ];

        let has_file = record.op_media_tim.is_some();
        let is_video = record.op_media_ext.as_deref().is_some_and(|e| {
            e.eq_ignore_ascii_case(".webm") || e.eq_ignore_ascii_case(".mp4")
        });
        let is_gif = record
            .op_media_ext
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case(".gif"));

        let media = if !has_file {
            CardMediaSpec::None
        } else if exact_shaping {
            let post = record.to_op_post();
            configure_post_card_media::<ArchiveMessage>(
                ctx.with_thumbnail_size(150.0),
                &record.board,
                thread_no,
                &post,
                &[thread_no],
                expansion_mode,
                None,
                None,
                None,
                PostMediaLayoutConfig {
                    max_inner_width: (max_archive_outer_w - 20.0).max(160.0),
                    max_expanded_height: max_archive_exp_h,
                    col_gap: 12.0,
                    extra_min_text_width: meta_w,
                },
            )
            .resolve_spec(ctx.media)
        } else if is_video {
            CardMediaSpec::Thumbnail {
                tn_w: None,
                tn_h: None,
                orig_w: record.op_media_w,
                orig_h: record.op_media_h,
                max_box: 150.0,
                extra_height: 24.0,
            }
        } else if expansion_mode.is_full_resolution() && !is_gif {
            CardMediaSpec::FullResImage {
                orig_w: record.op_media_w.unwrap_or(150).max(1),
                orig_h: record.op_media_h.unwrap_or(112).max(1),
                scrollbar_allowance: HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
            }
        } else if expansion_mode.is_expanded() {
            CardMediaSpec::ExpandedImage {
                orig_w: record.op_media_w.unwrap_or(150).max(1),
                orig_h: record.op_media_h.unwrap_or(112).max(1),
                max_expanded_height: max_archive_exp_h,
            }
        } else {
            CardMediaSpec::Thumbnail {
                tn_w: None,
                tn_h: None,
                orig_w: record.op_media_w,
                orig_h: record.op_media_h,
                max_box: 150.0,
                extra_height: 0.0,
            }
        };

        let heading_text = record
            .subject
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|s| {
                if exact_shaping {
                    let clean = crate::model::api::clean_html_comment(s);
                    (!clean.is_empty()).then_some(Cow::Owned(clean))
                } else {
                    Some(Cow::Borrowed(s))
                }
            });

        let body_text = record
            .comment
            .as_deref()
            .filter(|c| !c.is_empty())
            .and_then(|c| {
                if exact_shaping {
                    let clean = crate::model::api::clean_html_comment(c);
                    (!clean.is_empty()).then_some(Cow::Owned(clean))
                } else {
                    Some(Cow::Borrowed(c))
                }
            });

        let body_max_collapsed_height =
            if ctx.op_comment_max_height > 0.0 && ctx.op_comment_max_height.is_finite() {
                Some((ctx.op_comment_max_height * scale).round())
            } else {
                None
            };

        UniversalCardSpec {
            font_scale,
            is_compact: false,
            padding: 10.0.into(),
            header_items,
            right_header_items,
            is_matched,
            sub_header_texts: Vec::new(),
            extra_header_height: 0.0,
            media,
            heading_text,
            wrapped_pills: None,
            body_text,
            body_max_collapsed_height,
            is_body_expanded,
            footer_min_width: meta_w,
            footer_height: (s_meta * 1.3).max(16.0),
            extra_children_height: 0.0,
            min_inner_width: meta_w.max(420.0),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_archive_card_geometry(
        orig_idx: usize,
        record: &ArchivedThreadRecord,
        vstream: &VirtualStream<()>,
        highlight_matches: Option<&[usize]>,
        s_meta: f32,
        font_scale: f32,
        exact_shaping: bool,
        ctx: ViewContext<'_, '_>,
    ) -> (Length, f32, f32) {
        let spec = Self::build_archive_card_spec(
            orig_idx,
            record,
            vstream,
            highlight_matches,
            s_meta,
            font_scale,
            exact_shaping,
            ctx,
        );
        compute_universal_card_geometry(
            &spec,
            ctx.post_card_width_mode,
            ctx.post_card_max_width,
            ctx.viewport_width,
            ctx.viewport_height,
            24.0,
            exact_shaping,
        )
    }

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

        // 2. Thread List / Cards (virtualized + cached via Bough's VirtualStream & KeyedVirtualColumn)
        let vstream = ctx
            .tab_state
            .archive_virtual_stream(ctx.viewport_width, ctx.viewport_height);
        let geometry_key = archive_geometry_key(ctx, board_filter, &vstream);
        if let Ok(mut guard) = ctx.tab_state.measured_layout_cache.write() {
            guard.ensure_key(geometry_key);
        }
        let mut thread_list =
            KeyedVirtualColumn::new(Arc::clone(&ctx.tab_state.measured_layout_cache), geometry_key)
                .spacing(12.0)
                .padding(12.0)
                .cache_item_layouts(true);

        match threads {
            None => {
                let loading = container(
                    text("Loading local archive database...")
                        .size(14)
                        .color(p.text_muted),
                )
                .padding(24)
                .center_x(Length::Fill);
                thread_list.push(PLACEHOLDER_KEY, loading.boxed());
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

                    thread_list.push(PLACEHOLDER_KEY, empty_container.boxed());
                } else if filtered.len() <= VIRTUAL_STREAM_THRESHOLD {
                    for (visible_idx, &(orig_idx, record)) in filtered.iter().enumerate() {
                        let key = archive_card_cache_key(&record.board, record.thread_no);
                        let card = Self::view_archive_card(
                            visible_idx,
                            orig_idx,
                            record,
                            focused_idx,
                            &vstream,
                            highlight_matches,
                            s_meta,
                            font_scale,
                            geometry_key,
                            ctx,
                        );
                        thread_list.push(key, card);
                    }
                } else {
                    let focused_vis_idx = filtered
                        .binary_search_by_key(&focused_idx, |&(orig_i, _)| orig_i)
                        .ok();

                    let total_filtered = filtered.len();
                    let mut is_exact_flags = vec![false; total_filtered];
                    let mut est_heights = vec![0.0f32; total_filtered];
                    let mut missing_items: Vec<(usize, u64, bool)> = Vec::new();

                    // Snapshot cached card & estimated heights in a short read lock without cloning maps
                    if let Ok(guard) = ctx.tab_state.measured_layout_cache.read()
                        && guard.geometry_key == geometry_key
                    {
                        for (vis_i, &(_, record)) in filtered.iter().enumerate() {
                            let key = archive_card_cache_key(&record.board, record.thread_no);
                            if let Some(&exact_h) = guard.card_heights.get(&key) {
                                is_exact_flags[vis_i] = true;
                                est_heights[vis_i] = exact_h;
                                continue;
                            }
                            let near = is_within_geometry_lookahead(
                                vis_i,
                                total_filtered,
                                focused_vis_idx,
                                vstream.scroll_y,
                                vstream.content_height,
                            );
                            if !near && let Some(&approx_h) = guard.estimated_heights.get(&key) {
                                est_heights[vis_i] = approx_h;
                                continue;
                            }
                            missing_items.push((vis_i, key, near));
                        }
                    } else {
                        for (vis_i, &(_, record)) in filtered.iter().enumerate() {
                            let key = archive_card_cache_key(&record.board, record.thread_no);
                            let near = is_within_geometry_lookahead(
                                vis_i,
                                total_filtered,
                                focused_vis_idx,
                                vstream.scroll_y,
                                vstream.content_height,
                            );
                            missing_items.push((vis_i, key, near));
                        }
                    }

                    let mut newly_measured: Vec<(u64, f32, f32, bool)> =
                        Vec::with_capacity(missing_items.len());
                    for (vis_i, key, near) in missing_items {
                        let (orig_idx, record) = filtered[vis_i];
                        let (_, w, h) = Self::compute_archive_card_geometry(
                            orig_idx,
                            record,
                            &vstream,
                            highlight_matches,
                            s_meta,
                            font_scale,
                            near,
                            ctx,
                        );
                        is_exact_flags[vis_i] = near;
                        newly_measured.push((key, w, h, near));
                        est_heights[vis_i] = h;
                    }

                    let mut vplan = vstream.plan(&est_heights, focused_vis_idx);

                    // Ensure every card inside the chosen mounted slices has an exact pre-layout height
                    let mut heights_refined = false;
                    for range in [Some(vplan.first_range.clone()), vplan.second_range.clone()]
                        .into_iter()
                        .flatten()
                    {
                        for vis_i in range {
                            if is_exact_flags[vis_i] {
                                continue;
                            }
                            let (orig_idx, record) = filtered[vis_i];
                            let key = archive_card_cache_key(&record.board, record.thread_no);
                            let (_, exact_w, exact_h) = Self::compute_archive_card_geometry(
                                orig_idx,
                                record,
                                &vstream,
                                highlight_matches,
                                s_meta,
                                font_scale,
                                true,
                                ctx,
                            );
                            is_exact_flags[vis_i] = true;
                            newly_measured.push((key, exact_w, exact_h, true));
                            if (est_heights[vis_i] - exact_h).abs() >= 0.5 {
                                est_heights[vis_i] = exact_h;
                                heights_refined = true;
                            }
                        }
                    }
                    if heights_refined {
                        vplan = vstream.plan(&est_heights, focused_vis_idx);
                    }

                    if !newly_measured.is_empty()
                        && let Ok(mut guard) = ctx.tab_state.measured_layout_cache.write()
                    {
                        guard.ensure_key(geometry_key);
                        for (key, w, h, exact) in newly_measured {
                            if exact {
                                guard.card_heights.insert(key, h);
                                guard.card_widths.insert(key, w);
                            } else {
                                guard.estimated_heights.insert(key, h);
                            }
                        }
                    }

                    if vplan.top_spacer_px > 0.0 {
                        thread_list.push(
                            TOP_SPACER_KEY,
                            Space::new()
                                .width(Length::Fill)
                                .height(Length::Fixed(vplan.top_spacer_px))
                                .boxed(),
                        );
                    }
                    for vis_i in vplan.first_range {
                        let (orig_idx, record) = filtered[vis_i];
                        let key = archive_card_cache_key(&record.board, record.thread_no);
                        let card = Self::view_archive_card(
                            vis_i,
                            orig_idx,
                            record,
                            focused_idx,
                            &vstream,
                            highlight_matches,
                            s_meta,
                            font_scale,
                            geometry_key,
                            ctx,
                        );
                        thread_list.push(key, card);
                    }
                    if let Some(second_range) = vplan.second_range {
                        if vplan.middle_spacer_px > 0.0 {
                            thread_list.push(
                                MIDDLE_SPACER_KEY,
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
                                &vstream,
                                highlight_matches,
                                s_meta,
                                font_scale,
                                geometry_key,
                                ctx,
                            );
                            thread_list.push(key, card);
                        }
                    }
                    if vplan.bottom_spacer_px > 0.0 {
                        thread_list.push(
                            BOTTOM_SPACER_KEY,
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

        let page = PageLayout::view(toolbar_container, scroller.boxed(), palette);

        let mut layers: Vec<Element<'a, ArchiveMessage>> = vec![page];

        if is_board_picker_open {
            let mut options_col = column![].spacing(2);
            for (idx, opt) in board_options.iter().enumerate() {
                let is_focused = idx == board_picker_focused_idx;
                let is_selected = opt == &selected_board_display;
                let opt_btn = button(
                    row![
                        text(if is_selected { "✓ " } else { "  " })
                            .size(12)
                            .color(p.accent),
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
                    background: if is_focused
                        || matches!(status, iced::widget::button::Status::Hovered)
                    {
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
                        color: iced::Color {
                            a: 0.45,
                            ..p.bg_base
                        },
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

            let floating_dropdown = container(column![
                Space::new().height(Length::Fixed(44.0)),
                row![Space::new().width(Length::Fixed(190.0)), dropdown_card,],
            ])
            .width(Length::Fill)
            .height(Length::Fill);

            layers.push(backdrop.boxed());
            layers.push(floating_dropdown.boxed());
        }

        iced::widget::Stack::with_children(layers).boxed()
    }

    #[allow(clippy::too_many_arguments)]
    fn view_archive_card<'a>(
        visible_idx: usize,
        orig_idx: usize,
        record: &'a ArchivedThreadRecord,
        focused_idx: usize,
        vstream: &VirtualStream<()>,
        highlight_matches: Option<&[usize]>,
        s_meta: f32,
        font_scale: f32,
        geometry_key: u64,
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
            text(board_badge_label)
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
        let expansion_mode = vstream.root_media_expansion_mode(thread_no);
        let is_comment_expanded = vstream.is_root_body_expanded(thread_no);
        let available_stream_w = (ctx.viewport_width - 24.0).max(240.0);
        let max_archive_outer_w = ctx.effective_max_card_width(available_stream_w);
        let max_archive_exp_h = (ctx.viewport_height - 140.0).max(200.0);
        let mut post = record.to_op_post();

        let cached_tight_w = if ctx.post_card_width_mode == PostCardWidthMode::Tight
            && let Ok(guard) = ctx.tab_state.measured_layout_cache.read()
            && guard.geometry_key == geometry_key
        {
            guard.card_widths.get(&cache_key).copied()
        } else {
            None
        };

        let need_meta_measure = (expansion_mode.is_expanded() && !post.is_video())
            || (ctx.post_card_width_mode == PostCardWidthMode::Tight && cached_tight_w.is_none());
        let meta_row_min_w = if need_meta_measure {
            Self::measure_meta_footer_width(record, s_meta, true)
        } else {
            0.0
        };

        let (_file_info, media_widget, should_push_down, resolved_dims) =
            build_thread_post_media_with_zoom(
                ctx.with_thumbnail_size(150.0),
                &record.board,
                thread_no,
                &post,
                &[thread_no],
                expansion_mode,
                Some(ArchiveMessage::ToggleExpandMedia(thread_no)),
                Some(ArchiveMessage::ToggleZoomMedia(thread_no)),
                None,
                PostMediaLayoutConfig {
                    max_inner_width: (max_archive_outer_w - 20.0).max(160.0),
                    max_expanded_height: max_archive_exp_h,
                    col_gap: 12.0,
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
                    let (_, w, _) = Self::compute_archive_card_geometry(
                        orig_idx,
                        record,
                        vstream,
                        highlight_matches,
                        s_meta,
                        font_scale,
                        true,
                        ctx,
                    );
                    if let Ok(mut guard) = ctx.tab_state.measured_layout_cache.write() {
                        guard.ensure_key(geometry_key);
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
                |path, t_no, event| ArchiveMessage::CommentBodyEvent {
                    path,
                    thread_no: t_no,
                    event,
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
                board_code,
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
