//! Imageboard `PostCard` and recursive `NestedReplyPath` inline reply renderer built on
//! [`scry_egui::UniversalCard`] and `ChanCore`'s canonical `PostCard` / `NestedReplyPath` spec
//! projector, honoring [`CardWidthMode`] (`Tight`, `Fixed`, `Expand`), `#post_no` quote-insert
//! links, selection checkboxes, `(You)`/`↩ (You)`/`OP`/`Sticky`/`Deleted` status badges,
//! country flags, file-info sub-headers, wrapped `>>quote` backlink pills, `Thumbnail ↔ Fit ↔ 1:1`
//! media expansion, and `for_screenshot` chrome suppression.

use std::cell::RefCell;
use std::collections::HashMap;

use scry_core::{
    CardMediaSpec, CardPadding, CardWidthMode, ImageScalingMode, MediaExpansionMode, TabId,
};
use scry_egui::{
    AppPalette, CardSlotRects, UniversalCard, UniversalCardResponse, compute_egui_card_width,
    contrast_text_on_color, mark_card_pointer_consumed, mark_middle_press_consumed,
    note_inner_response_consumption, show_nested_card_rail, universal_card_colored_pill,
    universal_card_select_checkbox_toggled,
};
use scry_plugin_sdk::MediaStore;
use egui::{CornerRadius, CursorIcon, PointerButton, RichText, Stroke, Ui};

use crate::core::geometry::{
    NestedStatusKind, PostBadgeKind, PostCardSpecParams, ProjectedNestedKind, ProjectedNestedReply,
    build_post_universal_card_spec, build_projected_nested_post_spec, format_post_all_file_infos,
    post_badge_metrics, project_post_status_badges, project_stream_nested_replies,
    source_thread_badge_for_site,
};
use crate::core::{Message, PostStreamMessage};
use crate::egui_view::media::{
    EguiPostMediaConfig, configure_egui_attachment_media, configure_egui_post_media_items,
    render_post_flag_badge, show_egui_post_media,
};
use crate::egui_view::rich_comment::CommentSpanInteraction;
use crate::egui_view::state::RichCommentCache;
use crate::egui_view::{
    egui_nested_post_card_id, egui_post_backlink_id, egui_post_card_id, egui_post_comment_id,
    egui_post_number_id,
};
use crate::model::api::post::{Post, QuoteTarget, format_post_key_display};
use crate::model::draft::DeleteConfirmationState;
use crate::model::repository::ChanRepository;
use crate::model::session::{PostStream, StreamIndexData, TabSession};

pub type NestedSlotEntry = (u64, Option<Vec<u64>>, CardSlotRects, Vec<egui::Rect>);

/// Renders wrapped `Replies: >>12345 ...` backlink pills with `(You)` orange highlighting,
/// left-click inline reply nesting, and right-click `StreamJumpList` jump-to-post.
#[allow(clippy::too_many_arguments)]
pub fn render_reply_backlink_pills(
    ui: &mut Ui,
    tab_id: Option<TabId>,
    replies: &[u64],
    current_path: &[u64],
    you_posts: &HashMap<u64, String>,
    pill_bg: egui::Color32,
    font_size: f32,
    palette: &AppPalette,
    for_screenshot: bool,
    hint_mode: Option<&scry_core::HintModeState>,
) -> Option<CommentSpanInteraction> {
    if replies.is_empty() {
        return None;
    }
    let p = *palette;
    let mut out_action = None;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(5.0, 4.0);
        ui.add(
            egui::Label::new(RichText::new("Replies:").size(font_size).color(p.text_muted))
                .selectable(false),
        );

        let path_key = (!for_screenshot)
            .then_some(hint_mode)
            .flatten()
            .filter(|h| h.active)
            .map(|_| crate::core::plugin::chan_hint_path_key(current_path));
        let immediate_parent_no = crate::core::quote_hover::chan_immediate_parent_no(current_path);
        for &reply_no in replies {
            if let Some(ref pk) = path_key
                && let Some(badge) =
                    hint_mode.and_then(|hm| hm.badge_for(&format!("chan:backlink:{pk}:{reply_no}")))
            {
                scry_egui::hint_mode::ui_inline_hint_badge(ui, badge, palette);
            }
            let is_you_reply = you_posts.contains_key(&reply_no);
            let is_parent_ref = immediate_parent_no == Some(reply_no);
            let display_reply = format_post_key_display(reply_no);
            let label_str = if is_you_reply {
                format!(">>{display_reply} (You)")
            } else {
                format!(">>{display_reply}")
            };
            let fg = if is_you_reply {
                p.accent_orange
            } else {
                p.accent
            };

            let pad = egui::vec2(5.0, 2.0);
            let galley = if is_parent_ref {
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    &label_str,
                    0.0,
                    egui::TextFormat {
                        font_id: egui::FontId::proportional(font_size.max(8.0)),
                        color: fg,
                        underline: Stroke::new(1.0, fg),
                        extra_letter_spacing: 0.25,
                        ..Default::default()
                    },
                );
                ui.fonts_mut(|f| f.layout_job(job))
            } else {
                ui.fonts_mut(|f| {
                    f.layout_no_wrap(
                        label_str,
                        egui::FontId::proportional(font_size.max(8.0)),
                        fg,
                    )
                })
            };
            let desired_size = galley.size() + pad * 2.0;
            let (pill_rect, _) = ui.allocate_exact_size(desired_size, egui::Sense::hover());

            let rest_border = if is_you_reply {
                p.accent_orange
            } else {
                p.border_subtle
            };
            if for_screenshot {
                if ui.is_rect_visible(pill_rect) {
                    ui.painter().rect(
                        pill_rect,
                        CornerRadius::same(3),
                        pill_bg,
                        Stroke::new(1.0, rest_border),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().galley(pill_rect.min + pad, galley, fg);
                }
            } else {
                let btn_id = egui_post_backlink_id(tab_id, current_path, reply_no);
                let resp = ui.interact(pill_rect, btn_id, egui::Sense::click());
                if ui.is_rect_visible(pill_rect) {
                    let bg = if resp.hovered() {
                        p.bg_card_hover
                    } else {
                        pill_bg
                    };
                    let border = if resp.hovered() {
                        p.accent
                    } else {
                        rest_border
                    };
                    ui.painter().rect(
                        pill_rect,
                        CornerRadius::same(3),
                        bg,
                        Stroke::new(1.0, border),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().galley(pill_rect.min + pad, galley, fg);
                }
                ui.ctx().data_mut(|d| d.insert_temp(btn_id, pill_rect));

                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    if let Some(pos) = ui.input(|i| i.pointer.hover_pos())
                        && let Some(tid) = tab_id
                    {
                        let origin_keys =
                            crate::egui_view::egui_chan_hover_origin_keys(current_path);
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(
                                crate::egui_view::egui_chan_hover_preview_slot_id(tid),
                                scry_egui::EguiQuoteHoverHit {
                                    target_key: crate::core::quote_hover::chan_local_quote_hover_key(
                                        reply_no,
                                    ),
                                    origin_keys,
                                    pointer_pos: pos,
                                },
                            );
                        });
                    }
                }
                if resp.clicked() {
                    mark_card_pointer_consumed(ui.ctx());
                    out_action = Some(CommentSpanInteraction::QuoteLeftClick {
                        path: current_path.to_vec(),
                        target: QuoteTarget::Local(reply_no),
                    });
                } else if resp.secondary_clicked() {
                    mark_card_pointer_consumed(ui.ctx());
                    out_action = Some(CommentSpanInteraction::QuoteRightClick {
                        path: current_path.to_vec(),
                        target: QuoteTarget::Local(reply_no),
                    });
                } else if resp.hovered()
                    && ui.ctx().input(|i| {
                        i.pointer.button_pressed(PointerButton::Primary)
                            || i.pointer.button_pressed(PointerButton::Secondary)
                    })
                {
                    mark_card_pointer_consumed(ui.ctx());
                }
            }
        }
    });

    out_action
}

/// Shared read-only rendering parameters for `PostStream` cards and recursive nested reply cards.
#[derive(Clone, Copy)]
pub struct StreamCardEnv<'a> {
    pub tab_id: Option<TabId>,
    pub is_container: bool,
    pub repo: &'a ChanRepository,
    pub is_private: bool,
    pub supports_posting: bool,
    pub media_store: &'a MediaStore,
    pub session: &'a TabSession,
    pub stream: &'a PostStream<'a>,
    pub stream_index: &'a StreamIndexData,
    pub palette: &'a AppPalette,
    pub font_scale: f32,
    pub width_mode: CardWidthMode,
    pub max_card_width: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub image_scaling_mode: ImageScalingMode,
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub show_flag_names: bool,
    pub hint_mode: Option<&'a scry_core::HintModeState>,
    pub for_screenshot: bool,
}

impl<'a> StreamCardEnv<'a> {
    /// Returns `true` when `post`'s originating `ChanSite` supports posting/replying/deleting.
    pub fn post_supports_posting(&self, post: &Post) -> bool {
        post.site_id
            .as_ref()
            .map(|sid| self.repo.resolve_site(sid).supports_posting())
            .unwrap_or(self.supports_posting)
    }

