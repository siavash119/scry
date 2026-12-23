use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use iced::Widget;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, Space};
use iced::{Element, Length};
use scry_core::{CardPadding, HeaderItemSpec, MediaExpansionMode};

use crate::gui::components::post_card::{
    PostCard, PostCardSpecParams, PostMediaLayoutConfig, build_post_universal_card_spec,
    post_media_spec_from_metadata, resolve_universal_post_card_width,
};
use crate::gui::components::rich_comment::{
    render_collapsible_op_comment, render_selectable_comment_static,
};
use scry_iced::{
    PageLayout, Toolbar, ViewEvent, toolbar_button, toolbar_disabled_button_style,
};
use crate::gui::components::ViewContext;
use crate::gui::iced_view::{ChanIcedEvent, ChanViewMessage, board_event};
pub use crate::core::BoardMessage;
use crate::model::api::post::Post;

pub const BOARD_SCROLLABLE_ID: &str = "board_scrollable";

pub fn thread_card_id(thread_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("thread_card_{}", thread_no))
}

pub fn board_op_card_id(thread_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("board_op_card_{}", thread_no))
}

pub struct BoardView;

impl BoardView {
    pub fn view<'a>(
        board_code: &'a str,
        page: usize,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, ChanIcedEvent> {
        let palette = ctx.palette;
        let p = *palette;
        let index_page = ctx.tab_state.board_data();
        let search_filter = ctx.tab_state.search_filter();
        let focused_idx = ctx.tab_state.focused_idx();

        let prev_btn: Element<'_, ChanIcedEvent> = if page > 1 {
            toolbar_button("◀ Prev", palette, board_event(BoardMessage::PrevPage))
        } else {
            button(
                text("◀ Prev")
                    .size(12)
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .padding([4, 8])
            .style(move |_theme, _status| toolbar_disabled_button_style(&p))
            .boxed()
        };
        let next_btn = toolbar_button("Next ▶", palette, board_event(BoardMessage::NextPage));
        let catalog_btn = toolbar_button(
            "Catalog",
            palette,
            board_event(BoardMessage::OpenCatalog(board_code.to_string())),
        );
        let archive_btn = scry_iced::icons::toolbar_icon_label_button(
            scry_core::IconId::BoxArchive,
            11.5,
            "Archive",
            12.0,
            palette,
            None,
            board_event(BoardMessage::OpenArchive(board_code.to_string())),
        );

        let new_thread_btn = scry_iced::icons::toolbar_icon_label_button(
            scry_core::IconId::Pen,
            11.5,
            "New Thread",
            12.0,
            palette,
            ctx.tab_state.draft().is_open.then_some(palette.accent),
            board_event(BoardMessage::ToggleQuickReply),
        );

        let mut toolbar = Toolbar::new(palette)
            .title(format!("/{}/ - Board Index", board_code))
            .push_pill(format!("Page {}", page));
        if let Some(refreshed_lbl) = scry_plugin_sdk::format_last_refreshed_pill(
            ctx.tab_state.last_refreshed_unix(),
            ctx.timestamp_display_mode,
        ) {
            toolbar = toolbar.push_pill(refreshed_lbl);
        }
        let toolbar_container = toolbar
            .refresh(ctx.is_refreshing, board_event(BoardMessage::Refresh))
            .push_left(catalog_btn)
            .push_left(archive_btn)
            .push_left(new_thread_btn)
            .search_for_tab(ctx.tab_id, "Filter", search_filter, |q| {
                board_event(BoardMessage::FilterChanged(q))
            })
            .push_right(prev_btn)
            .push_right(next_btn)
            .view();

        let available_stream_w = (ctx.viewport_width - 24.0).max(240.0);
        let is_multiboard = crate::model::api::BoardSpec::is_multiboard_code(board_code);

        let banner_opt: Option<Element<'a, ChanIcedEvent>> =
            if let Some(rec) = ctx.tab_state.auth_recovery() {
                let banner =
                    crate::gui::components::post_stream_view::build_chan_auth_recovery_banner_iced(
                        ctx.tab_id,
                        rec,
                        ctx.repo.cookie_store(),
                        ctx.is_private,
                        None,
                        ctx.font_scale,
                        palette,
                    );
                Some(
                    container(banner)
                        .padding(if index_page.is_some() { 4 } else { 20 })
                        .center_x(Length::Fill)
                        .boxed(),
                )
            } else if let Some(err) = ctx.tab_state.load_error() {
                let retry_btn = scry_iced::icons::toolbar_icon_label_button(
                    scry_core::IconId::RotateRight,
                    11.0,
                    "Retry",
                    12.0,
                    palette,
                    None,
                    board_event(BoardMessage::Refresh),
                );
                let err_card = container(
                    column![
                        scry_iced::icons::icon_label(
                            scry_core::IconId::TriangleExclamation,
                            13.5,
                            p.danger,
                            "Unable to load board index",
                            14.0,
                            p.danger,
                        ),
                        text(err.to_string()).size(12).color(p.text_secondary),
                        retry_btn,
                    ]
                    .spacing(8),
                )
                .padding([14, 16])
                .width(Length::Fill)
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_card.into()),
                    border: iced::Border {
                        color: p.danger,
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                });
                Some(
                    container(err_card)
                        .padding(if index_page.is_some() { 4 } else { 20 })
                        .center_x(Length::Fill)
                        .boxed(),
                )
            } else {
                None
            };

        let scroll_content: Element<'a, ChanIcedEvent> = if let Some(index) = index_page {
            let visible_threads: Vec<_> = index
                .threads
                .iter()
                .enumerate()
                .filter(|(_, thread)| {
                    crate::gui::app::state::is_thread_visible(
                        thread,
                        board_code,
                        search_filter,
                        ctx.filters,
                    )
                })
                .filter_map(|(idx, thread)| {
                    let op = thread.op()?;
                    let eff_board = op.effective_board(board_code);
                    let key = crate::core::geometry::stream_item_cache_key(
                        is_multiboard,
                        eff_board,
                        op.no,
                    );
                    Some((idx, thread, op, key))
                })
                .collect();

            let mut state_hasher = std::collections::hash_map::DefaultHasher::new();
            board_code.hash(&mut state_hasher);
            page.hash(&mut state_hasher);
            search_filter.hash(&mut state_hasher);
            ctx.timestamp_display_mode.hash(&mut state_hasher);
            ctx.tab_state.dirty_all_epoch().hash(&mut state_hasher);
            banner_opt.is_some().hash(&mut state_hasher);
            let board_geom_key = scry_iced::compute_stream_geometry_key(
                ctx.viewport_width,
                ctx.viewport_height,
                ctx.font_scale,
                ctx.post_card_width_mode,
                ctx.post_card_max_width,
                state_hasher.finish(),
                false,
            );
            let scroll_y = ctx.tab_state.scroll_y();
            let est_heights: Vec<f32> = {
                let cache_guard = ctx.view_cache.measured_layout_cache.read().ok();
                let valid_cache = cache_guard
                    .as_ref()
                    .filter(|g| g.geometry_key == board_geom_key);
                visible_threads
                    .iter()
                    .map(|(_, thread, _, key)| {
                        let sk = scry_iced::clamp_stream_item_key(*key);
                        valid_cache
                            .and_then(|g| g.card_heights.get(&sk).copied())
                            .unwrap_or_else(|| 220.0 + (thread.replies().len() as f32) * 130.0)
                    })
                    .collect()
            };
            let focused_vis_idx = visible_threads
                .iter()
                .position(|(idx, _, _, _)| *idx == focused_idx);
            let plan = scry_core::compute_virtual_stream_plan_with_params(
                &est_heights,
                scroll_y,
                ctx.viewport_height.max(240.0),
                focused_vis_idx,
                scry_core::VirtualStreamPlanParams {
                    card_spacing: 12.0,
                    threshold: 4,
                    overscan_px: 600.0,
                    min_viewport_height: 240.0,
                    min_mounted_items: 4,
                    chunk_size: 2,
                },
            );

            let has_banner = banner_opt.is_some();
            let mut vcol = scry_iced::KeyedVirtualColumn::new(
                Arc::clone(&ctx.view_cache.measured_layout_cache),
                board_geom_key,
            )
            .spacing(12.0)
            .padding(if has_banner { 0.0 } else { 12.0 })
            .cache_item_layouts(false);

            scry_iced::push_virtual_plan_items(&mut vcol, &plan, |vis_i| {
                let (idx, thread, op, card_item_key) = visible_threads[vis_i];
                let is_focused = idx == focused_idx;
                let is_matched = ctx.highlight_matches.map(|m| m.contains(&idx)).unwrap_or(false);
                let thread_no = op.no;
                let eff_board = op.effective_board(board_code);
                let origin_badge_opt = is_multiboard
                    .then(|| crate::core::geometry::origin_board_badge(eff_board, ctx.font_scale));
                let tab_title = format!("/{}/ - {}", eff_board, op.tab_title());
                let b_code = eff_board.to_string();

                    let open_btn = mouse_area(
                        button(
                            text("Open Thread →")
                                .size(12)
                                .wrapping(iced::widget::text::Wrapping::None),
                        )
                        .padding([4, 8])
                        .on_press(board_event(BoardMessage::OpenThread {
                            board_code: b_code.clone(),
                            thread_no,
                            title: tab_title.clone(),
                        }))
                        .style(move |_theme, status| {
                            let is_hovered = matches!(status, iced::widget::button::Status::Hovered);
                            iced::widget::button::Style {
                                background: Some(
                                    if is_hovered { p.bg_card_hover } else { p.bg_input }.into(),
                                ),
                                text_color: if is_hovered { p.accent } else { p.text_primary },
                                border: iced::Border {
                                    color: if is_hovered { p.accent } else { p.border_color },
                                    width: 1.0,
                                    radius: 4.0.into(),
                                },
                                ..Default::default()
                            }
                        }),
                    )
                    .on_middle_press(board_event(BoardMessage::OpenThreadBackground {
                        board_code: b_code.clone(),
                        thread_no,
                        title: tab_title.clone(),
                    }))
                    .interaction(iced::mouse::Interaction::Pointer);

                    let replies_count = op.replies.unwrap_or(thread.replies().len() as u32);
                    let images_count = op.images.unwrap_or(0);
                    let stats_label = format!("   {}    {}", replies_count, images_count);
                    let stats_badge = row![
                        scry_iced::icons::icon_label(
                            scry_core::IconId::Comment,
                            10.5,
                            p.text_muted,
                            replies_count.to_string(),
                            11.0,
                            p.text_muted,
                        ),
                        scry_iced::icons::icon_label(
                            scry_core::IconId::Image,
                            10.5,
                            p.text_muted,
                            images_count.to_string(),
                            11.0,
                            p.text_muted,
                        ),
                    ]
                    .spacing(10)
                    .align_y(iced::Alignment::Center);

                    let op_path = vec![op.no];
                    let is_media_expanded = ctx.tab_state.is_media_path_expanded(&op_path);
                    let max_op_outer_w = ctx.effective_max_card_width(available_stream_w);
                    let is_root_focused =
                        is_focused && ctx.tab_state.focused_nested_path().is_none();
                    let filter_eval = crate::model::filter::evaluate_post_filter_rules(
                        op,
                        eff_board,
                        ctx.filters,
                    );
                    let is_stub_rule = matches!(
                        filter_eval,
                        Some((crate::model::filter::FilterAction::CollapseStub, _))
                    );
                    let is_highlighted_by_filter = matches!(
                        filter_eval,
                        Some((crate::model::filter::FilterAction::Highlight, _))
                    );
                    if let Some((crate::model::filter::FilterAction::CollapseStub, reason)) =
                        filter_eval
                        && !ctx.tab_state.is_filter_stub_expanded(op.no)
                    {
                        let stub_el = scry_iced::UniversalCard::new(idx, palette)
                            .id(thread_card_id(card_item_key))
                            .width(Length::Fill)
                            .font_scale(ctx.font_scale)
                            .focused(is_root_focused)
                            .matched(is_matched)
                            .background_override(Some(p.bg_card))
                            .collapsed_stub(
                                scry_core::CollapsedCardStubSpec::new(
                                    crate::model::filter::format_post_stub_subject(op),
                                    Some(std::borrow::Cow::Owned(reason)),
                                ),
                                board_event(BoardMessage::ToggleFilterStub(op.no)),
                            )
                            .into_element();
                        return (scry_iced::clamp_stream_item_key(card_item_key), stub_el);
                    }
                    let max_op_exp_h = (ctx.viewport_height - 140.0).max(200.0);
                    let (op_file_infos, op_media_items) =
                        crate::gui::components::post_card::build_thread_post_media_items_with_zoom(
                            ctx.with_thumbnail_size(175.0),
                            eff_board,
                            op.no,
                            op,
                            &op_path,
                            PostMediaLayoutConfig {
                                max_inner_width: (max_op_outer_w - 24.0).max(160.0),
                                max_expanded_height: max_op_exp_h,
                                col_gap: 12.0,
                                extra_min_text_width: 0.0,
                            },
                            is_root_focused,
                            false,
                            |att_idx| {
                                crate::gui::components::post_card::PostAttachmentCallbacks {
                                    on_toggle_media: Some(board_event(
                                        BoardMessage::ToggleExpandAttachment {
                                            post_no: op.no,
                                            attachment_idx: att_idx,
                                        },
                                    )),
                                    on_toggle_zoom: None,
                                    on_open_external: None,
                                    on_select: (op.attachment_count() >= 2).then(|| {
                                        board_event(BoardMessage::SelectAttachment {
                                            post_no: op.no,
                                            attachment_idx: att_idx,
                                        })
                                    }),
                                    on_save_as: Some(crate::gui::iced_view::post_stream_event(
                                        crate::core::PostStreamMessage::SaveAttachmentMedia {
                                            path: op_path.clone(),
                                            attachment_idx: att_idx,
                                            save_as: true,
                                        },
                                    )),
                                    on_play_soundpost: Some(
                                        crate::gui::iced_view::post_stream_event(
                                            crate::core::PostStreamMessage::PlayAttachmentSoundpost {
                                                post_no: op.no,
                                                attachment_idx: att_idx,
                                            },
                                        ),
                                    ),
                                }
                            },
                        );

                    let mut extra_children = Vec::new();

                    let omitted_posts = op.omitted_posts.unwrap_or(0);
                    let omitted_images = op.omitted_images.unwrap_or(0);
                    if omitted_posts > 0 {
                        let omitted_str = if omitted_images > 0 {
                            format!(
                                "… {} posts and {} images omitted. Click to view.",
                                omitted_posts, omitted_images
                            )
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

                    let mut max_reply_row_w = 0.0_f32;
                    for reply in thread.replies() {
                        let (indented_reply, reply_row_w) =
                            Self::view_board_reply(reply, eff_board, op.no, idx, ctx);
                        max_reply_row_w = max_reply_row_w.max(reply_row_w);
                        extra_children.push(indented_reply);
                    }

                    let is_you = ctx.tab_state.is_you_post(op.no);
                    let quotes_you = ctx.tab_state.quotes_you_post(op);

                    let is_comment_expanded = ctx.tab_state.is_comment_expanded(op.no);
                    let leading_items: Vec<HeaderItemSpec<'_>> = origin_badge_opt
                        .as_ref()
                        .map(|b| {
                            vec![HeaderItemSpec {
                                label: Cow::Borrowed(b.label.as_ref()),
                                font_size: b.font_size,
                                horizontal_padding: b.horizontal_padding,
                            }]
                        })
                        .unwrap_or_default();
                    let trailing_items = [HeaderItemSpec {
                        label: Cow::Borrowed(stats_label.as_str()),
                        font_size: 11.0,
                        horizontal_padding: 0.0,
                    }];
                    let right_items = [HeaderItemSpec {
                        label: Cow::Borrowed("Open Thread →"),
                        font_size: 12.0,
                        horizontal_padding: 16.0,
                    }];
                    let op_media = post_media_spec_from_metadata(
                        op,
                        175.0,
                        max_op_exp_h,
                        if is_media_expanded {
                            MediaExpansionMode::Fit
                        } else {
                            MediaExpansionMode::Thumbnail
                        },
                    );
                    let op_spec = build_post_universal_card_spec(PostCardSpecParams {
                        post: op,
                        font_scale: ctx.font_scale,
                        is_compact: false,
                        padding: CardPadding {
                            top: 8.0,
                            right: 12.0,
                            bottom: 8.0,
                            left: 12.0,
                        },
                        number_prefix: "#",
                        has_number_button: true,
                        has_select_button: false,
                        has_delete_button: true,
                        is_you,
                        quotes_you,
                        is_matched,
                        show_op_badge: false,
                        show_sticky_badge: true,
                        show_deleted_badge: false,
                        timestamp_display_mode: ctx.timestamp_display_mode,
                        leading_header_items: &leading_items,
                        trailing_header_items: &trailing_items,
                        right_header_items: &right_items,
                        show_file_info: op.has_file(),
                        file_info_override: None,
                        has_delete_bar: false,
                        media: op_media,
                        show_subject_when_compact: false,
                        replies_count: 0,
                        sample_reply_label: None,
                        clean_comment: None,
                        you_posts: Some(ctx.tab_state.you_posts()),
                        body_max_collapsed_height: None,
                        is_body_expanded: false,
                        footer_min_width: 0.0,
                        extra_children_height: 0.0,
                        min_inner_width: max_reply_row_w,
                    });
                    let (op_card_len, _) = resolve_universal_post_card_width(
                        ctx,
                        available_stream_w,
                        &op_spec,
                        max_op_outer_w,
                        available_stream_w,
                    );
                    let comment_element: Option<Element<'a, ChanIcedEvent>> =
                        op.com.as_ref().map(|com| {
                            render_collapsible_op_comment(
                                ctx,
                                eff_board,
                                com,
                                &op_path,
                                op.no,
                                is_comment_expanded,
                                board_event(BoardMessage::ToggleExpandComment(op.no)),
                                |path, post_no, event| {
                                    ViewEvent::View(ChanViewMessage::BoardCommentBodyEvent {
                                        path,
                                        post_no,
                                        event,
                                    })
                                },
                            )
                        });

                    let delete_bar = ctx
                        .tab_state
                        .delete_confirm()
                        .filter(|d| d.post_no == op.no)
                        .map(|d| {
                            crate::gui::components::quick_reply::QuickReplyPanel::view_delete_confirmation(
                                d, palette,
                            )
                        });

                    let mut op_card = PostCard::new(op, idx, palette)
                        .flag_from_ctx(ctx)
                        .id(thread_card_id(card_item_key))
                        .body_id(board_op_card_id(card_item_key))
                        .card_width(op_card_len)
                        .focused(is_root_focused)
                        .matched(is_matched)
                        .is_you(is_you)
                        .quotes_you(quotes_you)
                        .show_badges(false, true, false)
                        .highlighted_by_filter(is_highlighted_by_filter)
                        .expanded_filter_stub_maybe(
                            is_stub_rule.then(|| board_event(BoardMessage::ToggleFilterStub(op.no))),
                        )
                        .font_scale(ctx.font_scale)
                        .number_color(if is_root_focused { p.accent } else { p.text_muted })
                        .padding(12.0)
                        .background(p.bg_card)
                        .push_trailing_header(stats_badge)
                        .push_right_header(open_btn)
                        .file_infos(op_file_infos)
                        .media_items(op_media_items)
                        .comment(comment_element)
                        .delete_bar(delete_bar)
                        .on_number_click(board_event(BoardMessage::QuotePost {
                            thread_no: op.no,
                            post_no: op.no,
                        }))
                        .on_toggle_you(board_event(BoardMessage::TogglePostYou(op.no)))
                        .on_delete_request(board_event(BoardMessage::OpenDeletePost {
                            thread_no: op.no,
                            post_no: op.no,
                        }))
                        .on_press(board_event(BoardMessage::ThreadFocused(idx)))
                        .on_middle_press(board_event(BoardMessage::OpenThreadBackground {
                            board_code: b_code,
                            thread_no,
                            title: tab_title,
                        }));

                    if let Some(ob) = origin_badge_opt {
                        let ob_pill = container(
                            text(ob.label.into_owned())
                                .size(ob.font_size)
                                .color(p.text_secondary)
                                .wrapping(iced::widget::text::Wrapping::None),
                        )
                        .padding([1.0, ob.horizontal_padding * 0.5])
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(p.bg_card_alt.into()),
                            border: iced::Border {
                                color: p.border_subtle,
                                width: 1.0,
                                radius: 3.0.into(),
                            },
                            ..Default::default()
                        });
                        op_card = op_card.push_leading_header(ob_pill);
                    }

                    for child in extra_children {
                        op_card = op_card.push_extra_child(child);
                    }

                    (scry_iced::clamp_stream_item_key(card_item_key), op_card.view())
            });

            if let Some(banner) = banner_opt {
                container(column![banner, vcol.into_element()].spacing(12).width(Length::Fill))
                    .padding(12)
                    .width(Length::Fill)
                    .boxed()
            } else {
                vcol.into_element()
            }
        } else {
            let mut col = column![].spacing(12).padding(12);
            if let Some(banner) = banner_opt {
                col = col.push(banner);
            } else {
                col = col.push(
                    container(text("Loading board index...").size(14).color(p.text_muted))
                        .padding(24)
                        .center_x(Length::Fill)
                        .boxed(),
                );
            }
            col.boxed()
        };

        let body_content = scry_iced::autoscroll_scrollable_keyed(
            ctx.tab_id,
            scrollable(scroll_content)
                .id(iced::widget::Id::new(BOARD_SCROLLABLE_ID))
                .smooth_scroll(ctx.smooth_wheel_scrolling)
                .on_scroll(|scroll| {
                    let in_flight_op =
                        matches!(scroll.source, iced::widget::scrollable::Source::Operation)
                            && scroll.target.is_some();
                    (!in_flight_op).then_some(ViewEvent::View(ChanViewMessage::BoardScrolled(
                        scroll.viewport,
                    )))
                })
                .height(Length::Fill),
        );

        PageLayout::view(
            toolbar_container,
            body_content,
            palette,
        )
    }

    /// Renders an indented preview reply post under an OP on the board index.
    fn view_board_reply<'a>(
        reply: &'a Post,
        board_code: &'a str,
        thread_no: u64,
        thread_idx: usize,
        ctx: ViewContext<'a, '_>,
    ) -> (Element<'a, ChanIcedEvent>, f32) {
        let palette = ctx.palette;
        let p = *palette;
        let reply_card_path = vec![thread_no, reply.no];
        let is_reply_focused =
            ctx.tab_state.focused_nested_path() == Some(reply_card_path.as_slice());

        let available_stream_w = (ctx.viewport_width - 24.0).max(240.0);
        let indent_offset = 52.0;
        let nested_available_w = (available_stream_w - indent_offset).max(200.0);
        let max_op_outer_w = ctx.effective_max_card_width(available_stream_w);
        let max_reply_body_outer_w = (max_op_outer_w - indent_offset).max(200.0);
        let available_h = (ctx.viewport_height - 110.0).max(200.0);
        let reply_ctx = ctx.with_layout(nested_available_w + 24.0, available_h, 90.0);
        let reply_path = vec![reply.no];
        let is_media_expanded = ctx.tab_state.is_media_path_expanded(&reply_path);
        let max_reply_exp_h = (available_h - 140.0).max(200.0);
        let reply_media = post_media_spec_from_metadata(
            reply,
            90.0,
            max_reply_exp_h,
            if is_media_expanded {
                MediaExpansionMode::Fit
            } else {
                MediaExpansionMode::Thumbnail
            },
        );
        let reply_spec = build_post_universal_card_spec(PostCardSpecParams {
            post: reply,
            font_scale: ctx.font_scale,
            is_compact: false,
            padding: CardPadding {
                top: 6.0,
                right: 8.0,
                bottom: 6.0,
                left: 8.0,
            },
            number_prefix: "↳ #",
            has_number_button: true,
            has_select_button: false,
            has_delete_button: false,
            is_you: false,
            quotes_you: false,
            is_matched: false,
            show_op_badge: false,
            show_sticky_badge: false,
            show_deleted_badge: false,
            timestamp_display_mode: ctx.timestamp_display_mode,
            leading_header_items: &[],
            trailing_header_items: &[],
            right_header_items: &[],
            show_file_info: reply.has_file(),
            file_info_override: None,
            has_delete_bar: false,
            media: reply_media,
            show_subject_when_compact: false,
            replies_count: 0,
            sample_reply_label: None,
            clean_comment: None,
            you_posts: Some(reply_ctx.tab_state.you_posts()),
            body_max_collapsed_height: None,
            is_body_expanded: false,
            footer_min_width: 0.0,
            extra_children_height: 0.0,
            min_inner_width: 0.0,
        });
        let (reply_card_len, reply_outer_w) = resolve_universal_post_card_width(
            reply_ctx,
            nested_available_w,
            &reply_spec,
            max_reply_body_outer_w,
            nested_available_w,
        );

        let (reply_file_infos, reply_media_items) =
            crate::gui::components::post_card::build_thread_post_media_items_with_zoom(
                reply_ctx,
                board_code,
                thread_no,
                reply,
                &reply_path,
                PostMediaLayoutConfig {
                    max_inner_width: (max_reply_body_outer_w - 16.0).max(160.0),
                    max_expanded_height: max_reply_exp_h,
                    col_gap: 10.0,
                    extra_min_text_width: 0.0,
                },
                is_reply_focused,
                false,
                |att_idx| {
                    crate::gui::components::post_card::PostAttachmentCallbacks {
                        on_toggle_media: Some(board_event(BoardMessage::ToggleExpandAttachment {
                            post_no: reply.no,
                            attachment_idx: att_idx,
                        })),
                        on_toggle_zoom: None,
                        on_open_external: None,
                        on_select: (reply.attachment_count() >= 2).then(|| {
                            board_event(BoardMessage::SelectAttachment {
                                post_no: reply.no,
                                attachment_idx: att_idx,
                            })
                        }),
                        on_save_as: Some(crate::gui::iced_view::post_stream_event(
                            crate::core::PostStreamMessage::SaveAttachmentMedia {
                                path: reply_path.clone(),
                                attachment_idx: att_idx,
                                save_as: true,
                            },
                        )),
                        on_play_soundpost: Some(crate::gui::iced_view::post_stream_event(
                            crate::core::PostStreamMessage::PlayAttachmentSoundpost {
                                post_no: reply.no,
                                attachment_idx: att_idx,
                            },
                        )),
                    }
                },
            );

        let reply_comment = reply.com.as_ref().map(|com| {
            render_selectable_comment_static(
                ctx,
                board_code,
                com,
                &reply_path,
                reply.no,
                Some(reply.op_no()),
                13.0,
                |path, post_no, event| {
                    ViewEvent::View(ChanViewMessage::BoardCommentBodyEvent {
                        path,
                        post_no,
                        event,
                    })
                },
            )
        });

        let reply_card = PostCard::new(reply, 0, palette)
            .flag_from_ctx(ctx)
            .id(crate::gui::components::thread_view::post_path_card_id(&reply_card_path))
            .card_width(reply_card_len)
            .focused(is_reply_focused)
            .font_scale(ctx.font_scale)
            .number_prefix("↳ #")
            .padding(8.0)
            .background(scry_iced::nested_card_surface(&p, false))
            .file_infos(reply_file_infos)
            .media_items(reply_media_items)
            .comment(reply_comment)
            .on_number_click(board_event(BoardMessage::QuotePost {
                thread_no,
                post_no: reply.no,
            }))
            .on_press(board_event(BoardMessage::ReplyFocused {
                thread_idx,
                path: reply_card_path,
            }))
            .view();

        let row_width = if matches!(reply_card_len, Length::Fixed(_)) {
            Length::Fixed(reply_outer_w + 28.0)
        } else {
            Length::Fill
        };
        let row_elem = row![Space::new().width(Length::Fixed(24.0)), reply_card]
            .spacing(4)
            .width(row_width)
            .boxed();
        (row_elem, reply_outer_w + 28.0)
    }
}
