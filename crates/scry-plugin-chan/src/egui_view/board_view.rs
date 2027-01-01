//! `Board` Index view (`/{board}/` pages): OP `PostCard`s, collapsible tall OP comments,
//! omitted-post summaries, indented preview replies, pagination, and `MiddleClickAutoScroll`.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeSet;

use scry_core::{CardMediaSpec, CardPadding, CardWidthMode, HeaderItemSpec, MediaExpansionMode, TabId};
use scry_egui::{
    CardSlotRects, EguiViewContext, PluginSnapshot, UniversalCard, compute_egui_card_width,
    contrast_text_on_color, mark_card_pointer_consumed, mark_middle_press_consumed,
    reset_card_interaction_flags,
};
use scry_plugin_sdk::{MediaStore, ScrollOp};
use egui::{CornerRadius, CursorIcon, Frame, Id, Margin, RichText, Stroke, Ui};

use crate::core::geometry::{
    PostCardSpecParams, build_post_universal_card_spec, format_post_all_file_infos,
    origin_board_badge, post_badge_metrics, stream_item_cache_key,
};
use crate::core::page_spec::project_board_toolbar;
use crate::core::{BoardMessage, ChanCore, Message, StreamViewport, TabSession, is_thread_visible};
use crate::egui_view::media::{
    EguiPostMediaConfig, configure_egui_post_media_items, render_post_flag_badge,
    show_egui_post_media,
};
use crate::egui_view::post_card::{push_comment_interaction_message, render_scaled_status_pill};
use crate::egui_view::rich_comment::{
    SelectableRichCommentParams, render_selectable_rich_comment,
};
use crate::egui_view::state::ChanEguiTabCache;
use crate::egui_view::{
    egui_board_thread_card_id, egui_nested_post_card_id, egui_post_comment_id,
};
use crate::model::api::post::Post;
use crate::model::tab::{ChanRoute, TabKind};