    pub fn effective_max_outer_width(&self, avail_stream_w: f32) -> f32 {
        match self.width_mode {
            CardWidthMode::Expand => avail_stream_w,
            CardWidthMode::Fixed | CardWidthMode::Tight => {
                if self.max_card_width > 0.0 {
                    avail_stream_w.min(self.max_card_width.max(200.0))
                } else {
                    avail_stream_w
                }
            }
        }
    }
}

/// Renders a single root `PostCard` (and any recursive `NestedReplyPath` inline reply children)
/// in a `Thread` or `PluginMerged` `Container` stream.
#[allow(clippy::too_many_arguments)]
pub fn render_stream_post_card(
    ui: &mut Ui,
    env: StreamCardEnv<'_>,
    post: &Post,
    idx: usize,
    board_code: &str,
    thread_no: u64,
    is_matched: bool,
    comment_cache: Option<&RichCommentCache>,
    nested_slot_sink: &mut Vec<NestedSlotEntry>,
    out_messages: &mut Vec<Message>,
) -> UniversalCardResponse {
    let p = *env.palette;
    let scale = env.font_scale.clamp(0.5, 3.0);
    let s_body = (13.0 * scale).round();
    let s_meta = (12.0 * scale).round();
    let for_screenshot = env.for_screenshot;
    let post_key = post.stream_key();
    let current_path = vec![post_key];

    let is_focused = !for_screenshot
        && idx == env.session.focused_idx()
        && env.session.focused_nested_path().is_none();
    let show_matched = !for_screenshot && is_matched;
    let is_you = env.session.is_post_you(board_code, post);
    let quotes_you = env.session.post_quotes_you(board_code, post);
    let is_selected = !for_screenshot && env.session.is_post_selected(post_key);
    let vis = env.session.cached_or_default_stream_visibility();
    let stub_reason = vis.collapsed_stub_reasons.get(&post_key);
    let is_highlighted_by_filter = vis.highlighted_post_keys.contains(&post_key);

    let avail_stream_w = ui.available_width().max(200.0);
    let max_outer_w = env.effective_max_outer_width(avail_stream_w);
    if !for_screenshot
        && let Some(reason) = stub_reason
        && !env.session.is_filter_stub_expanded(post_key)
    {
        let stub_spec = scry_core::CollapsedCardStubSpec::new(
            crate::model::filter::format_post_stub_subject(post),
            Some(std::borrow::Cow::Borrowed(reason.as_str())),
        );
        let stub_u_spec = scry_core::UniversalCardSpec::from_collapsed_stub(
            &stub_spec,
            scale,
            CardPadding {
                top: 6.0,
                right: 12.0,
                bottom: 6.0,
                left: 12.0,
            },
            show_matched,
        );
        let stub_outer_w = match env.width_mode {
            CardWidthMode::Expand => Some(avail_stream_w),
            CardWidthMode::Fixed => Some(max_outer_w),
            CardWidthMode::Tight => Some(
                compute_egui_card_width(ui.ctx(), &stub_u_spec, avail_stream_w, env.max_card_width)
                    .min(avail_stream_w),
            ),
        };
        let mut stub_card = UniversalCard::new(idx, &p)
            .outer_width(stub_outer_w)
            .font_scale(scale)
            .focused(is_focused)
            .matched(show_matched)
            .collapsed_stub(stub_spec);
        if let Some(tid) = env.tab_id {
            stub_card = stub_card.id(egui_post_card_id(tid, post_key));
        }
        let resp = stub_card.show(ui);
        if resp.stub_toggle_clicked {
            out_messages.push(Message::PostStream(PostStreamMessage::PostFocused(idx)));
            out_messages.push(Message::PostStream(PostStreamMessage::ToggleFilterStub(
                post_key,
            )));
        } else if resp.clicked {
            out_messages.push(Message::PostStream(PostStreamMessage::PostFocused(idx)));
        }
        return resp;
    }

    let semantic_border = if is_you {
        Some((p.accent_green, 2.0))
    } else if quotes_you {
        Some((p.accent_orange, 2.0))
    } else if is_highlighted_by_filter {
        Some((p.match_highlight, 1.5))
    } else {
        None
    };

    let max_inner_w = (max_outer_w - 28.0).max(160.0);
    let max_exp_h = (env.viewport_height - 140.0).max(120.0);
    let max_thumb_box = if env.is_container { 175.0 } else { 200.0 };
    let media_mode: MediaExpansionMode = env.session.media_expansion_mode_at_path(&current_path);

    let file_info_lines = format_post_all_file_infos(post);
    let configured_media_items = configure_egui_post_media_items(
        EguiPostMediaConfig {
            tab_id: env.tab_id,
            repo: env.repo,
            is_private: env.is_private,
            board_code,
            thread_no,
            post,
            current_path: &current_path,
            expansion_mode: media_mode,
            max_thumbnail_box: max_thumb_box,
            max_inner_width: max_inner_w,
            max_expanded_height: max_exp_h,
            col_gap: 12.0,
            font_scale: scale,
            extra_min_text_width: 0.0,
            image_scaling_mode: env.image_scaling_mode,
            for_screenshot,
        },
        env.session,
    );
    let media_specs: Vec<CardMediaSpec> = configured_media_items
        .iter()
        .map(|(_, m)| m.resolve_spec(env.media_store))
        .collect();
    let media_spec = media_specs.first().copied().unwrap_or(CardMediaSpec::None);
    let att_count = configured_media_items.len();
    let active_att_idx = env
        .session
        .active_attachment_at_path(&current_path, att_count);

    let empty_replies = Vec::new();
    let replies_to_this = env
        .stream_index
        .replies_map
        .get(&post_key)
        .unwrap_or(&empty_replies);

    let projected_nested = project_stream_nested_replies(
        env.session,
        env.stream,
        env.stream_index,
        env.is_container,
        &current_path,
        for_screenshot,
    );
    let has_nested = !projected_nested.is_empty();

    let post_can_post = env.post_supports_posting(post);
    let delete_confirm_opt: Option<&DeleteConfirmationState> = if for_screenshot || !post_can_post {
        None
    } else {
        env.session
            .delete_confirm()
            .filter(|dc| dc.post_no == post.no)
    };

    let padding = CardPadding {
        top: 8.0,
        right: 12.0,
        bottom: 8.0,
        left: 12.0,
    };

    let explicit_outer_w = match env.width_mode {
        CardWidthMode::Expand => Some(avail_stream_w),
        CardWidthMode::Fixed => Some(max_outer_w),
        CardWidthMode::Tight => {
            let nested_min_w = if has_nested {
                let parent_max_inner = (avail_stream_w - 32.0).max(160.0);
                compute_projected_nested_min_inner_width(
                    ui.ctx(),
                    env,
                    &projected_nested,
                    parent_max_inner,
                )
            } else {
                0.0
            };
            let mut leading = Vec::new();
            if env.is_container {
                leading.push(
                    source_thread_badge_for_site(
                        post.site_id.as_ref(),
                        &env.repo.site().id,
                        board_code,
                        thread_no,
                        scale,
                    )
                    .to_header_item_spec(),
                );
            }
            let clean_com_str = env
                .stream_index
                .clean_comments
                .get(&post_key)
                .map(String::as_str);
            let spec = build_post_universal_card_spec(PostCardSpecParams {
                post,
                font_scale: scale,
                is_compact: false,
                padding,
                number_prefix: "#",
                has_number_button: !for_screenshot && post_can_post,
                has_select_button: !for_screenshot,
                has_delete_button: !for_screenshot && post_can_post,
                is_you,
                quotes_you,
                is_matched: show_matched,
                show_op_badge: true,
                show_sticky_badge: true,
                show_deleted_badge: true,
                timestamp_display_mode: env.timestamp_display_mode,
                leading_header_items: &leading,
                trailing_header_items: &[],
                right_header_items: &[],
                show_file_info: true,
                file_info_override: None,
                has_delete_bar: delete_confirm_opt.is_some(),
                media: media_spec,
                show_subject_when_compact: false,
                replies_count: replies_to_this.len(),
                sample_reply_label: None,
                clean_comment: clean_com_str,
                you_posts: Some(env.session.you_posts()),
                body_max_collapsed_height: None,
                is_body_expanded: false,
                footer_min_width: 0.0,
                extra_children_height: 0.0,
                min_inner_width: nested_min_w,
            });
            let spec = if media_specs.len() >= 2 {
                spec.with_media_items(media_specs)
            } else {
                spec
            };
            Some(
                compute_egui_card_width(ui.ctx(), &spec, avail_stream_w, env.max_card_width)
                    .min(avail_stream_w),
            )
        }
    };

    let msg_cell: RefCell<Vec<Message>> = RefCell::new(Vec::new());
    let slot_cell: RefCell<Vec<NestedSlotEntry>> = RefCell::new(Vec::new());

    let resp = {
        let msg_cell_ref = &msg_cell;
        let slot_cell_ref = &slot_cell;

        let mut card = UniversalCard::new(idx, &p)
            .padding(padding)
            .outer_width(explicit_outer_w)
            .font_scale(scale)
            .focused(is_focused)
            .matched(show_matched)
            .for_screenshot(for_screenshot)
            .semantic_border(semantic_border)
            .expanded_filter_stub(!for_screenshot && stub_reason.is_some())
            .sense_click(!for_screenshot);

        if let Some(tid) = env.tab_id {
            card = card.id(egui_post_card_id(tid, post_key));
        }

        let board_owned = board_code.to_string();
        let post_no = post.no;

        card = card.header_left(move |ui| {
            let mut tmp = Vec::new();
            render_post_header_left(
                ui,
                env,
                post,
                &board_owned,
                thread_no,
                "#",
                is_focused,
                is_selected,
                is_you,
                quotes_you,
                true,
                true,
                true,
                s_body,
                s_meta,
                true,
                env.is_container,
                false,
                false,
                &mut tmp,
            );
            if !tmp.is_empty()
                && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
            {
                g.extend(tmp);
            }
        });

        if !for_screenshot && post_can_post && is_you && !post.is_deleted() {
            card = card.header_right(move |ui| {
                let delete_style = scry_egui::icons::IconButtonStyle {
                    fill: egui::Color32::TRANSPARENT,
                    hover_fill: p.bg_card_hover,
                    stroke: Stroke::NONE,
                    hover_stroke: Stroke::NONE,
                    fg: p.text_muted,
                    hover_fg: p.danger,
                    pad: egui::vec2((3.0 * scale).round(), 1.0),
                    corner_radius: 3,
                };
                let resp = scry_egui::icons::egui_icon_button(
                    ui,
                    scry_core::IconId::Trash,
                    (11.0 * scale).round(),
                    &delete_style,
                )
                .on_hover_text("Delete Post");
                note_inner_response_consumption(ui.ctx(), &resp);
                if resp.clicked()
                    && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                {
                    g.push(Message::PostStream(PostStreamMessage::OpenDeletePost(
                        post_no,
                    )));
                }
            });
        }

        if let Some(confirm) = delete_confirm_opt {
            card = card.push_sub_header(move |ui| {
                let mut tmp = Vec::new();
                super::quick_reply::render_delete_confirmation_bar(ui, confirm, &p, &mut tmp);
                if !tmp.is_empty()
                    && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                {
                    g.extend(tmp);
                }
            });
        }

        for (att_idx, finfo) in file_info_lines.into_iter().enumerate() {
            let path_for_save = current_path.clone();
            let has_soundpost = post.attachment_has_soundpost_tag(att_idx);
            let sound_post_no = post.no;
            card = card.push_sub_header(move |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(finfo)
                            .size((11.0 * scale).round())
                            .color(p.text_muted),
                    );
                    if !for_screenshot {
                        let inline_icon_style = scry_egui::icons::IconButtonStyle {
                            fill: egui::Color32::TRANSPARENT,
                            hover_fill: p.bg_card_hover,
                            stroke: egui::Stroke::NONE,
                            hover_stroke: egui::Stroke::NONE,
                            fg: p.text_muted,
                            hover_fg: p.text_primary,
                            pad: egui::vec2(4.0, 1.0),
                            corner_radius: 3,
                        };
                        if has_soundpost {
                            let sound_btn = scry_egui::icons::egui_icon_button(
                                ui,
                                scry_core::IconId::VolumeHigh,
                                (11.0 * scale).round(),
                                &inline_icon_style,
                            )
                            .on_hover_text("Play with Sound (mpv)");
                            note_inner_response_consumption(ui.ctx(), &sound_btn);
                            if sound_btn.clicked()
                                && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                            {
                                g.push(Message::PostStream(
                                    PostStreamMessage::PlayAttachmentSoundpost {
                                        post_no: sound_post_no,
                                        attachment_idx: att_idx,
                                    },
                                ));
                            }
                        }
                        let save_btn = scry_egui::icons::egui_icon_button(
                            ui,
                            scry_core::IconId::Download,
                            (11.0 * scale).round(),
                            &inline_icon_style,
                        )
                        .on_hover_text("Save Media As…");
                        note_inner_response_consumption(ui.ctx(), &save_btn);
                        if save_btn.clicked()
                            && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                        {
                            g.push(Message::PostStream(
                                PostStreamMessage::SaveAttachmentMedia {
                                    path: path_for_save,
                                    attachment_idx: att_idx,
                                    save_as: true,
                                },
                            ));
                        }
                    }
                });
            });
        }

        for (att_idx, cm) in configured_media_items {
            let should_push_down = cm.should_push_down(env.media_store);
            let is_active =
                !for_screenshot && att_count >= 2 && is_focused && active_att_idx == att_idx;
            let path_for_media = current_path.clone();
            card = card.push_media_item(should_push_down, is_active, move |ui| {
                let m_resp = show_egui_post_media(ui, cm, env.media_store, &p);
                if !for_screenshot
                    && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                {
                    if m_resp.toggle_zoom_clicked {
                        g.push(Message::PostStream(
                            PostStreamMessage::ToggleZoomAttachment {
                                path: path_for_media,
                                attachment_idx: att_idx,
                            },
                        ));
                    } else if m_resp.toggle_expand_clicked {
                        g.push(Message::PostStream(
                            PostStreamMessage::ToggleExpandAttachment {
                                path: path_for_media,
                                attachment_idx: att_idx,
                            },
                        ));
                    } else if m_resp.secondary_clicked {
                        g.push(Message::PostStream(
                            PostStreamMessage::OpenAttachmentExternal {
                                post_no,
                                attachment_idx: att_idx,
                            },
                        ));
                    }
                }
            });
        }

        if let Some(sub) = post.clean_sub().filter(|s| !s.is_empty()) {
            card = card.heading(sub, None);
        }

        if !replies_to_this.is_empty() {
            let path_for_pills = current_path.clone();
            let reply_pill_bg = if idx % 2 == 1 {
                p.bg_card
            } else {
                p.bg_card_alt
            };
            card = card.pills_row(move |ui| {
                if let Some(act) = render_reply_backlink_pills(
                    ui,
                    env.tab_id,
                    replies_to_this,
                    &path_for_pills,
                    env.session.you_posts(),
                    reply_pill_bg,
                    (11.0 * scale).round(),
                    &p,
                    for_screenshot,
                    env.hint_mode,
                ) && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                {
                    push_comment_interaction_message(act, &mut g);
                }
            });
        }

        if post.com.is_some() {
            let (com_str, is_clean) = match env.stream_index.clean_comments.get(&post_key) {
                Some(clean) => (clean.as_str(), true),
                None => (post.com.as_deref().unwrap_or(""), false),
            };
            let path_for_com = current_path.clone();
            let com_id = env
                .tab_id
                .map(|tid| egui_post_comment_id(tid, &path_for_com));
            let search_hl = if for_screenshot {
                None
            } else {
                env.session.active_highlight_matcher()
            };
            let enable_math_tags = env.repo.board_has_math_tags(env.is_private, board_code);
            let op_no = Some(env.session.op_no_for_post(post, false));
            let post_no_for_embeds = post.no;
            card = card.body(move |ui| {
                let mut tmp = Vec::new();
                render_egui_post_comment_with_embeds(
                    ui,
                    env,
                    EguiCommentRenderParams {
                        com_id,
                        comment_cache,
                        com_str,
                        is_clean,
                        you_posts: env.session.you_posts(),
                        op_no,
                        search_hl,
                        current_path: &path_for_com,
                        post_no: post_no_for_embeds,
                        enable_math_tags,
                    },
                    &mut tmp,
                );
                if !tmp.is_empty()
                    && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                {
                    g.extend(tmp);
                }
            });
        }

        if has_nested {
            let root_no = post_key;
            let path_for_nested = current_path;
            card = card.extra_children(move |ui| {
                let mut tmp_msgs = Vec::new();
                let mut tmp_slots = Vec::new();
                render_projected_nested_replies(
                    ui,
                    env,
                    root_no,
                    &path_for_nested,
                    &projected_nested,
                    comment_cache,
                    &mut tmp_slots,
                    &mut tmp_msgs,
                );
                if !tmp_slots.is_empty()
                    && let Ok(mut s) = slot_cell_ref.try_borrow_mut()
                {
                    s.extend(tmp_slots);
                }
                if !tmp_msgs.is_empty()
                    && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                {
                    g.extend(tmp_msgs);
                }
            });
        }

        card.show(ui)
    };
    if let Some(tid) = env.tab_id
        && let Some(target_key) =
            crate::core::quote_hover::chan_quote_hover_key(&QuoteTarget::Local(post_key))
    {
        scry_egui::maybe_paint_quote_hover_target_border(
            ui,
            resp.card_rect,
            &p,
            for_screenshot,
            env.hint_mode.is_some(),
            crate::egui_view::egui_chan_last_hover_key_slot_id(tid),
            &[target_key],
        );
    }
    let mut resp = resp;
    if let Some(&active_rect) = resp.media_slot_rects.get(active_att_idx) {
        resp.media_rect = Some(active_rect);
    }

    nested_slot_sink.extend(slot_cell.into_inner());
    out_messages.extend(msg_cell.into_inner());
    if !for_screenshot {
        if resp.stub_toggle_clicked {
            out_messages.push(Message::PostStream(PostStreamMessage::ToggleFilterStub(
                post_key,
            )));
        } else if let Some(att_idx) = resp.attachment_clicked {
            out_messages.push(Message::PostStream(PostStreamMessage::PostFocused(idx)));
            out_messages.push(Message::PostStream(PostStreamMessage::SelectAttachment {
                path: vec![post_key],
                attachment_idx: att_idx,
            }));
        } else if resp.clicked {
            out_messages.push(Message::PostStream(PostStreamMessage::PostFocused(idx)));
            if ui.ctx().input(|i| i.modifiers.alt) {
                out_messages.push(Message::PostStream(PostStreamMessage::ToggleSelectPost(
                    post_key,
                )));
            }
        }
    }
    resp
}

