use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use scry_iced::{
    CardMediaSpec, HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, KeyedVirtualColumn, PLACEHOLDER_KEY,
    PageLayout, StreamScrollFilter, Toolbar, UniversalCardSpec, ViewEvent, VirtualSliceMountSpec,
    compute_stream_geometry_key, compute_universal_card_geometry, measure_exact_text_size,
    mount_virtual_stream_slice, should_emit_stream_scroll, toolbar_button, toolbar_button_style,
    toolbar_toggle_button_style,
};
use iced::widget::{Row, Space, button, column, container, mouse_area, row, scrollable, text};
use iced::{Alignment, Element, Length, Widget};

pub use crate::core::ArchiveMessage;
pub use crate::core::geometry::{archive_card_cache_key, archive_card_cache_key_for_site};
use crate::gui::components::ViewContext;
use crate::gui::components::post_card::{
    PostCard, PostMediaLayoutConfig, PostMediaRequest, build_thread_post_media_with_zoom,
    configure_post_card_media,
};
use crate::gui::components::rich_comment::render_collapsible_op_comment;
use crate::gui::iced_view::{ChanIcedEvent, ChanViewMessage, archive_event};
use crate::model::db::{ArchivedThreadRecord, format_unix_timestamp};
use crate::model::session::is_archive_record_visible_with_options;
use crate::model::settings::PostCardWidthMode;

fn archive_geometry_key(
    ctx: ViewContext<'_, '_>,
    selected_site: Option<&str>,
    selected_board: Option<&str>,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    "archive_view".hash(&mut hasher);
    selected_site.hash(&mut hasher);
    selected_board.hash(&mut hasher);
    ctx.tab_state.archive_full_media_only().hash(&mut hasher);
    ctx.tab_state.revisions().layout_epoch.hash(&mut hasher);
    ctx.tab_state.in_page_search_highlight().hash(&mut hasher);
    if ctx.tab_state.in_page_search_highlight() {
        ctx.tab_state.in_page_search_query().trim().hash(&mut hasher);
    }
    (ctx.op_comment_max_height.max(0.0).round() as u32).hash(&mut hasher);
    compute_stream_geometry_key(
        ctx.viewport_width,
        ctx.viewport_height,
        ctx.font_scale,
        ctx.post_card_width_mode,
        ctx.post_card_max_width,
        hasher.finish(),
        !ctx.tab_state.is_media_expansion_empty(),
    )
}

pub const ARCHIVE_SCROLLABLE_ID: &str = "archive_scrollable";