#[allow(clippy::too_many_arguments)]
pub fn ui_board_view(
    ui: &mut Ui,
    tab_cache: &mut ChanEguiTabCache,
    core: &ChanCore,
    tab_id: TabId,
    route: &ChanRoute,
    board_code: &str,
    page: u32,
    snap: PluginSnapshot<'_, ChanRoute, TabSession, MediaStore>,
    ctx: &EguiViewContext<'_>,
    out_messages: &mut Vec<Message>,
) {
    let p = ctx.palette;
    let session = snap.tab(tab_id).unwrap_or(&core.default_state);
    let is_private = ctx.is_private || core.is_tab_private(snap.tabs, snap.topology(), tab_id);
    let tab_supports_posting = core.route_supports_posting(route);
    let tab_kind = TabKind::View(route.clone());
    let scale = scry_core::post_font_scale(ctx.post_font_size);
    let width_mode = core.settings.post_card_width_mode;
    let max_card_width = core.settings.effective_post_card_max_width();
    let op_max_h_setting = core.settings.effective_op_comment_max_height();
    let timestamp_display_mode = ctx.timestamp_display_mode;

    tab_cache.sync_session_frame_checks(session, &tab_kind, &core.compiled_filters);

    // 1. Top Toolbar
    let tb_spec = project_board_toolbar(
        tab_id,
        board_code,
        page,
        session,
        timestamp_display_mode,
        tab_supports_posting,
    );
    out_messages.extend(scry_egui::ui_toolbar_spec(
        ui,
        ("chan_board_tb", tab_id),
        &tb_spec,
        &p,
    ));

    let highlight_matches: BTreeSet<usize> = if session.in_page_search_highlight()
        && !session.in_page_search_query().trim().is_empty()
    {
        session
            .matching_visible_post_indices(board_code, &core.compiled_filters)
            .into_iter()
            .collect()
    } else {
        BTreeSet::new()
    };

    reset_card_interaction_flags(ui.ctx());
    let vp_rect_pre = ui.available_rect_before_wrap();
    let vp_h = vp_rect_pre.height().max(200.0);

    let now_time = ui.input(|i| i.time);
    let physical_wheel_scrolled = scry_egui::has_physical_wheel_event(ui.ctx());
    if physical_wheel_scrolled
        || ui.input(|i| i.pointer.any_down())
        || !ctx.smooth_keyboard_scrolling
    {
        tab_cache.board_animating_until = 0.0;
    }
    if ctx.smooth_keyboard_scrolling
        && tab_cache.board_scroll.pending_ops.iter().any(|op| {
            matches!(
                op,
                ScrollOp::SnapTop | ScrollOp::SnapBottom | ScrollOp::AlignItem { .. }
            )
        })
    {
        tab_cache.board_animating_until = now_time + 0.32;
    }

    let surf = tab_cache.board_scroll.show_viewport(
        ui,
        ("chan_egui_board_scroll", tab_id, page),
        ctx.smooth_keyboard_scrolling,
        ctx.scroll.focus_alignment,
        &p,
        |ui, viewport, scroll_plan| {
        Frame::NONE.inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;

            if let Some(rec) = session.auth_recovery() {
                crate::egui_view::thread_view::show_chan_auth_recovery_banner_egui(
                    ui,
                    Some(tab_id),
                    rec,
                    core.cookie_store.shared(),
                    is_private,
                    None,
                    scale,
                    &p,
                    out_messages,
                );
            } else if let Some(err) = session.load_error() {
                Frame::NONE
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0, p.danger))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(16, 14))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                scry_egui::icons::egui_icon(
                                    ui,
                                    scry_core::IconId::TriangleExclamation,
                                    13.5,
                                    p.danger,
                                );
                                ui.label(
                                    RichText::new("Unable to load board index")
                                        .size(14.0)
                                        .strong()
                                        .color(p.danger),
                                );
                            });
                            ui.label(RichText::new(err).size(12.0).color(p.text_secondary));
                            if scry_egui::icons::egui_toolbar_icon_label_button(
                                ui,
                                scry_core::IconId::RotateRight,
                                "Retry",
                                &p,
                            )
                            .clicked()
                            {
                                out_messages.push(Message::Board(BoardMessage::Refresh));
                            }
                        });
                    });
            }

            let Some(index_page) = session.board_data() else {
                if session.auth_recovery().is_none() && session.load_error().is_none() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(24.0);
                        ui.label(
                            RichText::new("Loading board index...")
                                .size(14.0)
                                .color(p.text_muted),
                        );
                    });
                }
                return;
            };

            let avail_stream_w = ui.available_width().max(240.0);
            let is_multiboard = crate::model::api::BoardSpec::is_multiboard_code(board_code);

            let board_geom_key = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                board_code.hash(&mut h);
                page.hash(&mut h);
                (avail_stream_w.round() as u32).hash(&mut h);
                ((scale * 100.0).round() as u32).hash(&mut h);
                ((ui.ctx().pixels_per_point() * 100.0).round() as u32).hash(&mut h);
                core.settings.post_card_width_mode.hash(&mut h);
                (core.settings.effective_post_card_max_width().round() as u32).hash(&mut h);
                session.dirty_all_epoch().hash(&mut h);
                session.search_filter().hash(&mut h);
                h.finish()
            };
            if tab_cache.board_geom_key != board_geom_key {
                tab_cache.board_measured_heights.clear();
                tab_cache.board_geom_key = board_geom_key;
            }

            let visible_threads: Vec<_> = index_page
                .threads
                .iter()
                .enumerate()
                .filter(|(_, thread)| {
                    is_thread_visible(
                        thread,
                        board_code,
                        session.search_filter(),
                        &core.compiled_filters,
                    )
                })
                .filter_map(|(idx, thread)| {
                    let op = thread.op()?;
                    let eff_board = op.effective_board(board_code);
                    let key = stream_item_cache_key(is_multiboard, eff_board, op.no);
                    Some((idx, thread, op, key))
                })
                .collect();

            let est_heights: Vec<f32> = visible_threads
                .iter()
                .map(|(_, thread, _, key)| {
                    tab_cache
                        .board_measured_heights
                        .get(key)
                        .copied()
                        .unwrap_or_else(|| 220.0 + (thread.replies().len() as f32) * 130.0)
                })
                .collect();
            let target_vis_idx = visible_threads
                .iter()
                .position(|(_, thread, _, key)| {
                    scroll_plan.target_sub_path(*key).is_some()
                        || thread
                            .replies()
                            .iter()
                            .any(|r| scroll_plan.target_sub_path(r.no).is_some())
                })
                .or_else(|| {
                    visible_threads
                        .iter()
                        .position(|(idx, _, _, _)| *idx == session.focused_idx())
                });
            let vplan = scry_core::compute_virtual_stream_plan_with_params(
                &est_heights,
                (viewport.min.y - 12.0).max(0.0),
                viewport.height().max(240.0),
                target_vis_idx,
                scry_core::VirtualStreamPlanParams {
                    card_spacing: 12.0,
                    threshold: 4,
                    overscan_px: 600.0,
                    min_viewport_height: 240.0,
                    min_mounted_items: 4,
                    chunk_size: 2,
                },
            );

            let mut render_ranges: Vec<(f32, std::ops::Range<usize>)> = Vec::with_capacity(2);
            render_ranges.push((vplan.top_spacer_px, vplan.first_range.clone()));
            if let Some(second) = vplan.second_range.clone() {
                render_ranges.push((vplan.middle_spacer_px, second));
            }

            for (spacer_before_px, range) in render_ranges {
                if spacer_before_px > 0.5 {
                    ui.add_space(spacer_before_px + 12.0);
                }
                for vis_i in range {
                    let (idx, thread, op, card_item_key) = visible_threads[vis_i];
                    let card_start_y = ui.cursor().min.y;

                let is_focused = idx == session.focused_idx();
                let is_root_focused = is_focused && session.focused_nested_path().is_none();
                let is_matched = highlight_matches.contains(&idx);
                let thread_no = op.no;
                let eff_board = op.effective_board(board_code);
                let origin_badge_opt = is_multiboard.then(|| origin_board_badge(eff_board, scale));
                let open_title = format!("/{eff_board}/ - {}", op.tab_title());
                let is_you = session.is_you_post(op.no);
                let quotes_you = session.quotes_you_post(op);
                let filter_eval = crate::model::filter::evaluate_post_filter_rules(
                    op,
                    eff_board,
                    &core.compiled_filters,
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
                    && !session.is_filter_stub_expanded(op.no)
                {
                    let stub_resp = UniversalCard::new(idx, &p)
                        .id(egui_board_thread_card_id(tab_id, card_item_key))
                        .outer_width(Some(avail_stream_w))
                        .font_scale(scale)
                        .focused(is_root_focused)
                        .matched(is_matched)
                        .background_override(Some(p.bg_card))
                        .collapsed_stub(scry_core::CollapsedCardStubSpec::new(
                            crate::model::filter::format_post_stub_subject(op),
                            Some(std::borrow::Cow::Owned(reason)),
                        ))
                        .show(ui);
                    let measured_h = (ui.cursor().min.y - card_start_y - 12.0).max(24.0);
                    tab_cache.board_measured_heights.insert(card_item_key, measured_h);
                    if stub_resp.stub_toggle_clicked {
                        out_messages.push(Message::Board(BoardMessage::ThreadFocused(idx)));
                        out_messages.push(Message::Board(BoardMessage::ToggleFilterStub(op.no)));
                    } else if stub_resp.clicked {
                        out_messages.push(Message::Board(BoardMessage::ThreadFocused(idx)));
                    }
                    continue;
                }
                let is_comment_expanded = session.is_comment_expanded(op.no);
                let op_path = vec![op.no];
                let is_media_expanded = session.is_media_path_expanded(&op_path);
                let media_mode = if is_media_expanded {
                    MediaExpansionMode::Fit
                } else {
                    MediaExpansionMode::Thumbnail
                };

                let max_op_outer_w = match width_mode {
                    CardWidthMode::Expand => avail_stream_w,
                    CardWidthMode::Fixed | CardWidthMode::Tight => {
                        if max_card_width > 0.0 {
                            avail_stream_w.min(max_card_width.max(200.0))
                        } else {
                            avail_stream_w
                        }
                    }
                };
                let max_op_exp_h = (vp_h - 140.0).max(200.0);

                let file_info_lines = format_post_all_file_infos(op);
                let configured_media_items = configure_egui_post_media_items(
                    EguiPostMediaConfig {
                        tab_id: Some(tab_id),
                        repo: &core.repo,
                        is_private,
                        board_code: eff_board,
                        thread_no: op.no,
                        post: op,
                        current_path: &op_path,
                        expansion_mode: media_mode,
                        max_thumbnail_box: 175.0,
                        max_inner_width: (max_op_outer_w - 28.0).max(160.0),
                        max_expanded_height: max_op_exp_h,
                        col_gap: 12.0,
                        font_scale: scale,
                        extra_min_text_width: 0.0,
                        image_scaling_mode: ctx.image_scaling_mode,
                        for_screenshot: false,
                    },
                    session,
                );
                let media_specs: Vec<CardMediaSpec> = configured_media_items
                    .iter()
                    .map(|(_, m)| m.resolve_spec(snap.media))
                    .collect();
                let media_spec = media_specs.first().copied().unwrap_or(CardMediaSpec::None);
                let op_att_count = configured_media_items.len();
                let op_active_att_idx = session.active_attachment_at_path(&op_path, op_att_count);

                let replies_count = op.replies.unwrap_or(thread.replies().len() as u32);
                let images_count = op.images.unwrap_or(0);
                let stats_label = format!("💬 {replies_count}  🖼 {images_count}");

                let op_can_post = op
                    .site_id
                    .as_ref()
                    .map(|sid| core.site_supports_posting(sid))
                    .unwrap_or(tab_supports_posting);
                let delete_confirm_opt = if op_can_post {
                    session
                        .delete_confirm()
                        .filter(|dc| dc.post_no == op.no)
                } else {
                    None
                };

                let padding = CardPadding {
                    top: 12.0,
                    right: 12.0,
                    bottom: 12.0,
                    left: 12.0,
                };
                let body_cap = if op_max_h_setting > 0.0 && op_max_h_setting.is_finite() {
                    Some((op_max_h_setting * scale).round())
                } else {
                    None
                };

                let explicit_outer_w = match width_mode {
                    CardWidthMode::Expand => Some(avail_stream_w),
                    CardWidthMode::Fixed => Some(max_op_outer_w),
                    CardWidthMode::Tight => {
                        let clean_com = op.clean_com();
                        let leading: Vec<HeaderItemSpec<'_>> = origin_badge_opt
                            .as_ref()
                            .map(|b| vec![b.to_header_item_spec()])
                            .unwrap_or_default();
                        let trailing = [HeaderItemSpec {
                            label: Cow::Borrowed(stats_label.as_str()),
                            font_size: (11.0 * scale).round(),
                            horizontal_padding: 0.0,
                        }];
                        let right = [HeaderItemSpec {
                            label: Cow::Borrowed("Open Thread →"),
                            font_size: (12.0 * scale).round().max(8.0),
                            horizontal_padding: 16.0,
                        }];
                        let reply_avail_w = (avail_stream_w - 60.0).max(160.0);
                        let reply_padding = CardPadding {
                            top: 8.0,
                            right: 10.0,
                            bottom: 8.0,
                            left: 10.0,
                        };
                        let mut min_inner = 0.0_f32;
                        for reply in thread.replies() {
                            let r_you = session.is_you_post(reply.no);
                            let r_quotes_you = session.quotes_you_post(reply);
                            let r_media_path = vec![reply.no];
                            let r_mode = if session.is_media_path_expanded(&r_media_path) {
                                MediaExpansionMode::Fit
                            } else {
                                MediaExpansionMode::Thumbnail
                            };
                            let r_finfo_lines = format_post_all_file_infos(reply);
                            let r_media_specs: Vec<CardMediaSpec> = configure_egui_post_media_items(
                                EguiPostMediaConfig {
                                    tab_id: Some(tab_id),
                                    repo: &core.repo,
                                    is_private,
                                    board_code: reply.effective_board(eff_board),
                                    thread_no: op.no,
                                    post: reply,
                                    current_path: &r_media_path,
                                    expansion_mode: r_mode,
                                    max_thumbnail_box: 90.0,
                                    max_inner_width: (reply_avail_w - 24.0).max(140.0),
                                    max_expanded_height: max_op_exp_h,
                                    col_gap: 10.0,
                                    font_scale: scale,
                                    extra_min_text_width: 0.0,
                                    image_scaling_mode: ctx.image_scaling_mode,
                                    for_screenshot: false,
                                },
                                session,
                            )
                            .into_iter()
                            .map(|(_, m)| m.resolve_spec(snap.media))
                            .collect();
                            let r_media = r_media_specs.first().copied().unwrap_or(CardMediaSpec::None);
                            let r_com = reply.clean_com();
                            let reply_can_post = reply
                                .site_id
                                .as_ref()
                                .map(|sid| core.site_supports_posting(sid))
                                .unwrap_or(tab_supports_posting);
                            let r_spec = build_post_universal_card_spec(PostCardSpecParams {
                                post: reply,
                                font_scale: scale,
                                is_compact: false,
                                padding: reply_padding,
                                number_prefix: "↳ #",
                                has_number_button: reply_can_post,
                                has_select_button: false,
                                has_delete_button: false,
                                is_you: r_you,
                                quotes_you: r_quotes_you,
                                is_matched: false,
                                show_op_badge: false,
                                show_sticky_badge: false,
                                show_deleted_badge: false,
                                timestamp_display_mode,
                                leading_header_items: &[],
                                trailing_header_items: &[],
                                right_header_items: &[],
                                show_file_info: true,
                                file_info_override: Some(
                                    r_finfo_lines.first().map(|s| Cow::Borrowed(s.as_str())),
                                ),
                                has_delete_bar: false,
                                media: r_media,
                                show_subject_when_compact: false,
                                replies_count: 0,
                                sample_reply_label: None,
                                clean_comment: r_com.as_deref(),
                                you_posts: Some(session.you_posts()),
                                body_max_collapsed_height: None,
                                is_body_expanded: false,
                                footer_min_width: 0.0,
                                extra_children_height: 0.0,
                                min_inner_width: 0.0,
                            });
                            let r_spec = if r_media_specs.len() >= 2 {
                                r_spec.with_media_items(r_media_specs)
                            } else {
                                r_spec
                            };
                            let r_outer = compute_egui_card_width(
                                ui.ctx(),
                                &r_spec,
                                reply_avail_w,
                                max_card_width,
                            )
                            .min(reply_avail_w);
                            min_inner = min_inner.max(r_outer + 28.0);
                        }
                        let spec = build_post_universal_card_spec(PostCardSpecParams {
                            post: op,
                            font_scale: scale,
                            is_compact: false,
                            padding,
                            number_prefix: "#",
                            has_number_button: op_can_post,
                            has_select_button: false,
                            has_delete_button: op_can_post,
                            is_you,
                            quotes_you,
                            is_matched,
                            show_op_badge: false,
                            show_sticky_badge: true,
                            show_deleted_badge: false,
                            timestamp_display_mode,
                            leading_header_items: &leading,
                            trailing_header_items: &trailing,
                            right_header_items: &right,
                            show_file_info: true,
                            file_info_override: Some(
                                file_info_lines.first().map(|s| Cow::Borrowed(s.as_str())),
                            ),
                            has_delete_bar: delete_confirm_opt.is_some(),
                            media: media_spec,
                            show_subject_when_compact: false,
                            replies_count: 0,
                            sample_reply_label: None,
                            clean_comment: clean_com.as_deref(),
                            you_posts: Some(session.you_posts()),
                            body_max_collapsed_height: body_cap,
                            is_body_expanded: is_comment_expanded,
                            footer_min_width: 0.0,
                            extra_children_height: 0.0,
                            min_inner_width: min_inner,
                        });
                        let spec = if media_specs.len() >= 2 {
                            spec.with_media_items(media_specs)
                        } else {
                            spec
                        };
                        Some(
                            compute_egui_card_width(ui.ctx(), &spec, avail_stream_w, max_card_width)
                                .min(avail_stream_w),
                        )
                    }
                };

                let semantic_border = if is_you {
                    Some((p.accent_green, 2.0))
                } else if quotes_you {
                    Some((p.accent_orange, 2.0))
                } else if is_highlighted_by_filter {
                    Some((p.match_highlight, 1.5))
                } else {
                    None
                };

                type BoardReplySlotEntry = (u64, Vec<u64>, CardSlotRects, Vec<egui::Rect>);
                let msg_cell: RefCell<Vec<Message>> = RefCell::new(Vec::new());
                let reply_rects: RefCell<Vec<BoardReplySlotEntry>> = RefCell::new(Vec::new());

                let resp = {
                    let msg_ref = &msg_cell;
                    let rrects_ref = &reply_rects;
                    let comment_cache = &tab_cache.rich_comments;
                    let s_body = (13.0 * scale).round();
                    let s_meta = (12.0 * scale).round();
                    let board_owned = eff_board.to_string();
                    let board_owned_right = eff_board.to_string();
                    let open_title_right = open_title.clone();
                    let origin_pill_lbl = origin_badge_opt.map(|b| b.label.into_owned());

                    let mut card = UniversalCard::new(idx, &p)
                        .id(egui_board_thread_card_id(tab_id, card_item_key))
                        .padding(padding)
                        .outer_width(explicit_outer_w)
                        .font_scale(scale)
                        .focused(is_root_focused)
                        .matched(is_matched)
                        .semantic_border(semantic_border)
                        .background_override(Some(p.bg_card))
                        .expanded_filter_stub(is_stub_rule)
                        .sense_click(true)
                        .sense_middle_click(true);

                    let _ = stats_label;
                    card = card.header_left(move |ui| {
                        ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
                        if let Some(ref origin_lbl) = origin_pill_lbl {
                            let (bf, bh) = post_badge_metrics(scale);
                            let _ = scry_egui::universal_card_colored_pill(
                                ui,
                                origin_lbl,
                                bf,
                                egui::vec2(bh * 0.5, 1.0),
                                3,
                                p.bg_card_alt,
                                Stroke::new(1.0, p.border_subtle),
                                p.text_secondary,
                            );
                        }
                        let num_col = if is_root_focused {
                            p.accent
                        } else {
                            p.text_muted
                        };
                        if op_can_post {
                            let num_lbl = egui::Label::new(
                                RichText::new(format!("#{}", op.no))
                                    .size(s_body)
                                    .color(num_col),
                            )
                            .selectable(true)
                            .sense(egui::Sense::click());
                            let nresp = ui.add(num_lbl);
                            if nresp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            if nresp.clicked() {
                                mark_card_pointer_consumed(ui.ctx());
                                if let Ok(mut g) = msg_ref.try_borrow_mut() {
                                    g.push(Message::Board(BoardMessage::QuotePost {
                                        thread_no: op.no,
                                        post_no: op.no,
                                    }));
                                }
                            }
                        } else {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("#{}", op.no))
                                        .size(s_body)
                                        .color(num_col),
                                )
                                .selectable(true),
                            );
                        }

                        if is_you {
                            let (bf, bh) = post_badge_metrics(scale);
                            ui.spacing_mut().button_padding = egui::vec2(bh * 0.5, 1.0);
                            let btn = egui::Button::new(
                                RichText::new("(You)")
                                    .size(bf)
                                    .color(contrast_text_on_color(&p, p.accent_green)),
                            )
                            .small()
                            .fill(p.accent_green)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(3));
                            if ui.add(btn).clicked() {
                                mark_card_pointer_consumed(ui.ctx());
                                if let Ok(mut g) = msg_ref.try_borrow_mut() {
                                    g.push(Message::Board(BoardMessage::TogglePostYou(op.no)));
                                }
                            }
                        } else if quotes_you {
                            render_scaled_status_pill(
                                ui,
                                "↩ (You)",
                                scale,
                                p.accent_orange,
                                contrast_text_on_color(&p, p.accent_orange),
                            );
                        }

                        if op.is_sticky() {
                            let fg = contrast_text_on_color(&p, p.accent_orange);
                            egui::Frame::new()
                                .fill(p.accent_orange)
                                .corner_radius(CornerRadius::same(3))
                                .inner_margin(Margin::symmetric(5, 1))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 3.0;
                                        scry_egui::icons::egui_icon(
                                            ui,
                                            scry_core::IconId::Thumbtack,
                                            (9.5 * scale).round(),
                                            fg,
                                        );
                                        ui.label(
                                            RichText::new("Sticky")
                                                .size((10.0 * scale).round())
                                                .strong()
                                                .color(fg),
                                        );
                                    });
                                });
                        }

                        if op.flag_ref().is_some() || op.country.is_some() {
                            render_post_flag_badge(
                                ui,
                                Some(tab_id),
                                &core.repo,
                                is_private,
                                snap.media,
                                op,
                                scale,
                                core.settings.show_flag_names,
                                &p,
                            );
                        }

                        ui.label(
                            RichText::new(op.clean_name())
                                .size(s_body)
                                .color(p.text_secondary),
                        );
                        if let Some(ref trip) = op.trip {
                            ui.label(RichText::new(trip).size(s_body).color(p.accent_green));
                        }
                        if let Some(now) = crate::core::geometry::format_chan_post_timestamp(
                            op,
                            timestamp_display_mode,
                        ) {
                            ui.label(RichText::new(now).size(s_meta).color(p.text_muted));
                        }
                        scry_egui::icons::egui_icon_label(
                            ui,
                            scry_core::IconId::Comment,
                            10.5,
                            p.text_muted,
                            &replies_count.to_string(),
                            11.0,
                            p.text_muted,
                        );
                        scry_egui::icons::egui_icon_label(
                            ui,
                            scry_core::IconId::Image,
                            10.5,
                            p.text_muted,
                            &images_count.to_string(),
                            11.0,
                            p.text_muted,
                        );
                    });

                    card = card.header_right(move |ui| {
                        ui.spacing_mut().button_padding = egui::vec2(7.0, 2.0);
                        let open_btn = egui::Button::new(
                            RichText::new("Open Thread →")
                                .size((12.0 * scale).round().max(8.0))
                                .color(p.text_primary),
                        )
                        .small()
                        .fill(p.bg_input)
                        .stroke(Stroke::new(1.0, p.border_color))
                        .corner_radius(CornerRadius::same(4));
                        let oresp = ui.add(open_btn);
                        if oresp.clicked() {
                            mark_card_pointer_consumed(ui.ctx());
                            if let Ok(mut g) = msg_ref.try_borrow_mut() {
                                g.push(Message::Board(BoardMessage::OpenThread {
                                    board_code: board_owned_right.clone(),
                                    thread_no,
                                    title: open_title_right.clone(),
                                }));
                            }
                        } else if oresp.middle_clicked() {
                            mark_middle_press_consumed(ui.ctx());
                            if let Ok(mut g) = msg_ref.try_borrow_mut() {
                                g.push(Message::Board(BoardMessage::OpenThreadBackground {
                                    board_code: board_owned_right,
                                    thread_no,
                                    title: open_title_right,
                                }));
                            }
                        }

                        if op_can_post && is_you && !op.is_deleted() {
                            let del_resp = scry_egui::icons::egui_ghost_icon_button(
                                ui,
                                scry_core::IconId::Trash,
                                11.0,
                                &p,
                                None,
                                "Delete Post",
                            );
                            if del_resp.clicked() {
                                mark_card_pointer_consumed(ui.ctx());
                                if let Ok(mut g) = msg_ref.try_borrow_mut() {
                                    g.push(Message::Board(BoardMessage::OpenDeletePost {
                                        thread_no: op.no,
                                        post_no: op.no,
                                    }));
                                }
                            }
                        }
                    });

                    if let Some(confirm) = delete_confirm_opt {
                        card = card.push_sub_header(move |ui| {
                            let mut tmp = Vec::new();
                            super::quick_reply::render_delete_confirmation_bar(
                                ui, confirm, &p, &mut tmp,
                            );
                            if !tmp.is_empty()
                                && let Ok(mut g) = msg_ref.try_borrow_mut()
                            {
                                g.extend(tmp);
                            }
                        });
                    }

                    for finfo in file_info_lines {
                        card = card.push_sub_header(move |ui| {
                            ui.label(
                                RichText::new(finfo)
                                    .size((11.0 * scale).round())
                                    .color(p.text_muted),
                            );
                        });
                    }

                    for (att_idx, cm) in configured_media_items {
                        let push_down = cm.should_push_down(snap.media);
                        let is_active =
                            op_att_count >= 2 && is_root_focused && op_active_att_idx == att_idx;
                        card = card.push_media_item(push_down, is_active, move |ui| {
                            let m_resp = show_egui_post_media(ui, cm, snap.media, &p);
                            if m_resp.toggle_expand_clicked
                                && let Ok(mut g) = msg_ref.try_borrow_mut()
                            {
                                g.push(Message::Board(BoardMessage::ToggleExpandAttachment {
                                    post_no: op.no,
                                    attachment_idx: att_idx,
                                }));
                            }
                        });
                    }

                    if let Some(sub) = op.clean_sub().filter(|s| !s.is_empty()) {
                        card = card.heading(sub, None);
                    }

                    if let Some(raw_com) = op.com.as_deref() {
                        let path_for_com = op_path.clone();
                        let com_id = egui_post_comment_id(tab_id, &path_for_com);
                        let cap_px = body_cap.unwrap_or(f32::INFINITY);
                        let enable_math_tags = core.repo.board_has_math_tags(is_private, eff_board);
                        card = card.collapsible_body_with_labels(
                            Id::unique(("chan_egui_board_op_body", tab_id, op.no)),
                            cap_px,
                            is_comment_expanded,
                            ("▼ Show Full Post", "▲ Collapse Post"),
                            move |ui| {
                                if let Some(act) = render_selectable_rich_comment(
                                    ui,
                                    SelectableRichCommentParams {
                                        tab_id: None,
                                        comment_id: Some(com_id),
                                        cache: Some(comment_cache),
                                        raw_or_clean: raw_com,
                                        is_already_clean: false,
                                        you_posts: session.you_posts(),
                                        op_no: Some(op.no),
                                        clear_epoch: session.dirty_all_epoch(),
                                        search_highlight: session.active_highlight_matcher(),
                                        current_path: &path_for_com,
                                        base_font_size: 13.0,
                                        font_scale: scale,
                                        palette: &p,
                                        interactive_quotes: true,
                                        hint_mode: None,
                                        enable_math_tags,
                                        reveal_spoilers: false,
                                        hint_span_offset: 0,
                                    },
                                ) && let Ok(mut g) = msg_ref.try_borrow_mut()
                                {
                                    push_comment_interaction_message(act, &mut g);
                                }
                            },
                        );
                    }

                    let omitted_posts = op.omitted_posts.unwrap_or(0);
                    let omitted_images = op.omitted_images.unwrap_or(0);
                    let has_extra = omitted_posts > 0 || !thread.replies().is_empty();
                    if has_extra {
                        let open_title_omitted = open_title.clone();
                        card = card.extra_children(move |ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;
                            if omitted_posts > 0 {
                                let omitted_str = if omitted_images > 0 {
                                    format!(
                                        "… {omitted_posts} posts and {omitted_images} images omitted. Click to view."
                                    )
                                } else {
                                    format!("… {omitted_posts} posts omitted. Click to view.")
                                };
                                let btn = egui::Button::new(
                                    RichText::new(omitted_str)
                                        .size((11.0 * scale).round().max(8.0))
                                        .color(p.text_muted),
                                )
                                .fill(egui::Color32::TRANSPARENT)
                                .stroke(Stroke::NONE);
                                let o_resp = ui.add(btn);
                                if o_resp.clicked() {
                                    mark_card_pointer_consumed(ui.ctx());
                                    if let Ok(mut g) = msg_ref.try_borrow_mut() {
                                        g.push(Message::Board(BoardMessage::OpenThread {
                                            board_code: board_owned.clone(),
                                            thread_no,
                                            title: open_title_omitted,
                                        }));
                                    }
                                }
                            }

                            for reply in thread.replies() {
                                let mut tmp_msgs = Vec::new();
                                let (r_slots, r_media_rects) = render_board_preview_reply(
                                    ui,
                                    tab_id,
                                    core,
                                    session,
                                    is_private,
                                    tab_supports_posting,
                                    snap.media,
                                    comment_cache,
                                    &board_owned,
                                    op.no,
                                    idx,
                                    reply,
                                    vp_h,
                                    ctx,
                                    &mut tmp_msgs,
                                );
                                if let Ok(mut rr) = rrects_ref.try_borrow_mut() {
                                    rr.push((reply.no, vec![op.no, reply.no], r_slots, r_media_rects));
                                }
                                if !tmp_msgs.is_empty()
                                    && let Ok(mut g) = msg_ref.try_borrow_mut()
                                {
                                    g.extend(tmp_msgs);
                                }
                            }
                        });
                    }

                    card.show(ui)
                };

                out_messages.extend(msg_cell.into_inner());
                if resp.stub_toggle_clicked {
                    out_messages.push(Message::Board(BoardMessage::ToggleFilterStub(op.no)));
                }
                if resp.body_toggle_clicked {
                    out_messages.push(Message::Board(BoardMessage::ToggleExpandComment(op.no)));
                }
                if let Some(att_idx) = resp.attachment_clicked {
                    out_messages.push(Message::Board(BoardMessage::ThreadFocused(idx)));
                    out_messages.push(Message::Board(BoardMessage::SelectAttachment {
                        post_no: op.no,
                        attachment_idx: att_idx,
                    }));
                } else if resp.clicked {
                    out_messages.push(Message::Board(BoardMessage::ThreadFocused(idx)));
                }
                if resp.middle_clicked {
                    out_messages.push(Message::Board(BoardMessage::OpenThreadBackground {
                        board_code: eff_board.to_string(),
                        thread_no,
                        title: open_title,
                    }));
                }

                let target_att_idx = scroll_plan.target_media_attachment_index();
                if let Some(sub_path) = scroll_plan.target_sub_path(card_item_key).cloned() {
                    if let Some(ref sp) = sub_path
                        && let Some((r_slots, r_media_rects)) = reply_rects
                            .borrow()
                            .iter()
                            .find(|(_, p_vec, _, _)| p_vec == sp)
                            .map(|(_, _, s, mr)| (*s, mr.clone()))
                    {
                        let r_media = r_media_rects
                            .get(target_att_idx)
                            .copied()
                            .or(r_slots.media_rect);
                        scroll_plan.record_aligned_slots(
                            r_slots.card_rect,
                            r_slots.body_rect,
                            r_media,
                        );
                    } else {
                        let card_slot_rect = if sub_path.is_some() {
                            resp.body_rect
                        } else {
                            resp.card_rect
                        };
                        let op_media = resp
                            .media_slot_rects
                            .get(target_att_idx)
                            .copied()
                            .or(resp.media_rect);
                        scroll_plan.record_aligned_slots(
                            card_slot_rect,
                            resp.body_rect,
                            op_media,
                        );
                    }
                } else {
                    let matched_reply = reply_rects
                        .borrow()
                        .iter()
                        .find(|(reply_no, _, _, _)| scroll_plan.target_sub_path(*reply_no).is_some())
                        .map(|(_, _, s, mr)| (*s, mr.clone()));
                    if let Some((r_slots, r_media_rects)) = matched_reply {
                        let r_media = r_media_rects
                            .get(target_att_idx)
                            .copied()
                            .or(r_slots.media_rect);
                        scroll_plan.record_aligned_slots(
                            r_slots.card_rect,
                            r_slots.body_rect,
                            r_media,
                        );
                    }
                }
                let measured_h = (ui.cursor().min.y - card_start_y - 12.0).max(24.0);
                tab_cache.board_measured_heights.insert(card_item_key, measured_h);
                }
            }
            if vplan.bottom_spacer_px > 0.5 {
                ui.add_space(vplan.bottom_spacer_px + 12.0);
            }
        });
        },
    );
    if surf.autoscroll_active {
        tab_cache.board_animating_until = 0.0;
    }

    let actual_vp = surf.viewport_rect;
    let actual_scroll_y = surf.scroll_y;
    let actual_content_h = surf.content_height;

    let is_animating_board = now_time < tab_cache.board_animating_until;
    if !is_animating_board
        && ((session.scroll_y() - actual_scroll_y).abs() >= 1.0
            || (session.viewport_width() - actual_vp.width()).abs() >= 1.0
            || (session.viewport_height() - actual_vp.height()).abs() >= 1.0)
    {
        out_messages.push(Message::Board(BoardMessage::Scrolled(StreamViewport {
            scroll_y: actual_scroll_y,
            viewport_y: actual_vp.min.y,
            viewport_width: actual_vp.width(),
            viewport_height: actual_vp.height(),
            grid_inner_width: None,
            content_height: actual_content_h,
            suppress_focus_clamp: surf.has_programmatic_target,
            clamped_focused_idx: None,
        })));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_board_preview_reply(
    ui: &mut Ui,
    tab_id: TabId,
    core: &ChanCore,
    session: &TabSession,
    is_private: bool,
    tab_supports_posting: bool,
    media_store: &MediaStore,
    comment_cache: &crate::egui_view::state::RichCommentCache,
    board_code: &str,
    thread_no: u64,
    thread_idx: usize,
    reply: &Post,
    vp_h: f32,
    ctx: &EguiViewContext<'_>,
    out_messages: &mut Vec<Message>,
) -> (CardSlotRects, Vec<egui::Rect>) {
    let p = ctx.palette;
    let scale = scry_core::post_font_scale(ctx.post_font_size);
    let s_body = (13.0 * scale).round();
    let s_meta = (12.0 * scale).round();
    let width_mode = core.settings.post_card_width_mode;
    let max_card_width = core.settings.effective_post_card_max_width();
    let timestamp_display_mode = ctx.timestamp_display_mode;

    let reply_card_path = vec![thread_no, reply.no];
    let reply_media_path = vec![reply.no];
    let is_reply_focused = session.focused_nested_path() == Some(reply_card_path.as_slice());
    let is_media_expanded = session.is_media_path_expanded(&reply_media_path);
    let media_mode = if is_media_expanded {
        MediaExpansionMode::Fit
    } else {
        MediaExpansionMode::Thumbnail
    };
    let is_you = session.is_you_post(reply.no);
    let quotes_you = session.quotes_you_post(reply);

    let mut slots_out = CardSlotRects {
        card_rect: egui::Rect::NOTHING,
        body_rect: egui::Rect::NOTHING,
        media_rect: None,
    };
    let mut media_rects_out = Vec::new();
    ui.horizontal_top(|ui| {
        ui.add_space(28.0);
        let avail_w = ui.available_width().max(160.0);
        let max_outer_w = match width_mode {
            CardWidthMode::Expand => avail_w,
            CardWidthMode::Fixed | CardWidthMode::Tight => {
                if max_card_width > 0.0 {
                    avail_w.min(max_card_width.max(200.0))
                } else {
                    avail_w
                }
            }
        };
        let max_exp_h = (vp_h - 140.0).max(200.0);

        let file_info_lines = format_post_all_file_infos(reply);
        let configured_media_items = configure_egui_post_media_items(
            EguiPostMediaConfig {
                tab_id: Some(tab_id),
                repo: &core.repo,
                is_private,
                board_code,
                thread_no,
                post: reply,
                current_path: &reply_media_path,
                expansion_mode: media_mode,
                max_thumbnail_box: 90.0,
                max_inner_width: (max_outer_w - 24.0).max(140.0),
                max_expanded_height: max_exp_h,
                col_gap: 10.0,
                font_scale: scale,
                extra_min_text_width: 0.0,
                image_scaling_mode: ctx.image_scaling_mode,
                for_screenshot: false,
            },
            session,
        );
        let media_specs: Vec<CardMediaSpec> = configured_media_items
            .iter()
            .map(|(_, m)| m.resolve_spec(media_store))
            .collect();
        let media_spec = media_specs.first().copied().unwrap_or(CardMediaSpec::None);
        let reply_att_count = configured_media_items.len();
        let reply_active_att_idx =
            session.active_attachment_at_path(&reply_media_path, reply_att_count);

        let padding = CardPadding {
            top: 8.0,
            right: 10.0,
            bottom: 8.0,
            left: 10.0,
        };
        let reply_can_post = reply
            .site_id
            .as_ref()
            .map(|sid| core.site_supports_posting(sid))
            .unwrap_or(tab_supports_posting);
        let explicit_outer_w = match width_mode {
            CardWidthMode::Expand => Some(avail_w),
            CardWidthMode::Fixed => Some(max_outer_w),
            CardWidthMode::Tight => {
                let clean_com = reply.clean_com();
                let spec = build_post_universal_card_spec(PostCardSpecParams {
                    post: reply,
                    font_scale: scale,
                    is_compact: false,
                    padding,
                    number_prefix: "↳ #",
                    has_number_button: reply_can_post,
                    has_select_button: false,
                    has_delete_button: false,
                    is_you,
                    quotes_you,
                    is_matched: false,
                    show_op_badge: false,
                    show_sticky_badge: false,
                    show_deleted_badge: false,
                    timestamp_display_mode,
                    leading_header_items: &[],
                    trailing_header_items: &[],
                    right_header_items: &[],
                    show_file_info: true,
                    file_info_override: Some(
                        file_info_lines.first().map(|s| Cow::Borrowed(s.as_str())),
                    ),
                    has_delete_bar: false,
                    media: media_spec,
                    show_subject_when_compact: false,
                    replies_count: 0,
                    sample_reply_label: None,
                    clean_comment: clean_com.as_deref(),
                    you_posts: Some(session.you_posts()),
                    body_max_collapsed_height: None,
                    is_body_expanded: false,
                    footer_min_width: 0.0,
                    extra_children_height: 0.0,
                    min_inner_width: 0.0,
                });
                let spec = if media_specs.len() >= 2 {
                    spec.with_media_items(media_specs)
                } else {
                    spec
                };
                Some(compute_egui_card_width(ui.ctx(), &spec, avail_w, max_card_width).min(avail_w))
            }
        };

        let msg_cell: RefCell<Vec<Message>> = RefCell::new(Vec::new());
        let resp = {
            let msg_ref = &msg_cell;
            let mut card = UniversalCard::new(0, &p)
                .id(egui_nested_post_card_id(tab_id, &reply_card_path))
                .padding(padding)
                .outer_width(explicit_outer_w)
                .font_scale(scale)
                .focused(is_reply_focused)
                .background_override(Some(scry_egui::nested_card_surface(&p, false)))
                .sense_click(true);

            card = card.header_left(move |ui| {
                ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
                let reply_num_color = if is_reply_focused {
                    p.accent
                } else {
                    p.text_muted
                };
                let mut num_lbl = egui::Label::new(
                    RichText::new(format!("↳ #{}", reply.no))
                        .size(s_body)
                        .color(reply_num_color),
                )
                .selectable(true);
                if reply_can_post {
                    num_lbl = num_lbl.sense(egui::Sense::click());
                }
                let num_resp = ui.add(num_lbl);
                if reply_can_post {
                    if num_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if num_resp.clicked() {
                        mark_card_pointer_consumed(ui.ctx());
                        if let Ok(mut g) = msg_ref.try_borrow_mut() {
                            g.push(Message::Board(BoardMessage::QuotePost {
                                thread_no,
                                post_no: reply.no,
                            }));
                        }
                    }
                }
                if is_you {
                    render_scaled_status_pill(
                        ui,
                        "(You)",
                        scale,
                        p.accent_green,
                        contrast_text_on_color(&p, p.accent_green),
                    );
                } else if quotes_you {
                    render_scaled_status_pill(
                        ui,
                        "↩ (You)",
                        scale,
                        p.accent_orange,
                        contrast_text_on_color(&p, p.accent_orange),
                    );
                }
                if reply.flag_ref().is_some() || reply.country.is_some() {
                    render_post_flag_badge(
                        ui,
                        Some(tab_id),
                        &core.repo,
                        is_private,
                        media_store,
                        reply,
                        scale,
                        core.settings.show_flag_names,
                        &p,
                    );
                }
                ui.label(
                    RichText::new(reply.clean_name())
                        .size(s_body)
                        .color(p.text_secondary),
                );
                if let Some(ref trip) = reply.trip {
                    ui.label(RichText::new(trip).size(s_body).color(p.accent_green));
                }
                if let Some(now) = crate::core::geometry::format_chan_post_timestamp(
                    reply,
                    timestamp_display_mode,
                ) {
                    ui.label(RichText::new(now).size(s_meta).color(p.text_muted));
                }
            });

            for finfo in file_info_lines {
                card = card.push_sub_header(move |ui| {
                    ui.label(
                        RichText::new(finfo)
                            .size((11.0 * scale).round())
                            .color(p.text_muted),
                    );
                });
            }

            for (att_idx, cm) in configured_media_items {
                let push_down = cm.should_push_down(media_store);
                let is_active =
                    reply_att_count >= 2 && is_reply_focused && reply_active_att_idx == att_idx;
                card = card.push_media_item(push_down, is_active, move |ui| {
                    let m_resp = show_egui_post_media(ui, cm, media_store, &p);
                    if m_resp.toggle_expand_clicked
                        && let Ok(mut g) = msg_ref.try_borrow_mut()
                    {
                        g.push(Message::Board(BoardMessage::ToggleExpandAttachment {
                            post_no: reply.no,
                            attachment_idx: att_idx,
                        }));
                    }
                });
            }

            if let Some(raw_com) = reply.com.as_deref() {
                let path_for_com = reply_media_path;
                let com_id = egui_post_comment_id(tab_id, &path_for_com);
                let enable_math_tags = core.repo.board_has_math_tags(is_private, board_code);
                card = card.body(move |ui| {
                    if let Some(act) = render_selectable_rich_comment(
                        ui,
                        SelectableRichCommentParams {
                            tab_id: None,
                            comment_id: Some(com_id),
                            cache: Some(comment_cache),
                            raw_or_clean: raw_com,
                            is_already_clean: false,
                            you_posts: session.you_posts(),
                            op_no: Some(reply.op_no()),
                            clear_epoch: session.dirty_all_epoch(),
                            search_highlight: session.active_highlight_matcher(),
                            current_path: &path_for_com,
                            base_font_size: 13.0,
                            font_scale: scale,
                            palette: &p,
                            interactive_quotes: true,
                            hint_mode: None,
                            enable_math_tags,
                            reveal_spoilers: false,
                            hint_span_offset: 0,
                        },
                    ) && let Ok(mut g) = msg_ref.try_borrow_mut()
                    {
                        push_comment_interaction_message(act, &mut g);
                    }
                });
            }

            card.show(ui)
        };

        out_messages.extend(msg_cell.into_inner());
        if let Some(att_idx) = resp.attachment_clicked {
            out_messages.push(Message::Board(BoardMessage::ReplyFocused {
                thread_idx,
                path: reply_card_path,
            }));
            out_messages.push(Message::Board(BoardMessage::SelectAttachment {
                post_no: reply.no,
                attachment_idx: att_idx,
            }));
        } else if resp.clicked {
            out_messages.push(Message::Board(BoardMessage::ReplyFocused {
                thread_idx,
                path: reply_card_path,
            }));
        }
        let active_media_rect = resp
            .media_slot_rects
            .get(reply_active_att_idx)
            .copied()
            .or(resp.media_rect);
        slots_out = CardSlotRects {
            card_rect: resp.card_rect,
            body_rect: resp.body_rect,
            media_rect: active_media_rect,
        };
        media_rects_out = resp.media_slot_rects;
    });

    (slots_out, media_rects_out)
}