fn compute_projected_nested_min_inner_width(
    ctx: &egui::Context,
    env: StreamCardEnv<'_>,
    nodes: &[ProjectedNestedReply<'_>],
    parent_avail_inner_w: f32,
) -> f32 {
    if nodes.is_empty() {
        return 0.0;
    }

    let scale = env.font_scale.clamp(0.5, 3.0);
    let for_screenshot = env.for_screenshot;
    let nested_avail_w = (parent_avail_inner_w - 20.0).max(160.0);
    let max_nested_outer_w = env.effective_max_outer_width(nested_avail_w);
    let max_nested_inner_w = (max_nested_outer_w - 24.0).max(140.0);
    let max_exp_h = (env.viewport_height - 140.0).max(200.0);
    let padding = CardPadding {
        top: 8.0,
        right: 10.0,
        bottom: 8.0,
        left: 10.0,
    };

    let mut max_row_w = 0.0_f32;
    for node in nodes {
        match &node.kind {
            ProjectedNestedKind::Status { .. }
            | ProjectedNestedKind::CloudflareChallenge { .. } => {
                let est_w = 520.0_f32.min(nested_avail_w);
                max_row_w = max_row_w.max(est_w + 20.0);
            }
            ProjectedNestedKind::Post(info) => {
                let media_specs: Vec<CardMediaSpec> = (0..info.post.attachment_count())
                    .filter_map(|att_idx| {
                        let mode = info
                            .media_modes
                            .get(att_idx)
                            .copied()
                            .unwrap_or(MediaExpansionMode::Thumbnail);
                        configure_egui_attachment_media(
                            EguiPostMediaConfig {
                                tab_id: env.tab_id,
                                repo: env.repo,
                                is_private: env.is_private,
                                board_code: info.board_code,
                                thread_no: info.thread_no,
                                post: info.post,
                                current_path: &node.path,
                                expansion_mode: mode,
                                max_thumbnail_box: 110.0,
                                max_inner_width: max_nested_inner_w,
                                max_expanded_height: max_exp_h,
                                col_gap: 10.0,
                                font_scale: scale,
                                extra_min_text_width: 0.0,
                                image_scaling_mode: env.image_scaling_mode,
                                for_screenshot,
                            },
                            att_idx,
                        )
                        .map(|m| m.resolve_spec(env.media_store))
                    })
                    .collect();
                let media_spec = media_specs.first().copied().unwrap_or(CardMediaSpec::None);
                let deeper_min_w = compute_projected_nested_min_inner_width(
                    ctx,
                    env,
                    &info.children,
                    (nested_avail_w - 22.0).max(140.0),
                );
                let spec = build_projected_nested_post_spec(
                    info,
                    scale,
                    padding,
                    for_screenshot,
                    Some(media_spec),
                    max_exp_h,
                    deeper_min_w,
                    0.0,
                    env.timestamp_display_mode,
                );
                let spec = if media_specs.len() >= 2 {
                    spec.with_media_items(media_specs)
                } else {
                    spec
                };
                let child_outer_w =
                    compute_egui_card_width(ctx, &spec, nested_avail_w, env.max_card_width)
                        .min(nested_avail_w);
                max_row_w = max_row_w.max(child_outer_w + 20.0);
            }
        }
    }
    max_row_w
}

#[allow(clippy::too_many_arguments)]
fn render_projected_nested_replies(
    ui: &mut Ui,
    env: StreamCardEnv<'_>,
    root_no: u64,
    parent_path: &[u64],
    nodes: &[ProjectedNestedReply<'_>],
    comment_cache: Option<&RichCommentCache>,
    nested_slot_sink: &mut Vec<NestedSlotEntry>,
    out_messages: &mut Vec<Message>,
) {
    if nodes.is_empty() {
        return;
    }

    let p = *env.palette;
    let scale = env.font_scale.clamp(0.5, 3.0);
    let s_body = (13.0 * scale).round();
    let s_meta = (12.0 * scale).round();
    let (badge_font, badge_h_pad) = post_badge_metrics(scale);
    let for_screenshot = env.for_screenshot;
    let empty_you_map: HashMap<u64, String> = HashMap::new();

    ui.spacing_mut().item_spacing.y = 8.0;

    for node in nodes {
        let child_idx = node.child_idx;
        let quoted_no = node.quoted_no;
        let child_path = node.path.clone();
        let is_nested_focused = node.is_focused;

        match &node.kind {
            ProjectedNestedKind::CloudflareChallenge {
                domain,
                url,
                quote_header,
                ..
            } => {
                let _ = show_nested_card_rail(ui, is_nested_focused, for_screenshot, &p, |ui| {
                    let card_rect = ui
                        .vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(quote_header.as_str())
                                        .size(s_body)
                                        .color(p.accent),
                                );
                                if !for_screenshot {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let btn_resp = egui_nested_unnest_btn(
                                                ui,
                                                badge_font,
                                                badge_h_pad * 0.5,
                                                &p,
                                            );
                                            note_inner_response_consumption(ui.ctx(), &btn_resp);
                                            if btn_resp.clicked() {
                                                out_messages.push(Message::PostStream(
                                                    PostStreamMessage::QuoteLeftClicked {
                                                        path: parent_path.to_vec(),
                                                        target: QuoteTarget::Local(quoted_no),
                                                    },
                                                ));
                                            }
                                        },
                                    );
                                }
                            });
                            if !for_screenshot {
                                let rec =
                                    crate::model::session::chan_auth_recovery_for_challenge(
                                        domain, url, None,
                                    );
                                crate::egui_view::thread_view::show_chan_auth_recovery_banner_egui(
                                    ui,
                                    env.tab_id,
                                    &rec,
                                    env.repo.cookie_store(),
                                    env.is_private,
                                    Some(quoted_no),
                                    env.font_scale,
                                    &p,
                                    out_messages,
                                );
                            } else {
                                ui.label(
                                    RichText::new(format!(
                                        "Cloudflare Clearance Required ({domain})"
                                    ))
                                    .size(s_body)
                                    .color(p.accent_orange),
                                );
                            }
                        })
                        .response
                        .rect;
                    nested_slot_sink.push((
                        root_no,
                        Some(child_path),
                        CardSlotRects {
                            card_rect,
                            body_rect: card_rect,
                            media_rect: None,
                        },
                        Vec::new(),
                    ));
                });
            }
            ProjectedNestedKind::Status {
                kind, status_label, ..
            } => {
                let is_not_found = *kind == NestedStatusKind::NotFound;
                let status_text = status_label.clone();
                let _ = show_nested_card_rail(ui, is_nested_focused, for_screenshot, &p, |ui| {
                    let nested_avail_w = ui.available_width().max(160.0);
                    let max_nested_outer_w = env.effective_max_outer_width(nested_avail_w);
                    let nested_bg = scry_egui::nested_card_surface(&p, !child_idx.is_multiple_of(2));
                    let padding = CardPadding {
                        top: 8.0,
                        right: 10.0,
                        bottom: 8.0,
                        left: 10.0,
                    };
                    let explicit_outer_w = match env.width_mode {
                        CardWidthMode::Expand => Some(nested_avail_w),
                        CardWidthMode::Fixed => Some(max_nested_outer_w),
                        CardWidthMode::Tight => Some(420.0_f32.min(nested_avail_w)),
                    };
                    let msg_cell: RefCell<Vec<Message>> = RefCell::new(Vec::new());
                    let resp = {
                        let msg_cell_ref = &msg_cell;
                        let mut card = UniversalCard::new(child_idx, &p)
                            .padding(padding)
                            .outer_width(explicit_outer_w)
                            .font_scale(scale)
                            .focused(is_nested_focused)
                            .for_screenshot(for_screenshot)
                            .background_override(Some(nested_bg))
                            .sense_click(!for_screenshot);
                        if let Some(tid) = env.tab_id {
                            card = card.id(egui_nested_post_card_id(tid, &child_path));
                        }
                        let fg = if is_not_found { p.text_muted } else { p.accent };
                        card = card.header_left(move |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(status_text).size(s_body).color(fg))
                                    .wrap(),
                            );
                        });
                        if !for_screenshot {
                            let unnest_parent = parent_path.to_vec();
                            card = card.header_right(move |ui| {
                                let resp = egui_nested_unnest_btn(
                                    ui,
                                    badge_font,
                                    badge_h_pad * 0.5,
                                    &p,
                                );
                                note_inner_response_consumption(ui.ctx(), &resp);
                                if resp.clicked()
                                    && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                                {
                                    g.push(Message::PostStream(
                                        PostStreamMessage::QuoteLeftClicked {
                                            path: unnest_parent,
                                            target: QuoteTarget::Local(quoted_no),
                                        },
                                    ));
                                }
                            });
                        }
                        card.show(ui)
                    };
                    out_messages.extend(msg_cell.into_inner());
                    nested_slot_sink.push((
                        root_no,
                        Some(child_path.clone()),
                        CardSlotRects {
                            card_rect: resp.card_rect,
                            body_rect: resp.body_rect,
                            media_rect: resp.media_rect,
                        },
                        Vec::new(),
                    ));
                    if !for_screenshot {
                        if let Some(att_idx) = resp.attachment_clicked {
                            out_messages.push(Message::PostStream(
                                PostStreamMessage::NestedPostFocused(child_path.clone()),
                            ));
                            out_messages.push(Message::PostStream(
                                PostStreamMessage::SelectAttachment {
                                    path: child_path,
                                    attachment_idx: att_idx,
                                },
                            ));
                        } else if resp.clicked {
                            out_messages.push(Message::PostStream(
                                PostStreamMessage::NestedPostFocused(child_path),
                            ));
                        }
                    }
                });
            }
            ProjectedNestedKind::Post(info) => {
                let quoted_post = info.post;
                let child_board = info.board_code;
                let child_thread_no = info.thread_no;
                let is_cross = info.is_cross;
                let is_you = info.is_you;
                let quotes_you = info.quotes_you;
                let child_you_map = info.you_posts.unwrap_or(&empty_you_map);

                let _ = show_nested_card_rail(ui, is_nested_focused, for_screenshot, &p, |ui| {
                    let nested_avail_w = ui.available_width().max(160.0);
                    let max_nested_outer_w = env.effective_max_outer_width(nested_avail_w);
                    let max_nested_inner_w = (max_nested_outer_w - 24.0).max(140.0);
                    let max_exp_h = (env.viewport_height - 140.0).max(200.0);

                    let nested_bg = scry_egui::nested_card_surface(&p, !child_idx.is_multiple_of(2));
                    let matches_active_pid =
                        env.session.active_poster_id().is_some_and(|active| {
                            quoted_post.normalized_poster_id() == Some(active)
                        });
                    let semantic_border = if is_you {
                        Some((p.accent_green, 2.0))
                    } else if quotes_you {
                        Some((p.accent_orange, 2.0))
                    } else if matches_active_pid {
                        Some((p.match_highlight, 2.0))
                    } else {
                        None
                    };

                    let configured_media_items: Vec<(usize, scry_egui::CardMedia)> = (0
                        ..quoted_post.attachment_count())
                        .filter_map(|att_idx| {
                            let mode = info
                                .media_modes
                                .get(att_idx)
                                .copied()
                                .unwrap_or(MediaExpansionMode::Thumbnail);
                            configure_egui_attachment_media(
                                EguiPostMediaConfig {
                                    tab_id: env.tab_id,
                                    repo: env.repo,
                                    is_private: env.is_private,
                                    board_code: child_board,
                                    thread_no: child_thread_no,
                                    post: quoted_post,
                                    current_path: &child_path,
                                    expansion_mode: mode,
                                    max_thumbnail_box: 110.0,
                                    max_inner_width: max_nested_inner_w,
                                    max_expanded_height: max_exp_h,
                                    col_gap: 10.0,
                                    font_scale: scale,
                                    extra_min_text_width: 0.0,
                                    image_scaling_mode: env.image_scaling_mode,
                                    for_screenshot,
                                },
                                att_idx,
                            )
                            .map(|cm| (att_idx, cm))
                        })
                        .collect();
                    let media_specs: Vec<CardMediaSpec> = configured_media_items
                        .iter()
                        .map(|(_, m)| m.resolve_spec(env.media_store))
                        .collect();
                    let media_spec = media_specs.first().copied().unwrap_or(CardMediaSpec::None);
                    let att_count = configured_media_items.len();

                    let has_deeper = !info.children.is_empty();
                    let padding = CardPadding {
                        top: 8.0,
                        right: 10.0,
                        bottom: 8.0,
                        left: 10.0,
                    };

                    let explicit_outer_w = match env.width_mode {
                        CardWidthMode::Expand => Some(nested_avail_w),
                        CardWidthMode::Fixed => Some(max_nested_outer_w),
                        CardWidthMode::Tight => {
                            let deeper_min_w = if has_deeper {
                                compute_projected_nested_min_inner_width(
                                    ui.ctx(),
                                    env,
                                    &info.children,
                                    (nested_avail_w - 22.0).max(140.0),
                                )
                            } else {
                                0.0
                            };
                            let spec = build_projected_nested_post_spec(
                                info,
                                scale,
                                padding,
                                for_screenshot,
                                Some(media_spec),
                                max_exp_h,
                                deeper_min_w,
                                0.0,
                                env.timestamp_display_mode,
                            );
                            let spec = if media_specs.len() >= 2 {
                                spec.with_media_items(media_specs)
                            } else {
                                spec
                            };
                            Some(
                                compute_egui_card_width(
                                    ui.ctx(),
                                    &spec,
                                    nested_avail_w,
                                    env.max_card_width,
                                )
                                .min(nested_avail_w),
                            )
                        }
                    };

                    let msg_cell: RefCell<Vec<Message>> = RefCell::new(Vec::new());
                    let slot_cell: RefCell<Vec<NestedSlotEntry>> = RefCell::new(Vec::new());

                    let resp = {
                        let msg_cell_ref = &msg_cell;
                        let slot_cell_ref = &slot_cell;

                        let mut card = UniversalCard::new(child_idx, &p)
                            .padding(padding)
                            .outer_width(explicit_outer_w)
                            .font_scale(scale)
                            .focused(is_nested_focused)
                            .for_screenshot(for_screenshot)
                            .semantic_border(semantic_border)
                            .background_override(Some(nested_bg))
                            .sense_click(!for_screenshot);

                        if let Some(tid) = env.tab_id {
                            card = card.id(egui_nested_post_card_id(tid, &child_path));
                        }

                        let child_board_owned = child_board.to_string();
                        let prefix_owned = info.number_prefix.clone();
                        card = card.header_left(move |ui| {
                            let mut tmp = Vec::new();
                            render_post_header_left(
                                ui,
                                env,
                                quoted_post,
                                &child_board_owned,
                                child_thread_no,
                                &prefix_owned,
                                is_nested_focused,
                                false,
                                is_you,
                                quotes_you,
                                false,
                                false,
                                false,
                                s_body,
                                s_meta,
                                false,
                                is_cross,
                                true,
                                is_cross,
                                &mut tmp,
                            );
                            if !tmp.is_empty()
                                && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                            {
                                g.extend(tmp);
                            }
                        });

                        if !for_screenshot {
                            let unnest_parent = parent_path.to_vec();
                            card = card.header_right(move |ui| {
                                let resp = egui_nested_unnest_btn(
                                    ui,
                                    badge_font,
                                    badge_h_pad * 0.5,
                                    &p,
                                );
                                note_inner_response_consumption(ui.ctx(), &resp);
                                if resp.clicked()
                                    && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                                {
                                    g.push(Message::PostStream(
                                        PostStreamMessage::QuoteLeftClicked {
                                            path: unnest_parent,
                                            target: QuoteTarget::Local(quoted_no),
                                        },
                                    ));
                                }
                            });
                        }

                        if let Some(ref finfo) = info.unavailable_file_info {
                            let finfo_owned = finfo.clone();
                            card = card.push_sub_header(move |ui| {
                                ui.label(
                                    RichText::new(finfo_owned)
                                        .size((11.0 * scale).round())
                                        .color(p.text_muted),
                                );
                            });
                        }

                        for (att_idx, cm) in configured_media_items {
                            let should_push_down = cm.should_push_down(env.media_store);
                            let is_active = !for_screenshot
                                && att_count >= 2
                                && is_nested_focused
                                && info.active_attachment_idx == att_idx;
                            let path_for_media = child_path.clone();
                            let q_no = info.external_media_no;
                            card = card.push_media_item(should_push_down, is_active, move |ui| {
                                let m_resp = show_egui_post_media(ui, cm, env.media_store, &p);
                                if !for_screenshot
                                    && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                                {
                                    if m_resp.toggle_zoom_clicked {
                                        g.push(Message::PostStream(
                                            PostStreamMessage::ToggleZoomAttachment {
                                                path: path_for_media,
                                                attachment_idx: att_idx,
                                            },
                                        ));
                                    } else if m_resp.toggle_expand_clicked {
                                        g.push(Message::PostStream(
                                            PostStreamMessage::ToggleExpandAttachment {
                                                path: path_for_media,
                                                attachment_idx: att_idx,
                                            },
                                        ));
                                    } else if m_resp.secondary_clicked {
                                        g.push(Message::PostStream(
                                            PostStreamMessage::OpenAttachmentExternal {
                                                post_no: q_no,
                                                attachment_idx: att_idx,
                                            },
                                        ));
                                    }
                                }
                            });
                        }

                        if let Some(sub) = quoted_post.clean_sub().filter(|s| !s.is_empty()) {
                            card = card.heading(sub, None);
                        }

                        if !info.replies.is_empty() {
                            let path_for_pills = child_path.clone();
                            let replies_slice = info.replies.as_slice();
                            card = card.pills_row(move |ui| {
                                if let Some(act) = render_reply_backlink_pills(
                                    ui,
                                    env.tab_id,
                                    replies_slice,
                                    &path_for_pills,
                                    child_you_map,
                                    p.bg_card_alt,
                                    (11.0 * scale).round(),
                                    &p,
                                    for_screenshot,
                                    env.hint_mode,
                                ) && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                                {
                                    push_comment_interaction_message(act, &mut g);
                                }
                            });
                        }

                        if quoted_post.com.is_some() {
                            let (com_str, is_clean) = match info.clean_comment {
                                Some(clean) => (clean, true),
                                None => (quoted_post.com.as_deref().unwrap_or(""), false),
                            };
                            let path_for_com = child_path.clone();
                            let com_id = env
                                .tab_id
                                .map(|tid| egui_post_comment_id(tid, &path_for_com));
                            let search_hl = if for_screenshot {
                                None
                            } else {
                                env.session.active_highlight_matcher()
                            };
                            let enable_math_tags =
                                env.repo.board_has_math_tags(env.is_private, child_board);
                            let nested_op_no =
                                Some(env.session.op_no_for_post(quoted_post, info.is_cross));
                            let nested_post_no = quoted_post.no;
                            card = card.body(move |ui| {
                                let mut tmp = Vec::new();
                                render_egui_post_comment_with_embeds(
                                    ui,
                                    env,
                                    EguiCommentRenderParams {
                                        com_id,
                                        comment_cache,
                                        com_str,
                                        is_clean,
                                        you_posts: child_you_map,
                                        op_no: nested_op_no,
                                        search_hl,
                                        current_path: &path_for_com,
                                        post_no: nested_post_no,
                                        enable_math_tags,
                                    },
                                    &mut tmp,
                                );
                                if !tmp.is_empty()
                                    && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                                {
                                    g.extend(tmp);
                                }
                            });
                        }

                        if has_deeper {
                            let path_for_deeper = child_path.clone();
                            let deeper_ref = &info.children;
                            card = card.extra_children(move |ui| {
                                let mut tmp_msgs = Vec::new();
                                let mut tmp_slots = Vec::new();
                                render_projected_nested_replies(
                                    ui,
                                    env,
                                    root_no,
                                    &path_for_deeper,
                                    deeper_ref,
                                    comment_cache,
                                    &mut tmp_slots,
                                    &mut tmp_msgs,
                                );
                                if !tmp_slots.is_empty()
                                    && let Ok(mut s) = slot_cell_ref.try_borrow_mut()
                                {
                                    s.extend(tmp_slots);
                                }
                                if !tmp_msgs.is_empty()
                                    && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                                {
                                    g.extend(tmp_msgs);
                                }
                            });
                        }

                        let had_hit_before = if !for_screenshot
                            && let Some(tid) = env.tab_id
                        {
                            let hover_slot =
                                crate::egui_view::egui_chan_hover_preview_slot_id(tid);
                            ui.ctx().data(|d| {
                                d.get_temp::<scry_egui::EguiQuoteHoverHit<String>>(hover_slot)
                                    .is_some()
                            })
                        } else {
                            false
                        };
                        (card.show(ui), had_hit_before)
                    };
                    let (resp, had_hit_before) = resp;
                    if let Some(tid) = env.tab_id {
                        let target_keys = crate::core::quote_hover::chan_nested_hover_target_keys(
                            info.is_cross,
                            info.board_code,
                            info.thread_no,
                            info.post_key,
                        );
                        if !for_screenshot && !had_hit_before {
                            let hover_slot =
                                crate::egui_view::egui_chan_hover_preview_slot_id(tid);
                            ui.ctx().data_mut(|d| {
                                if let Some(mut hit) =
                                    d.get_temp::<scry_egui::EguiQuoteHoverHit<String>>(hover_slot)
                                    && hit.origin_keys.is_empty()
                                {
                                    hit.origin_keys.clone_from(&target_keys);
                                    d.insert_temp(hover_slot, hit);
                                }
                            });
                        }
                        scry_egui::maybe_paint_quote_hover_target_border(
                            ui,
                            resp.card_rect,
                            &p,
                            for_screenshot,
                            env.hint_mode.is_some(),
                            crate::egui_view::egui_chan_last_hover_key_slot_id(tid),
                            &target_keys,
                        );
                    }

                    nested_slot_sink.extend(slot_cell.into_inner());
                    out_messages.extend(msg_cell.into_inner());
                    let active_nested_media_rect = resp
                        .media_slot_rects
                        .get(info.active_attachment_idx)
                        .copied()
                        .or(resp.media_rect);
                    nested_slot_sink.push((
                        root_no,
                        Some(child_path.clone()),
                        CardSlotRects {
                            card_rect: resp.card_rect,
                            body_rect: resp.body_rect,
                            media_rect: active_nested_media_rect,
                        },
                        resp.media_slot_rects.clone(),
                    ));
                    if !for_screenshot {
                        if let Some(att_idx) = resp.attachment_clicked {
                            out_messages.push(Message::PostStream(
                                PostStreamMessage::NestedPostFocused(child_path.clone()),
                            ));
                            out_messages.push(Message::PostStream(
                                PostStreamMessage::SelectAttachment {
                                    path: child_path,
                                    attachment_idx: att_idx,
                                },
                            ));
                        } else if resp.clicked {
                            out_messages.push(Message::PostStream(
                                PostStreamMessage::NestedPostFocused(child_path),
                            ));
                        }
                    }
                });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_post_header_left(
    ui: &mut Ui,
    env: StreamCardEnv<'_>,
    post: &Post,
    board_code: &str,
    thread_no: u64,
    number_prefix: &str,
    accent_number: bool,
    is_selected: bool,
    is_you: bool,
    quotes_you: bool,
    show_op_badge: bool,
    show_sticky_badge: bool,
    show_deleted_badge: bool,
    s_body: f32,
    s_meta: f32,
    show_select_checkbox: bool,
    show_source_thread_pill: bool,
    right_click_jumps_to_post: bool,
    is_cross_thread_inline: bool,
    out_messages: &mut Vec<Message>,
) {
    let p = *env.palette;
    let scale = env.font_scale.clamp(0.5, 3.0);
    let (badge_font, badge_h_pad) = post_badge_metrics(scale);
    let for_screenshot = env.for_screenshot;
    let post_key = post.stream_key();
    ui.spacing_mut().button_padding = egui::vec2(3.0, 1.0);

    if !for_screenshot
        && show_select_checkbox
        && universal_card_select_checkbox_toggled(ui, is_selected, (11.0 * scale).round(), 3, &p)
    {
        out_messages.push(Message::PostStream(PostStreamMessage::ToggleSelectPost(
            post_key,
        )));
    }

    if show_source_thread_pill {
        let src_badge = source_thread_badge_for_site(
            post.site_id.as_ref(),
            &env.repo.site().id,
            board_code,
            thread_no,
            scale,
        );
        if for_screenshot {
            let _ = universal_card_colored_pill(
                ui,
                &src_badge.label,
                src_badge.font_size,
                egui::vec2(src_badge.horizontal_padding * 0.5, 1.0),
                3,
                p.bg_input,
                Stroke::new(1.0, p.border_color),
                p.accent,
            );
        } else {
            let prev_pad = ui.spacing().button_padding;
            ui.spacing_mut().button_padding =
                egui::vec2(src_badge.horizontal_padding * 0.5, 1.0);
            let btn = egui::Button::new(
                RichText::new(src_badge.label.as_ref())
                    .size(src_badge.font_size)
                    .color(p.accent),
            )
            .small()
            .fill(p.bg_input)
            .stroke(Stroke::new(1.0, p.border_color))
            .corner_radius(CornerRadius::same(3));
            let resp = ui.add(btn);
            ui.spacing_mut().button_padding = prev_pad;
            note_inner_response_consumption(ui.ctx(), &resp);
            let site_str = post.site_id.as_ref().map(|s| s.as_str().to_string());
            if resp.clicked() {
                out_messages.push(Message::PostStream(PostStreamMessage::OpenThreadOnSite {
                    site: site_str,
                    board_code: board_code.to_string(),
                    thread_no,
                    post_no: post_key,
                }));
            } else if resp.middle_clicked() {
                mark_middle_press_consumed(ui.ctx());
                out_messages.push(Message::PostStream(PostStreamMessage::OpenThreadOnSite {
                    site: site_str,
                    board_code: board_code.to_string(),
                    thread_no,
                    post_no: post_key,
                }));
            }
        }
    }

    // `#post_no` quote-insert link (+ right-click jump on nested cards)
    let num_color = if accent_number {
        p.accent
    } else {
        p.text_muted
    };
    let num_text = format!("{number_prefix}{}", post.display_no());
    let post_can_post = env.post_supports_posting(post);
    if for_screenshot {
        ui.label(RichText::new(num_text).size(s_body).color(num_color));
    } else {
        let num_id = egui_post_number_id(env.tab_id, post_key, right_click_jumps_to_post);
        // Do NOT chain `.sense(Sense::click())` onto `.selectable(true)` — `.selectable(true)`
        // already provides `clicked()` / `secondary_clicked()` without fighting drag-selection!
        let lbl = egui::Label::new(RichText::new(num_text).size(s_body).color(num_color))
            .selectable(true);
        let resp = ui.push_id(num_id, |ui| ui.add(lbl)).inner;
        ui.ctx().data_mut(|d| d.insert_temp(num_id, resp.rect));
        if post_can_post || right_click_jumps_to_post {
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                if ui.ctx().input(|i| {
                    (post_can_post && i.pointer.button_pressed(PointerButton::Primary))
                        || (right_click_jumps_to_post
                            && i.pointer.button_pressed(PointerButton::Secondary))
                }) {
                    mark_card_pointer_consumed(ui.ctx());
                }
            }
            let was_dragged = ui.ctx().input(|i| {
                i.pointer
                    .press_origin()
                    .zip(i.pointer.interact_pos())
                    .is_some_and(|(orig, cur)| {
                        orig.distance(cur) > scry_egui::rich_text::EGUI_RICH_CLICK_SLOP_PX
                    })
            });
            if post_can_post && resp.clicked() && !was_dragged {
                mark_card_pointer_consumed(ui.ctx());
                out_messages.push(Message::PostStream(PostStreamMessage::QuotePostInThread {
                    board_code: board_code.to_string(),
                    thread_no,
                    post_no: post_key,
                }));
            } else if right_click_jumps_to_post && resp.secondary_clicked() {
                mark_card_pointer_consumed(ui.ctx());
                if is_cross_thread_inline {
                    out_messages.push(Message::PostStream(PostStreamMessage::OpenThread {
                        board_code: board_code.to_string(),
                        thread_no,
                        post_no: post_key,
                    }));
                } else {
                    out_messages.push(Message::PostStream(PostStreamMessage::QuoteRightClicked {
                        target: QuoteTarget::Local(post_key),
                    }));
                }
            }
        }
    }

    for badge in project_post_status_badges(
        post,
        scale,
        is_you,
        quotes_you,
        show_op_badge,
        show_sticky_badge,
        show_deleted_badge,
    ) {
        if badge.kind == PostBadgeKind::You && !for_screenshot && !right_click_jumps_to_post {
            let prev_pad = ui.spacing().button_padding;
            ui.spacing_mut().button_padding = egui::vec2(badge_h_pad * 0.5, 1.0);
            let btn = egui::Button::new(
                RichText::new(badge.label.as_ref())
                    .size(badge_font)
                    .color(contrast_text_on_color(&p, p.accent_green)),
            )
            .small()
            .fill(p.accent_green)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(3));
            let resp = ui.add(btn);
            ui.spacing_mut().button_padding = prev_pad;
            note_inner_response_consumption(ui.ctx(), &resp);
            if resp.clicked() {
                out_messages.push(Message::PostStream(PostStreamMessage::TogglePostYou(
                    post.no,
                )));
            }
        } else {
            let (fill, fg) = match badge.kind {
                PostBadgeKind::You | PostBadgeKind::Archive => {
                    (p.accent_green, contrast_text_on_color(&p, p.accent_green))
                }
                PostBadgeKind::QuotesYou | PostBadgeKind::Sticky => (
                    p.accent_orange,
                    contrast_text_on_color(&p, p.accent_orange),
                ),
                PostBadgeKind::Op | PostBadgeKind::SourceThread => {
                    (p.accent, contrast_text_on_color(&p, p.accent))
                }
                PostBadgeKind::Deleted => (p.danger, contrast_text_on_color(&p, p.danger)),
            };
            render_scaled_status_pill(ui, &badge.label, scale, fill, fg);
        }
    }

    if post.flag_ref().is_some() || post.country.is_some() {
        render_post_flag_badge(
            ui,
            env.tab_id,
            env.repo,
            env.is_private,
            env.media_store,
            post,
            env.font_scale,
            env.show_flag_names,
            &p,
        );
    }

    ui.label(
        RichText::new(post.clean_name())
            .size(s_body)
            .color(p.text_secondary),
    );
    if let Some(ref trip) = post.trip {
        ui.label(RichText::new(trip).size(s_body).color(p.accent_green));
    }
    if let Some(cap) = post.capcode.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let [r, g, b] = crate::model::api::post::capcode_badge_rgb(cap);
        let cap_color = egui::Color32::from_rgb(r, g, b);
        ui.label(
            RichText::new(crate::model::api::post::format_capcode_label(cap))
                .size(s_body)
                .strong()
                .color(cap_color),
        );
    }
    if let Some(pid) = post.normalized_poster_id() {
        let count = env
            .stream_index
            .poster_id_counts
            .get(pid)
            .copied()
            .unwrap_or(1);
        let [r, g, b] = crate::model::api::post::poster_id_badge_rgb(pid);
        let fill = egui::Color32::from_rgb(r, g, b);
        let fg = contrast_text_on_color(&p, fill);
        let is_active_pid = env.session.active_poster_id() == Some(pid);
        let stroke = if is_active_pid {
            Stroke::new(1.5, p.match_highlight)
        } else if crate::model::api::post::is_special_poster_id(pid) {
            Stroke::new(1.0, fg)
        } else {
            Stroke::NONE
        };
        let label = format!("ID: {pid} ({count})");
        if for_screenshot {
            let _ = universal_card_colored_pill(
                ui,
                &label,
                badge_font,
                egui::vec2(badge_h_pad * 0.5, 1.0),
                3,
                fill,
                stroke,
                fg,
            );
        } else {
            let prev_pad = ui.spacing().button_padding;
            ui.spacing_mut().button_padding = egui::vec2(badge_h_pad * 0.5, 1.0);
            let btn = egui::Button::new(RichText::new(&label).size(badge_font).color(fg))
                .small()
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(3));
            let resp = ui.add(btn).on_hover_text(format!(
                "{count} {} by this ID in thread (click to highlight)",
                if count == 1 { "post" } else { "posts" }
            ));
            ui.spacing_mut().button_padding = prev_pad;
            note_inner_response_consumption(ui.ctx(), &resp);
            if resp.clicked() {
                out_messages.push(Message::PostStream(
                    PostStreamMessage::TogglePosterIdHighlight(pid.to_string()),
                ));
            }
        }
    }
    if let Some(now) =
        crate::core::geometry::format_chan_post_timestamp(post, env.timestamp_display_mode)
    {
        ui.label(RichText::new(now).size(s_meta).color(p.text_muted));
    }
}