pub fn archive_thread_card_id(thread_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("archive_thread_{}", thread_no))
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
        header_items.push(scry_iced::HeaderItemSpec {
            label: Cow::Owned(format!("/{}/", record.board)),
            font_size: s_meta,
            horizontal_padding: 12.0,
        });
        header_items.push(scry_iced::HeaderItemSpec {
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
            media_items: UniversalCardSpec::media_items_from_single(media),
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

    fn build_archive_card_spec<'a>(
        orig_idx: usize,
        record: &'a ArchivedThreadRecord,
        exact_shaping: bool,
        ctx: ViewContext<'_, '_>,
    ) -> UniversalCardSpec<'a> {
        let font_scale = ctx.font_scale;
        let scale = font_scale.clamp(0.5, 3.0);
        let s_meta = (11.0 * scale).round();
        let s_body = (13.0 * scale).round();
        let thread_no = record.thread_no;
        let is_matched = ctx.highlight_matches.is_some_and(|m| m.contains(&orig_idx));
        let vstream = ctx.tab_state.stream();
        let expansion_mode = vstream.root_media_expansion_mode(thread_no);
        let is_body_expanded = vstream.is_root_body_expanded(thread_no);
        let available_stream_w = (ctx.viewport_width - 24.0).max(240.0);
        let max_archive_outer_w = ctx.effective_max_card_width(available_stream_w);
        let max_archive_exp_h = (ctx.viewport_height - 140.0).max(200.0);
        let meta_w = Self::measure_meta_footer_width(record, s_meta, exact_shaping);

        let mut header_items = Vec::with_capacity(9);
        let rec_site = record.effective_site();
        let default_site = ctx.repo.site().id.as_str();
        let pill_label = if rec_site != default_site {
            format!("{rec_site}:/{}/", record.board)
        } else {
            format!("/{}/", record.board)
        };
        header_items.push(scry_iced::HeaderItemSpec {
            label: Cow::Owned(pill_label),
            font_size: s_meta,
            horizontal_padding: 12.0,
        });
        header_items.push(scry_iced::HeaderItemSpec {
            label: Cow::Owned(format!("#{}", thread_no)),
            font_size: s_body,
            horizontal_padding: 0.0,
        });
        let raw_author = record
            .author
            .as_deref()
            .filter(|a| !a.is_empty())
            .unwrap_or("Anonymous");
        header_items.push(scry_iced::HeaderItemSpec {
            label: if exact_shaping {
                Cow::Owned(crate::model::api::clean_html_comment(raw_author))
            } else {
                Cow::Borrowed(raw_author)
            },
            font_size: s_body,
            horizontal_padding: 0.0,
        });
        if let Some(trip) = record.tripcode.as_deref().filter(|t| !t.is_empty()) {
            header_items.push(scry_iced::HeaderItemSpec {
                label: Cow::Borrowed(trip),
                font_size: s_body,
                horizontal_padding: 0.0,
            });
        }
        header_items.push(scry_iced::HeaderItemSpec {
            label: Cow::Owned(format_unix_timestamp(record.op_time)),
            font_size: s_meta,
            horizontal_padding: 0.0,
        });
        if record.is_sticky {
            header_items.push(scry_iced::HeaderItemSpec {
                label: Cow::Borrowed("📌 Sticky"),
                font_size: s_meta,
                horizontal_padding: 0.0,
            });
        }
        if record.is_closed {
            header_items.push(scry_iced::HeaderItemSpec {
                label: Cow::Borrowed("🔒 Closed"),
                font_size: s_meta,
                horizontal_padding: 0.0,
            });
        }
        if record.is_dead {
            header_items.push(scry_iced::HeaderItemSpec {
                label: Cow::Borrowed("💀 Dead"),
                font_size: s_meta,
                horizontal_padding: 0.0,
            });
        }
        if record.is_fully_archived {
            header_items.push(scry_iced::HeaderItemSpec {
                label: Cow::Borrowed("💾 Full Media"),
                font_size: s_meta,
                horizontal_padding: 0.0,
            });
        }

        let right_header_items = vec![
            scry_iced::HeaderItemSpec {
                label: Cow::Borrowed("Open Thread →"),
                font_size: 12.0,
                horizontal_padding: 16.0,
            },
            scry_iced::HeaderItemSpec {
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
            configure_post_card_media::<ChanIcedEvent>(
                ctx.with_thumbnail_size(150.0),
                PostMediaRequest {
                    board_code: &record.board,
                    thread_no,
                    post: &post,
                    current_path: &[thread_no],
                    expansion_mode,
                    on_toggle_media: None,
                    on_toggle_zoom: None,
                    on_open_external: None,
                    layout: PostMediaLayoutConfig {
                        max_inner_width: (max_archive_outer_w - 20.0).max(160.0),
                        max_expanded_height: max_archive_exp_h,
                        col_gap: 12.0,
                        extra_min_text_width: meta_w,
                    },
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
            media_items: UniversalCardSpec::media_items_from_single(media),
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

    fn compute_archive_card_geometry(
        orig_idx: usize,
        record: &ArchivedThreadRecord,
        exact_shaping: bool,
        ctx: ViewContext<'_, '_>,
    ) -> (Length, f32, f32) {
        let spec = Self::build_archive_card_spec(orig_idx, record, exact_shaping, ctx);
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
    ) -> Element<'a, ChanIcedEvent> {
        Self::view_filtered(None, board_filter, ctx)
    }

    pub fn view_filtered<'a>(
        site_filter: Option<&'a str>,
        board_filter: Option<&'a str>,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, ChanIcedEvent> {
        let palette = ctx.palette;
        let p = *palette;
        let threads = ctx.tab_state.archive_threads();
        let all_sites = ctx.tab_state.archive_sites();
        let all_boards = ctx.tab_state.archive_boards();
        let search_filter = ctx.tab_state.search_filter();
        let full_media_only = ctx.tab_state.archive_full_media_only();
        let is_site_picker_open = ctx.tab_state.archive_site_picker_open();
        let site_picker_focused_idx = ctx.tab_state.archive_site_picker_idx();
        let is_board_picker_open = ctx.tab_state.archive_board_picker_open();
        let board_picker_focused_idx = ctx.tab_state.archive_board_picker_idx();
        let is_scanning = ctx.tab_state.is_scanning();
        let scan_status_message = ctx.tab_state.scan_status_message();
        let focused_idx = ctx.tab_state.focused_idx();

        // 1. Build Toolbar
        let clean_site_filter = site_filter.map(str::trim).filter(|s| !s.is_empty());
        let base_title = if let Some(b) = board_filter {
            format!("/{}/ - Local Archive", b)
        } else {
            "💾 Local Archive".to_string()
        };
        let title_text = match clean_site_filter {
            Some(s) => format!("[{s}] {base_title}"),
            None => base_title,
        };

        let mut site_options = vec!["All Sites".to_string()];
        for s in all_sites {
            site_options.push(s.clone());
        }
        let selected_site_display = match clean_site_filter {
            Some(s) => s.to_string(),
            None => "All Sites".to_string(),
        };
        let site_btn = button(
            row![
                text(selected_site_display.clone())
                    .size(12)
                    .wrapping(iced::widget::text::Wrapping::None),
                text(if is_site_picker_open { " ▲" } else { " ▼" })
                    .size(10)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(if is_site_picker_open {
                        p.accent
                    } else {
                        p.text_secondary
                    }),
            ]
            .align_y(Alignment::Center),
        )
        .padding([4, 8])
        .style(move |_theme, status| toolbar_toggle_button_style(&p, is_site_picker_open, status))
        .on_press(archive_event(ArchiveMessage::ToggleSitePicker));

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
        .on_press(archive_event(ArchiveMessage::ToggleBoardPicker));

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
        .on_press(archive_event(ArchiveMessage::ToggleFullMediaOnly));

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
        .on_press(archive_event(ArchiveMessage::RescanArchive));

        let rebuild_btn = toolbar_button(
            "↺ Rebuild DB",
            palette,
            archive_event(ArchiveMessage::RebuildDatabase),
        );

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
            .push_left(site_btn)
            .push_left(board_btn)
            .push_left(full_media_btn)
            .search_for_tab(ctx.tab_id, "Filter", search_filter, |q| {
                archive_event(ArchiveMessage::FilterChanged(q))
            })
            .push_right(rescan_btn)
            .push_right(rebuild_btn);

        if let Some(status) = scan_status_message {
            toolbar = toolbar.push_pill(status);
        }

        let toolbar_container = toolbar.view();

        // 2. Thread List / Cards (virtualized + cached via scry's VirtualStream & KeyedVirtualColumn)
        let vstream = ctx.tab_state.stream();
        let geometry_key = archive_geometry_key(ctx, clean_site_filter, board_filter);
        if let Ok(mut guard) = ctx.view_cache.measured_layout_cache.write() {
            guard.ensure_key(geometry_key);
        }
        let mut thread_list =
            KeyedVirtualColumn::new(Arc::clone(&ctx.view_cache.measured_layout_cache), geometry_key)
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
                                .on_press(archive_event(ArchiveMessage::RescanArchive))
                        ]
                        .spacing(12)
                        .align_x(Alignment::Center),
                    )
                    .padding(32)
                    .center_x(Length::Fill);

                    thread_list.push(PLACEHOLDER_KEY, empty_container.boxed());
                } else {
                    let focused_vis_idx = filtered
                        .binary_search_by_key(&focused_idx, |&(orig_i, _)| orig_i)
                        .ok();

                    mount_virtual_stream_slice(
                        &mut thread_list,
                        VirtualSliceMountSpec {
                            stream: vstream,
                            cache: &ctx.view_cache.measured_layout_cache,
                            geometry_key,
                            len: filtered.len(),
                            focused_vis_idx,
                            spacing: 12.0,
                            unvirtualized: false,
                            skip_premeasure_below_threshold: true,
                            viewport_height_override: Some(ctx.viewport_height),
                        },
                        |vis_i| {
                            let (_, record) = filtered[vis_i];
                            archive_card_cache_key_for_site(
                                record.effective_site(),
                                &record.board,
                                record.thread_no,
                            )
                        },
                        |vis_i, exact| {
                            let (orig_idx, record) = filtered[vis_i];
                            let (_, w, h) =
                                Self::compute_archive_card_geometry(orig_idx, record, exact, ctx);
                            (w, h)
                        },
                        |vis_i, _| {
                            let (orig_idx, record) = filtered[vis_i];
                            Self::view_archive_card(vis_i, orig_idx, record, geometry_key, ctx)
                        },
                    );
                }
            }
        }

        let scroll_filter = StreamScrollFilter::from_stream(vstream);
        let scroller = scry_iced::autoscroll_scrollable(
            scrollable(thread_list.into_element())
                .id(iced::widget::Id::new(ARCHIVE_SCROLLABLE_ID))
                .smooth_scroll(ctx.smooth_wheel_scrolling)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(move |scroll| {
                    should_emit_stream_scroll(scroll_filter, scroll)
                        .then_some(ViewEvent::View(ChanViewMessage::ArchiveScrolled(
                            scroll.viewport,
                        )))
                }),
        );

        let page = PageLayout::view(toolbar_container, scroller, palette);

        let mut layers: Vec<Element<'a, ChanIcedEvent>> = vec![page];

        if is_site_picker_open {
            let mut options_col = column![].spacing(2);
            for (idx, opt) in site_options.iter().enumerate() {
                let is_focused = idx == site_picker_focused_idx;
                let is_selected = opt == &selected_site_display;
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
                .on_press(archive_event(ArchiveMessage::SiteSelected(opt.clone())));

                options_col = options_col.push(opt_btn.boxed());
            }

            let dropdown_card = container(options_col)
                .padding(4)
                .width(Length::Fixed(170.0))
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
            .on_press(archive_event(ArchiveMessage::CloseSitePicker));

            let floating_dropdown = container(column![
                Space::new().height(Length::Fixed(44.0)),
                row![Space::new().width(Length::Fixed(180.0)), dropdown_card,],
            ])
            .width(Length::Fill)
            .height(Length::Fill);

            layers.push(backdrop.boxed());
            layers.push(floating_dropdown.boxed());
        }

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
                .on_press(archive_event(ArchiveMessage::BoardSelected(opt.clone())));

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
            .on_press(archive_event(ArchiveMessage::CloseBoardPicker));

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

    fn view_archive_card<'a>(
        visible_idx: usize,
        orig_idx: usize,
        record: &'a ArchivedThreadRecord,
        geometry_key: u64,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, ChanIcedEvent> {
        let palette = ctx.palette;
        let p = *palette;
        let font_scale = ctx.font_scale;
        let scale = font_scale.clamp(0.5, 3.0);
        let s_meta = (11.0 * scale).round();
        let vstream = ctx.tab_state.stream();
        let is_focused = orig_idx == ctx.tab_state.focused_idx();
        let is_matched = ctx.highlight_matches.is_some_and(|m| m.contains(&orig_idx));
        let thread_no = record.thread_no;
        let record_site = record.effective_site().to_string();
        let default_site = ctx.repo.site().id.as_str();
        let board_code = record.board.clone();
        let cache_key = archive_card_cache_key_for_site(&record_site, &record.board, thread_no);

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

        let board_badge_label = if record_site != default_site {
            format!("{record_site}:/{board_code}/")
        } else {
            format!("/{board_code}/")
        };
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
            .on_press(archive_event(ArchiveMessage::OpenThreadOnSite {
                site: record_site.clone(),
                board_code: board_code.clone(),
                thread_no,
                title: open_title.clone(),
            })),
        )
        .on_middle_press(archive_event(ArchiveMessage::OpenThreadBackgroundOnSite {
            site: record_site.clone(),
            board_code: board_code.clone(),
            thread_no,
            title: open_title.clone(),
        }))
        .interaction(iced::mouse::Interaction::Pointer);

        let site_del = record_site.clone();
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
        .on_press(archive_event(ArchiveMessage::DeleteThreadForSite {
            site: site_del,
            board_code: b_code_del,
            thread_no,
        }));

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
            && let Ok(guard) = ctx.view_cache.measured_layout_cache.read()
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
                PostMediaRequest {
                    board_code: &record.board,
                    thread_no,
                    post: &post,
                    current_path: &[thread_no],
                    expansion_mode,
                    on_toggle_media: Some(archive_event(ArchiveMessage::ToggleExpandMedia(
                        thread_no,
                    ))),
                    on_toggle_zoom: Some(archive_event(ArchiveMessage::ToggleZoomMedia(
                        thread_no,
                    ))),
                    on_open_external: None,
                    layout: PostMediaLayoutConfig {
                        max_inner_width: (max_archive_outer_w - 20.0).max(160.0),
                        max_expanded_height: max_archive_exp_h,
                        col_gap: 12.0,
                        extra_min_text_width: meta_row_min_w,
                    },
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
                    let (_, w, _) =
                        Self::compute_archive_card_geometry(orig_idx, record, true, ctx);
                    if let Ok(mut guard) = ctx.view_cache.measured_layout_cache.write() {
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
                is_comment_expanded,
                archive_event(ArchiveMessage::ToggleExpandComment(thread_no)),
                |path, t_no, event| {
                    ViewEvent::View(ChanViewMessage::ArchiveCommentBodyEvent {
                        path,
                        thread_no: t_no,
                        event,
                    })
                },
            )
        });

        let replies_stat = text(replies_str).size(s_meta).color(p.text_muted);
        let images_stat = text(images_str).size(s_meta).color(p.text_muted);
        let folder_stat = text(folder_str).size(s_meta).color(p.text_muted);
        let bumped_stat = text(bumped_str).size(s_meta).color(p.text_muted);

        let meta_row: Row<Element<'a, ChanIcedEvent>> = row![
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
            .on_press(archive_event(ArchiveMessage::ThreadFocused(orig_idx)))
            .on_middle_press(archive_event(ArchiveMessage::OpenThreadBackgroundOnSite {
                site: record_site,
                board_code,
                thread_no,
                title: open_title,
            }));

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