pub(crate) fn render_scaled_status_pill(
    ui: &mut Ui,
    label: &str,
    font_scale: f32,
    fill: egui::Color32,
    fg: egui::Color32,
) {
    let (badge_font, badge_h_pad) = post_badge_metrics(font_scale);
    let _ = universal_card_colored_pill(
        ui,
        label,
        badge_font,
        egui::vec2(badge_h_pad * 0.5, 1.0),
        3,
        fill,
        Stroke::NONE,
        fg,
    );
}

struct EguiCommentRenderParams<'a> {
    com_id: Option<egui::Id>,
    comment_cache: Option<&'a RichCommentCache>,
    com_str: &'a str,
    is_clean: bool,
    you_posts: &'a HashMap<u64, String>,
    op_no: Option<u64>,
    search_hl: Option<(&'a str, &'a scry_plugin_sdk::CompiledTextMatcher)>,
    current_path: &'a [u64],
    post_no: u64,
    enable_math_tags: bool,
}

fn render_egui_post_comment_with_embeds(
    ui: &mut Ui,
    env: StreamCardEnv<'_>,
    params: EguiCommentRenderParams<'_>,
    out_messages: &mut Vec<Message>,
) {
    let p = *env.palette;
    let scale = env.font_scale.clamp(0.5, 3.0);
    let for_screenshot = env.for_screenshot;
    let reveal_spoilers = env.session.is_post_spoiler_revealed(params.post_no);
    let effective_embed_mode = env
        .session
        .effective_link_embed_mode()
        .effective_for_privacy(env.is_private);
    let clean_for_embeds = if params.is_clean {
        std::borrow::Cow::Borrowed(params.com_str)
    } else {
        std::borrow::Cow::Owned(crate::model::api::clean_html_comment(params.com_str))
    };
    let has_embeds = effective_embed_mode != scry_core::LinkEmbedMode::Off
        && !scry_core::extract_embed_keys_from_text(&clean_for_embeds).is_empty();

    if !has_embeds {
        if let Some(act) = crate::egui_view::rich_comment::render_selectable_rich_comment(
            ui,
            crate::egui_view::rich_comment::SelectableRichCommentParams {
                tab_id: env.tab_id,
                comment_id: params.com_id,
                cache: params.comment_cache,
                raw_or_clean: params.com_str,
                is_already_clean: params.is_clean,
                you_posts: params.you_posts,
                op_no: params.op_no,
                clear_epoch: env.session.dirty_all_epoch(),
                search_highlight: params.search_hl,
                current_path: params.current_path,
                base_font_size: 13.0,
                font_scale: scale,
                palette: &p,
                interactive_quotes: !for_screenshot,
                hint_mode: env.hint_mode,
                enable_math_tags: params.enable_math_tags,
                reveal_spoilers,
                hint_span_offset: 0,
            },
        ) {
            push_comment_interaction_message(act, out_messages);
        }
        return;
    }

    let path_key = crate::core::plugin::chan_hint_path_key(params.current_path);
    let blocks = scry_core::split_text_into_body_blocks(
        vec![scry_core::RichTextSpan::<PostStreamMessage>::plain(
            clean_for_embeds.as_ref(),
        )],
        |key, raw_url, embed_idx| {
            crate::core::link_embed::build_chan_link_embed_spec(
                env.session,
                key,
                raw_url,
                params.post_no,
                &path_key,
                embed_idx,
                |ps_msg| ps_msg,
            )
        },
    );

    let embed_opts = scry_egui::EguiLinkEmbedOptions::new(&p, scale, ui.available_width())
        .for_screenshot(for_screenshot)
        .with_hint_mode((!for_screenshot).then_some(env.hint_mode).flatten());

    ui.spacing_mut().item_spacing.y = scry_core::LINK_EMBED_VERTICAL_GAP_PX;
    let mut chunk_idx = 0usize;
    let mut span_offset = 0usize;
    for (block_idx, block) in blocks.into_iter().enumerate() {
        match block {
            scry_core::BodyBlock::Text(text_spans) => {
                let chunk_text: String = text_spans.into_iter().map(|s| s.text).collect();
                let chunk_id = params
                    .com_id
                    .map(|id| id.with(("chunk", chunk_idx)))
                    .or_else(|| {
                        Some(egui::Id::unique((
                            "chan_egui_rich_chunk",
                            params.current_path,
                            chunk_idx,
                        )))
                    });
                if let Some(act) =
                    crate::egui_view::rich_comment::render_selectable_rich_comment(
                        ui,
                        crate::egui_view::rich_comment::SelectableRichCommentParams {
                            tab_id: env.tab_id,
                            comment_id: chunk_id,
                            cache: params.comment_cache,
                            raw_or_clean: &chunk_text,
                            is_already_clean: true,
                            you_posts: params.you_posts,
                            op_no: params.op_no,
                            clear_epoch: env.session.dirty_all_epoch(),
                            search_highlight: params.search_hl,
                            current_path: params.current_path,
                            base_font_size: 13.0,
                            font_scale: scale,
                            palette: &p,
                            interactive_quotes: !for_screenshot,
                            hint_mode: env.hint_mode,
                            enable_math_tags: params.enable_math_tags,
                            reveal_spoilers,
                            hint_span_offset: span_offset,
                        },
                    )
                {
                    push_comment_interaction_message(act, out_messages);
                }
                if !for_screenshot && env.hint_mode.is_some_and(|h| h.active) {
                    let annotated_chunk = crate::model::api::post::annotate_quote_references(
                        &chunk_text,
                        params.you_posts,
                        params.op_no,
                    );
                    span_offset += crate::egui_view::rich_comment::count_interactive_comment_spans(
                        &annotated_chunk,
                        params.enable_math_tags,
                    );
                }
                chunk_idx += 1;
            }
            scry_core::BodyBlock::LinkEmbed(spec) => {
                if let Some(ps_msg) = scry_egui::show_link_embed(
                    ui,
                    ("chan_link_embed", params.current_path, params.post_no, block_idx),
                    &spec,
                    &embed_opts,
                ) {
                    out_messages.push(Message::PostStream(ps_msg));
                }
            }
        }
    }
}

pub(crate) fn push_comment_interaction_message(
    act: CommentSpanInteraction,
    out_messages: &mut Vec<Message>,
) {
    match act {
        CommentSpanInteraction::QuoteLeftClick { path, target } => {
            out_messages.push(Message::PostStream(PostStreamMessage::QuoteLeftClicked {
                path,
                target,
            }));
        }
        CommentSpanInteraction::QuoteRightClick { path, target } => {
            out_messages.push(Message::PostStream(
                PostStreamMessage::QuoteRightClickedAt { path, target },
            ));
        }
    }
}

fn egui_nested_unnest_btn(
    ui: &mut egui::Ui,
    font_size: f32,
    _h_pad: f32,
    p: &AppPalette,
) -> egui::Response {
    scry_egui::egui_nested_card_close_button(ui, font_size, p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::api::{ChanSite, Post, SiteId, Thread};
    use crate::model::repository::ChanRepository;

    #[test]
    fn egui_read_only_umigalaxy_post_card_hides_delete_and_ignores_number_click() {
        let sandbox = scry_core::TestSandbox::new("egui_umigalaxy_ro_post_card");
        let umi_site = ChanSite::umi_galaxy();
        let repo = ChanRepository::with_fixtures(umi_site.clone(), sandbox.path());
        let media = MediaStore::new();
        let palette = scry_egui::DARK_PALETTE;

        let thread = Thread {
            posts: vec![Post {
                no: 133,
                resto: 0,
                name: "void".to_string(),
                trip: Some("[CFND]".to_string()),
                capcode: Some("admin".to_string()),
                com: Some("Umi Galaxy read-only OP".to_string()),
                site_id: Some(SiteId::umi_galaxy()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut session = TabSession::with_thread(thread);
        // Mark as (You) to prove Delete button stays hidden on read-only sites.
        session.record_live_you_post(Some("anime-manga"), 133, "pw");
        let stream = session
            .post_stream_with_board("anime-manga")
            .expect("thread stream");
        let stream_index = session.stream_index();
        let post_ref = stream.get(0).expect("OP post");

        let env_ro = StreamCardEnv {
            tab_id: Some(1),
            is_container: false,
            repo: &repo,
            is_private: false,
            supports_posting: false,
            media_store: &media,
            session: &session,
            stream: &stream,
            stream_index: &stream_index,
            palette: &palette,
            font_scale: 1.0,
            width_mode: CardWidthMode::Expand,
            max_card_width: 0.0,
            viewport_width: 800.0,
            viewport_height: 600.0,
            image_scaling_mode: ImageScalingMode::default(),
            timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
            show_flag_names: false,
            hint_mode: None,
            for_screenshot: false,
        };
        assert!(!env_ro.post_supports_posting(post_ref.post));

        let ctx = egui::Context::default();
        let mut num_rect = egui::Rect::NOTHING;
        let raw_pass1 = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            predicted_dt: 1.0 / 60.0,
            ..Default::default()
        };
        let mut out1 = ctx.run_ui(raw_pass1, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let mut msgs = Vec::new();
                let mut nested = Vec::new();
                let _ = render_stream_post_card(
                    ui,
                    env_ro,
                    post_ref.post,
                    0,
                    "anime-manga",
                    133,
                    false,
                    None,
                    &mut nested,
                    &mut msgs,
                );
                let num_id = egui_post_number_id(Some(1), 133, false);
                num_rect = ui
                    .ctx()
                    .data(|d| d.get_temp::<egui::Rect>(num_id))
                    .unwrap_or(egui::Rect::NOTHING);
            });
        });
        out1.textures_delta.clear();
        assert_ne!(
            num_rect,
            egui::Rect::NOTHING,
            "Read-only egui PostCard must still render #133 post number"
        );

        // Simulate clicking directly on #133 in pass 2 + pass 3 (press + release): must emit NO QuotePostInThread.
        let click_pos = num_rect.center();
        let mut emitted = Vec::new();
        for pressed in [true, false] {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                predicted_dt: 1.0 / 60.0,
                events: vec![
                    egui::Event::PointerMoved(click_pos),
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let mut nested = Vec::new();
                    let _ = render_stream_post_card(
                        ui,
                        env_ro,
                        post_ref.post,
                        0,
                        "anime-manga",
                        133,
                        false,
                        None,
                        &mut nested,
                        &mut emitted,
                    );
                });
            });
            out.textures_delta.clear();
        }
        assert!(
            !emitted.iter().any(|m| matches!(
                m,
                Message::PostStream(
                    PostStreamMessage::QuotePostInThread { .. }
                        | PostStreamMessage::QuotePost(_)
                        | PostStreamMessage::OpenDeletePost(_)
                )
            )),
            "Clicking #133 on read-only Umi Galaxy egui PostCard must not emit quote/delete messages, got: {:?}",
            emitted
        );
    }
}
