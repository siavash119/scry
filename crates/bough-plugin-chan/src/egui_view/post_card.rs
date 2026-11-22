//! Imageboard `PostCard` and recursive `NestedReplyPath` inline reply renderer built on
//! [`bough_egui::UniversalCard`], honoring [`CardWidthMode`] (`Tight`, `Fixed`, `Expand`),
//! `#post_no` quote-insert links, selection checkboxes, `(You)`/`↩ (You)`/`OP`/`Sticky`/`Deleted`
//! status badges, country flags, file-info sub-headers, wrapped `>>quote` backlink pills,
//! `Thumbnail ↔ Fit ↔ 1:1` media expansion, and `for_screenshot` chrome suppression.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;

use bough_core::{
    CardMediaSpec, CardPadding, CardWidthMode, HeaderItemSpec, ImageScalingMode,
    MediaExpansionMode, TabId, UniversalCardSpec, WrappedPillsSpec,
};
use bough_egui::{
    AppPalette, CardSlotRects, UniversalCard, UniversalCardResponse, compute_egui_card_width,
    contrast_text_on_color, mark_card_pointer_consumed, mark_middle_press_consumed,
    universal_card_colored_pill,
};
use bough_runtime::MediaStore;
use egui::{CornerRadius, CursorIcon, PointerButton, RichText, Stroke, Ui};

use crate::core::Message;
use crate::core::PostStreamMessage;
use crate::egui_view::media::{
    EguiPostMediaConfig, configure_egui_post_media, format_post_file_info,
    render_country_flag_badge, show_egui_post_media,
};
use crate::egui_view::rich_comment::{CommentSpanInteraction, render_selectable_rich_comment};
use crate::egui_view::state::{CachedRichComment, RichCommentCacheKey};
use crate::egui_view::{
    egui_nested_post_card_id, egui_post_backlink_id, egui_post_card_id, egui_post_comment_id,
    egui_post_number_id,
};
use crate::model::api::ChanClient;
use crate::model::api::post::{Post, QuoteTarget};
use crate::model::archive_store::ArchiveStore;
use crate::model::draft::DeleteConfirmationState;
use crate::model::session::{PostStream, StreamIndexData, TabSession};

pub type NestedSlotEntry = (u64, Option<Vec<u64>>, CardSlotRects);

/// Renders wrapped `Replies: >>12345 ...` backlink pills with `(You)` orange highlighting,
/// left-click inline reply nesting, and right-click `JumpList` jump-to-post.
#[allow(clippy::too_many_arguments)]
pub fn render_reply_backlink_pills(
    ui: &mut Ui,
    tab_id: Option<TabId>,
    replies: &[u64],
    current_path: &[u64],
    you_posts: &HashMap<u64, String>,
    font_size: f32,
    palette: &AppPalette,
    for_screenshot: bool,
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

        for &reply_no in replies {
            let is_you_reply = you_posts.contains_key(&reply_no);
            let display_reply = crate::model::api::post::format_post_key_display(reply_no);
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
            let galley = ui.fonts_mut(|f| {
                f.layout_no_wrap(
                    label_str,
                    egui::FontId::proportional(font_size.max(8.0)),
                    fg,
                )
            });
            let desired_size = galley.size() + pad * 2.0;
            let (pill_rect, _) = ui.allocate_exact_size(desired_size, egui::Sense::hover());

            if for_screenshot {
                if ui.is_rect_visible(pill_rect) {
                    ui.painter().rect(
                        pill_rect,
                        CornerRadius::same(3),
                        p.bg_input,
                        Stroke::new(1.0, p.border_subtle),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().galley(pill_rect.min + pad, galley, fg);
                }
            } else {
                let btn_id = egui_post_backlink_id(tab_id, current_path, reply_no);
                let resp = ui.interact(pill_rect, btn_id, egui::Sense::click());
                if ui.is_rect_visible(pill_rect) {
                    let bg = if resp.hovered() {
                        p.bg_card_alt
                    } else {
                        p.bg_input
                    };
                    let border = if resp.hovered() {
                        p.accent
                    } else {
                        p.border_subtle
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

/// Builds a [`UniversalCardSpec`] for exact `CardWidthMode::Tight` outer-width sizing of a `PostCard`.
#[allow(clippy::too_many_arguments)]
pub fn build_post_card_tight_spec<'a>(
    post: &'a Post,
    font_scale: f32,
    is_compact: bool,
    padding: CardPadding,
    number_prefix: &'a str,
    has_select_button: bool,
    has_delete_button: bool,
    is_you: bool,
    quotes_you: bool,
    is_matched: bool,
    show_op_badge: bool,
    show_sticky_badge: bool,
    show_deleted_badge: bool,
    leading_badge_labels: &[String],
    trailing_badge_labels: &[String],
    right_badge_labels: &[String],
    file_info_text: Option<&'a str>,
    has_delete_bar: bool,
    media_spec: CardMediaSpec,
    replies_count: usize,
    clean_comment: Option<&'a str>,
    body_max_collapsed_height: Option<f32>,
    is_body_expanded: bool,
    min_inner_width: f32,
) -> UniversalCardSpec<'a> {
    let scale = font_scale.clamp(0.5, 3.0);
    let s_body = ((if is_compact { 11.0 } else { 13.0 }) * scale).round();
    let s_meta = ((if is_compact { 10.0 } else { 12.0 }) * scale).round();

    let mut header_items = Vec::with_capacity(12);
    if has_select_button {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed("☐"),
            font_size: 11.0,
            horizontal_padding: 8.0,
        });
    }
    for lbl in leading_badge_labels {
        header_items.push(HeaderItemSpec {
            label: Cow::Owned(lbl.clone()),
            font_size: 11.0,
            horizontal_padding: 8.0,
        });
    }
    header_items.push(HeaderItemSpec {
        label: Cow::Owned(format!("{number_prefix}{}", post.display_no())),
        font_size: s_body,
        horizontal_padding: 1.0,
    });
    if is_you {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed("(You)"),
            font_size: 10.0,
            horizontal_padding: 8.0,
        });
    } else if quotes_you {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed("↩ (You)"),
            font_size: 10.0,
            horizontal_padding: 8.0,
        });
    }
    if show_op_badge && post.is_op() {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed("OP"),
            font_size: 10.0,
            horizontal_padding: 8.0,
        });
    }
    if show_sticky_badge && post.is_sticky() {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed("📌 Sticky"),
            font_size: 10.0,
            horizontal_padding: 8.0,
        });
    }
    if post.is_archive_subpost() {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed("Archive"),
            font_size: 10.0,
            horizontal_padding: 8.0,
        });
    }
    if show_deleted_badge && post.is_deleted() {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed("🗑 Deleted"),
            font_size: 10.0,
            horizontal_padding: 8.0,
        });
    }
    if let Some(ref code) = post.country {
        let flag_emoji = crate::core::geometry::country_code_to_emoji(code);
        header_items.push(HeaderItemSpec {
            label: Cow::Owned(flag_emoji),
            font_size: (11.0 * scale).round().max(s_meta),
            horizontal_padding: (4.0 * scale).round(),
        });
    }
    header_items.push(HeaderItemSpec {
        label: Cow::Owned(post.clean_name()),
        font_size: s_body,
        horizontal_padding: 0.0,
    });
    if let Some(ref trip) = post.trip {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed(trip.as_str()),
            font_size: s_body,
            horizontal_padding: 0.0,
        });
    }
    if let Some(ref now) = post.now {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed(now.as_str()),
            font_size: s_meta,
            horizontal_padding: 0.0,
        });
    }
    for lbl in trailing_badge_labels {
        header_items.push(HeaderItemSpec {
            label: Cow::Owned(lbl.clone()),
            font_size: 11.0,
            horizontal_padding: 0.0,
        });
    }

    let mut right_header_items = Vec::new();
    for lbl in right_badge_labels {
        let (fsize, hpad) = if lbl == "✕" {
            (10.0, 8.0)
        } else {
            (12.0, 16.0)
        };
        right_header_items.push(HeaderItemSpec {
            label: Cow::Owned(lbl.clone()),
            font_size: fsize,
            horizontal_padding: hpad,
        });
    }
    if has_delete_button && is_you && !post.is_deleted() {
        right_header_items.push(HeaderItemSpec {
            label: Cow::Borrowed("🗑"),
            font_size: 11.0,
            horizontal_padding: 8.0,
        });
    }

    let mut sub_header_texts = Vec::new();
    if let Some(fi) = file_info_text {
        sub_header_texts.push(Cow::Borrowed(fi));
    }

    let heading_text = post
        .clean_sub()
        .filter(|s| !s.is_empty())
        .map(Cow::Owned);

    let wrapped_pills = (replies_count > 0).then_some(WrappedPillsSpec {
        prefix_label: Some(Cow::Borrowed("Replies:")),
        sample_label: Cow::Borrowed(">>100000"),
        pill_count: replies_count,
        font_size: if is_compact { 10.0 } else { 11.0 },
        pill_horizontal_padding: 10.0,
    });

    UniversalCardSpec {
        font_scale: scale,
        is_compact,
        padding,
        header_items,
        right_header_items,
        is_matched,
        sub_header_texts,
        extra_header_height: if has_delete_bar { 44.0 } else { 0.0 },
        media: media_spec,
        heading_text,
        wrapped_pills,
        body_text: clean_comment.filter(|c| !c.is_empty()).map(Cow::Borrowed),
        body_max_collapsed_height,
        is_body_expanded,
        footer_min_width: 0.0,
        footer_height: 0.0,
        extra_children_height: 0.0,
        min_inner_width,
    }
}

/// Shared read-only rendering parameters for `PostStream` cards and recursive nested reply cards.
#[derive(Clone, Copy)]
pub struct StreamCardEnv<'a> {
    pub tab_id: Option<TabId>,
    pub is_container: bool,
    pub client: &'a ChanClient,
    pub archive: Option<&'a ArchiveStore>,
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
    pub for_screenshot: bool,
}

impl<'a> StreamCardEnv<'a> {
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
    comment_cache: Option<&RefCell<HashMap<RichCommentCacheKey, CachedRichComment>>>,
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
        && idx == env.session.focused_idx
        && env.session.focused_nested_path().is_none();
    let show_matched = !for_screenshot && is_matched;
    let is_you = env.session.is_you_post(post.no);
    let quotes_you = env.session.quotes_you_post(post);
    let is_selected = !for_screenshot && env.session.is_post_selected(post_key);

    let semantic_border = if is_you {
        Some((p.accent_green, 2.0))
    } else if quotes_you {
        Some((p.accent_orange, 2.0))
    } else {
        None
    };

    let avail_stream_w = ui.available_width().max(200.0);
    let max_outer_w = env.effective_max_outer_width(avail_stream_w);
    let max_inner_w = (max_outer_w - 28.0).max(160.0);
    let max_exp_h = (env.viewport_height - 140.0).max(200.0);
    let max_thumb_box = if env.is_container { 175.0 } else { 200.0 };
    let media_mode: MediaExpansionMode = env.session.media_expansion_mode_at_path(&current_path);

    let file_info_str = format_post_file_info(post);
    let configured_media = configure_egui_post_media(EguiPostMediaConfig {
        tab_id: env.tab_id,
        client: env.client,
        archive: env.archive,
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
    });
    let media_spec = configured_media
        .as_ref()
        .map_or(CardMediaSpec::None, |m| m.resolve_spec(env.media_store));
    let should_push_down = configured_media
        .as_ref()
        .is_some_and(|m| m.should_push_down(env.media_store));

    let empty_replies = Vec::new();
    let replies_to_this = env
        .stream_index
        .replies_map
        .get(&post_key)
        .unwrap_or(&empty_replies);

    let child_posts = collect_direct_nested_children(&current_path, &env.session.nested_quotes);
    let has_nested = !child_posts.is_empty();

    let delete_confirm_opt: Option<&DeleteConfirmationState> = if for_screenshot {
        None
    } else {
        env.session
            .delete_confirm
            .as_ref()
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
                compute_nested_children_min_inner_width(
                    ui.ctx(),
                    env,
                    &current_path,
                    parent_max_inner,
                )
            } else {
                0.0
            };
            let leading = if env.is_container {
                vec![format!("/{board_code}/#{thread_no}")]
            } else {
                Vec::new()
            };
            let clean_com_str = env
                .stream_index
                .clean_comments
                .get(&post_key)
                .map(String::as_str);
            let clean_fallback = if clean_com_str.is_none() {
                post.clean_com()
            } else {
                None
            };
            let spec = build_post_card_tight_spec(
                post,
                scale,
                false,
                padding,
                "#",
                !for_screenshot,
                !for_screenshot,
                is_you,
                quotes_you,
                show_matched,
                true,
                true,
                true,
                &leading,
                &[],
                &[],
                file_info_str.as_deref(),
                delete_confirm_opt.is_some(),
                media_spec,
                replies_to_this.len(),
                clean_com_str.or(clean_fallback.as_deref()),
                None,
                false,
                nested_min_w,
            );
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

        if !for_screenshot && is_you && !post.is_deleted() {
            card = card.header_right(move |ui| {
                ui.spacing_mut().button_padding = egui::vec2(3.0, 1.0);
                let del_btn = egui::Button::new(RichText::new("🗑").size(11.0).color(p.text_muted))
                    .small()
                    .fill(egui::Color32::TRANSPARENT)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(3));
                let resp = ui.add(del_btn);
                if resp.clicked() {
                    mark_card_pointer_consumed(ui.ctx());
                    if let Ok(mut g) = msg_cell_ref.try_borrow_mut() {
                        g.push(Message::PostStream(PostStreamMessage::OpenDeletePost(
                            post_no,
                        )));
                    }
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

        if let Some(finfo) = file_info_str {
            card = card.push_sub_header(move |ui| {
                ui.label(
                    RichText::new(finfo)
                        .size((11.0 * scale).round())
                        .color(p.text_muted),
                );
            });
        }

        if let Some(cm) = configured_media {
            let path_for_media = current_path.clone();
            card = card.media(should_push_down, move |ui| {
                let m_resp = show_egui_post_media(ui, cm, env.media_store, &p);
                if !for_screenshot
                    && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                {
                    if m_resp.toggle_zoom_clicked {
                        g.push(Message::PostStream(PostStreamMessage::ToggleZoomMedia(
                            path_for_media,
                        )));
                    } else if m_resp.toggle_expand_clicked {
                        g.push(Message::PostStream(PostStreamMessage::ToggleExpandMedia(
                            path_for_media,
                        )));
                    } else if m_resp.secondary_clicked {
                        g.push(Message::PostStream(PostStreamMessage::OpenMediaExternal(
                            post_no,
                        )));
                    }
                }
            });
        }

        if let Some(sub) = post.clean_sub().filter(|s| !s.is_empty()) {
            card = card.heading(sub, None);
        }

        if !replies_to_this.is_empty() {
            let path_for_pills = current_path.clone();
            card = card.pills_row(move |ui| {
                if let Some(act) = render_reply_backlink_pills(
                    ui,
                    env.tab_id,
                    replies_to_this,
                    &path_for_pills,
                    &env.session.you_posts,
                    (11.0 * scale).round(),
                    &p,
                    for_screenshot,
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
            card = card.body(move |ui| {
                if let Some(act) = render_selectable_rich_comment(
                    ui,
                    com_id,
                    comment_cache,
                    com_str,
                    is_clean,
                    &env.session.you_posts,
                    env.session.body_pool_clear_epoch,
                    &path_for_com,
                    13.0,
                    scale,
                    &p,
                    !for_screenshot,
                ) && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                {
                    push_comment_interaction_message(act, &mut g);
                }
            });
        }

        if has_nested {
            let root_no = post_key;
            let path_for_nested = current_path;
            card = card.extra_children(move |ui| {
                let mut tmp_msgs = Vec::new();
                let mut tmp_slots = Vec::new();
                render_nested_replies_recursive(
                    ui,
                    env,
                    root_no,
                    &path_for_nested,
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

    nested_slot_sink.extend(slot_cell.into_inner());
    out_messages.extend(msg_cell.into_inner());
    if !for_screenshot && resp.clicked {
        out_messages.push(Message::PostStream(PostStreamMessage::PostFocused(idx)));
    }
    resp
}

fn collect_direct_nested_children(
    current_path: &[u64],
    nested_quotes: &[(Vec<u64>, u64)],
) -> Vec<u64> {
    if nested_quotes.is_empty() || current_path.len() > 12 {
        return Vec::new();
    }
    let mut children = Vec::new();
    for (parent_path, quoted_no) in nested_quotes {
        if parent_path.as_slice() == current_path
            && current_path.last() != Some(quoted_no)
            && !children.contains(quoted_no)
        {
            children.push(*quoted_no);
        }
    }
    children.sort_unstable();
    children
}

fn compute_nested_children_min_inner_width(
    ctx: &egui::Context,
    env: StreamCardEnv<'_>,
    parent_path: &[u64],
    parent_avail_inner_w: f32,
) -> f32 {
    let child_nos = collect_direct_nested_children(parent_path, &env.session.nested_quotes);
    if child_nos.is_empty() {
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
    let right_lbls = if for_screenshot {
        Vec::new()
    } else {
        vec!["✕".to_string()]
    };
    let empty_replies = Vec::new();

    let mut max_row_w = 0.0_f32;
    for quoted_no in child_nos {
        let is_cross = crate::model::api::post::is_cross_thread_child_key(quoted_no);
        if is_cross {
            match env.session.cross_quote_states.get(&quoted_no) {
                Some(
                    crate::model::session::CrossQuoteState::Loading { .. }
                    | crate::model::session::CrossQuoteState::NotFound { .. }
                    | crate::model::session::CrossQuoteState::CloudflareChallenge { .. },
                ) => {
                    let est_w = 520.0_f32.min(nested_avail_w);
                    max_row_w = max_row_w.max(est_w + 20.0);
                    continue;
                }
                None => continue,
                Some(crate::model::session::CrossQuoteState::Resolved { .. }) => {}
            }
        }

        let resolved_item = if is_cross {
            env.session
                .cross_post_by_child_key(quoted_no)
                .map(|(p, t_no, b_code)| (p, b_code, t_no, true))
        } else {
            env.stream_index
                .post_index_by_no
                .get(&quoted_no)
                .and_then(|&idx| env.stream.get(idx))
                .or_else(|| env.stream.find_by_no(quoted_no))
                .map(|found| (found.post, found.board_code, found.thread_no, env.is_container))
        };
        let Some((quoted_post, child_board, child_thread_no, show_board_prefix)) = resolved_item
        else {
            continue;
        };

        let mut child_path = parent_path.to_vec();
        child_path.push(quoted_no);

        let num_prefix = if show_board_prefix {
            format!("↳ /{child_board}/#")
        } else {
            "↳ #".to_string()
        };
        let leading_lbls = if is_cross {
            vec![format!("/{child_board}/#{child_thread_no}")]
        } else {
            Vec::new()
        };
        let host_board = if env.is_container {
            ""
        } else {
            env.stream.get(0).map(|i| i.board_code).unwrap_or("")
        };
        let is_you = env
            .session
            .is_you_post_on_board(host_board, child_board, quoted_post.no);
        let quotes_you = env
            .session
            .quotes_you_post_on_board(host_board, child_board, quoted_post);
        let nested_media_mode = env.session.media_expansion_mode_at_path(&child_path);
        let configured_media = configure_egui_post_media(EguiPostMediaConfig {
            tab_id: env.tab_id,
            client: env.client,
            archive: env.archive,
            board_code: child_board,
            thread_no: child_thread_no,
            post: quoted_post,
            current_path: &child_path,
            expansion_mode: nested_media_mode,
            max_thumbnail_box: 110.0,
            max_inner_width: max_nested_inner_w,
            max_expanded_height: max_exp_h,
            col_gap: 10.0,
            font_scale: scale,
            extra_min_text_width: 0.0,
            image_scaling_mode: env.image_scaling_mode,
            for_screenshot,
        });
        let media_spec = configured_media
            .as_ref()
            .map_or(CardMediaSpec::None, |m| m.resolve_spec(env.media_store));

        let nested_replies = if is_cross {
            env.session
                .cross_threads_replies
                .get(&(child_board.to_string(), child_thread_no))
                .and_then(|m| m.get(&quoted_post.stream_key()))
                .unwrap_or(&empty_replies)
        } else {
            env.stream_index
                .replies_map
                .get(&quoted_post.stream_key())
                .unwrap_or(&empty_replies)
        };
        let deeper_min_w = compute_nested_children_min_inner_width(
            ctx,
            env,
            &child_path,
            (nested_avail_w - 28.0).max(140.0),
        );
        let clean_com_str = if is_cross {
            None
        } else {
            env.stream_index
                .clean_comments
                .get(&quoted_post.stream_key())
                .map(String::as_str)
        };
        let clean_fb = if clean_com_str.is_none() {
            quoted_post.clean_com()
        } else {
            None
        };
        let nested_unavail_info = quoted_post.archive_media_unavailable.then(|| {
            format_post_file_info(quoted_post)
                .unwrap_or_else(|| "[File unavailable on archive]".to_string())
        });
        let spec = build_post_card_tight_spec(
            quoted_post,
            scale,
            true,
            padding,
            &num_prefix,
            false,
            false,
            is_you,
            quotes_you,
            false,
            false,
            false,
            false,
            &leading_lbls,
            &[],
            &right_lbls,
            nested_unavail_info.as_deref(),
            false,
            media_spec,
            nested_replies.len(),
            clean_com_str.or(clean_fb.as_deref()),
            None,
            false,
            deeper_min_w,
        );
        let child_outer_w =
            compute_egui_card_width(ctx, &spec, nested_avail_w, env.max_card_width)
                .min(nested_avail_w);
        max_row_w = max_row_w.max(child_outer_w + 20.0);
    }
    max_row_w
}

fn render_nested_replies_recursive(
    ui: &mut Ui,
    env: StreamCardEnv<'_>,
    root_no: u64,
    parent_path: &[u64],
    comment_cache: Option<&RefCell<HashMap<RichCommentCacheKey, CachedRichComment>>>,
    nested_slot_sink: &mut Vec<NestedSlotEntry>,
    out_messages: &mut Vec<Message>,
) {
    let child_nos = collect_direct_nested_children(parent_path, &env.session.nested_quotes);
    if child_nos.is_empty() {
        return;
    }

    let p = *env.palette;
    let scale = env.font_scale.clamp(0.5, 3.0);
    let s_body = (11.0 * scale).round();
    let s_meta = (10.0 * scale).round();
    let for_screenshot = env.for_screenshot;

    ui.spacing_mut().item_spacing.y = 8.0;

    for (child_idx, quoted_no) in child_nos.into_iter().enumerate() {
        let is_cross = crate::model::api::post::is_cross_thread_child_key(quoted_no);
        let mut child_path = parent_path.to_vec();
        child_path.push(quoted_no);

        if is_cross {
            if let Some(crate::model::session::CrossQuoteState::CloudflareChallenge {
                board_code,
                post_key,
                domain,
                url,
                ..
            }) = env.session.cross_quote_states.get(&quoted_no)
            {
                let disp = crate::model::api::post::format_post_key_display(*post_key);
                let quote_hdr = format!("↳ /{board_code}/#{disp}");
                let has_unverified_ua = env
                    .client
                    .cookie_store()
                    .has_unverified_clearance_ua_in_context(
                        domain,
                        env.client.is_private_scope(),
                    );
                ui.horizontal_top(|ui| {
                    ui.add_space(20.0);
                    let card_rect = ui
                        .vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(quote_hdr).size(s_body).color(p.accent));
                                if !for_screenshot {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
                                            let btn = egui::Button::new(
                                                RichText::new("✕")
                                                    .size(10.0)
                                                    .color(p.text_primary),
                                            )
                                            .small()
                                            .fill(p.danger)
                                            .stroke(Stroke::NONE)
                                            .corner_radius(CornerRadius::same(3));
                                            if ui.add(btn).clicked() {
                                                mark_card_pointer_consumed(ui.ctx());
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
                                crate::egui_view::thread_view::render_cf_challenge_banner_egui(
                                    ui,
                                    domain,
                                    url,
                                    has_unverified_ua,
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
                        Some(child_path.clone()),
                        CardSlotRects {
                            card_rect,
                            body_rect: card_rect,
                            media_rect: None,
                        },
                    ));
                });
                continue;
            }

            let status_card_opt: Option<(String, bool)> = match env
                .session
                .cross_quote_states
                .get(&quoted_no)
            {
                Some(crate::model::session::CrossQuoteState::Loading {
                    board_code,
                    post_key,
                    ..
                }) => {
                    let disp = crate::model::api::post::format_post_key_display(*post_key);
                    Some((format!("↳ /{board_code}/#{disp} — Fetching thread…"), false))
                }
                Some(crate::model::session::CrossQuoteState::NotFound {
                    board_code,
                    post_key,
                }) => {
                    let disp = crate::model::api::post::format_post_key_display(*post_key);
                    Some((
                        format!("↳ /{board_code}/#{disp} — Not found on 4chan or external archives"),
                        true,
                    ))
                }
                Some(
                    crate::model::session::CrossQuoteState::Resolved { .. }
                    | crate::model::session::CrossQuoteState::CloudflareChallenge { .. },
                ) => None,
                None => continue,
            };

            if let Some((status_text, is_not_found)) = status_card_opt {
                ui.horizontal_top(|ui| {
                    ui.add_space(20.0);
                    let nested_avail_w = ui.available_width().max(160.0);
                    let max_nested_outer_w = env.effective_max_outer_width(nested_avail_w);
                    let is_nested_focused = !for_screenshot
                        && env.session.focused_nested_path() == Some(child_path.as_slice());
                    let nested_bg = if child_idx.is_multiple_of(2) {
                        p.bg_input
                    } else {
                        p.bg_input_alt
                    };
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
                            .compact(true)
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
                            ui.label(RichText::new(status_text).size(s_body).color(fg));
                        });
                        if !for_screenshot {
                            let unnest_parent = parent_path.to_vec();
                            card = card.header_right(move |ui| {
                                ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
                                let btn = egui::Button::new(
                                    RichText::new("✕").size(10.0).color(p.text_primary),
                                )
                                .small()
                                .fill(p.danger)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(3));
                                let resp = ui.add(btn);
                                if resp.clicked() {
                                    mark_card_pointer_consumed(ui.ctx());
                                    if let Ok(mut g) = msg_cell_ref.try_borrow_mut() {
                                        g.push(Message::PostStream(
                                            PostStreamMessage::QuoteLeftClicked {
                                                path: unnest_parent,
                                                target: QuoteTarget::Local(quoted_no),
                                            },
                                        ));
                                    }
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
                    ));
                    if !for_screenshot && resp.clicked {
                        out_messages.push(Message::PostStream(
                            PostStreamMessage::NestedPostFocused(child_path.clone()),
                        ));
                    }
                });
                continue;
            }
        }

        let resolved_item = if is_cross {
            env.session
                .cross_post_by_child_key(quoted_no)
                .map(|(p, t_no, b_code)| (p, b_code, t_no, true))
        } else {
            env.stream_index
                .post_index_by_no
                .get(&quoted_no)
                .and_then(|&idx| env.stream.get(idx))
                .or_else(|| env.stream.find_by_no(quoted_no))
                .map(|found| (found.post, found.board_code, found.thread_no, env.is_container))
        };
        let Some((quoted_post, child_board, child_thread_no, show_board_prefix)) = resolved_item
        else {
            continue;
        };

        ui.horizontal_top(|ui| {
            ui.add_space(20.0);
            let nested_avail_w = ui.available_width().max(160.0);
            let max_nested_outer_w = env.effective_max_outer_width(nested_avail_w);
            let max_nested_inner_w = (max_nested_outer_w - 24.0).max(140.0);
            let max_exp_h = (env.viewport_height - 140.0).max(200.0);

            let num_prefix = if show_board_prefix {
                format!("↳ /{child_board}/#")
            } else {
                "↳ #".to_string()
            };
            let host_board = if env.is_container {
                ""
            } else {
                env.stream.get(0).map(|i| i.board_code).unwrap_or("")
            };
            let empty_you_map: HashMap<u64, String> = HashMap::new();
            let child_you_map = env
                .session
                .you_posts_for_board(host_board, child_board)
                .unwrap_or(&empty_you_map);
            let is_you = child_you_map.contains_key(&quoted_post.no);
            let quotes_you =
                env.session
                    .quotes_you_post_on_board(host_board, child_board, quoted_post);
            let is_nested_focused = !for_screenshot
                && env.session.focused_nested_path() == Some(child_path.as_slice());

            let nested_bg = if child_idx.is_multiple_of(2) {
                p.bg_input
            } else {
                p.bg_input_alt
            };
            let semantic_border = if is_you {
                Some((p.accent_green, 2.0))
            } else if quotes_you {
                Some((p.accent_orange, 2.0))
            } else {
                None
            };

            let nested_media_mode = env.session.media_expansion_mode_at_path(&child_path);
            let configured_media = configure_egui_post_media(EguiPostMediaConfig {
                tab_id: env.tab_id,
                client: env.client,
                archive: env.archive,
                board_code: child_board,
                thread_no: child_thread_no,
                post: quoted_post,
                current_path: &child_path,
                expansion_mode: nested_media_mode,
                max_thumbnail_box: 110.0,
                max_inner_width: max_nested_inner_w,
                max_expanded_height: max_exp_h,
                col_gap: 10.0,
                font_scale: scale,
                extra_min_text_width: 0.0,
                image_scaling_mode: env.image_scaling_mode,
                for_screenshot,
            });
            let media_spec = configured_media
                .as_ref()
                .map_or(CardMediaSpec::None, |m| m.resolve_spec(env.media_store));
            let should_push_down = configured_media
                .as_ref()
                .is_some_and(|m| m.should_push_down(env.media_store));

            let empty_replies = Vec::new();
            let nested_replies = if is_cross {
                env.session
                    .cross_threads_replies
                    .get(&(child_board.to_string(), child_thread_no))
                    .and_then(|m| m.get(&quoted_post.stream_key()))
                    .unwrap_or(&empty_replies)
            } else {
                env.stream_index
                    .replies_map
                    .get(&quoted_post.stream_key())
                    .unwrap_or(&empty_replies)
            };
            let deeper = collect_direct_nested_children(&child_path, &env.session.nested_quotes);
            let has_deeper = !deeper.is_empty();

            let padding = CardPadding {
                top: 8.0,
                right: 10.0,
                bottom: 8.0,
                left: 10.0,
            };

            let nested_unavail_info = quoted_post.archive_media_unavailable.then(|| {
                format_post_file_info(quoted_post)
                    .unwrap_or_else(|| "[File unavailable on archive]".to_string())
            });
            let explicit_outer_w = match env.width_mode {
                CardWidthMode::Expand => Some(nested_avail_w),
                CardWidthMode::Fixed => Some(max_nested_outer_w),
                CardWidthMode::Tight => {
                    let right_lbls = if for_screenshot {
                        Vec::new()
                    } else {
                        vec!["✕".to_string()]
                    };
                    let leading_lbls = if is_cross {
                        vec![format!("/{child_board}/#{child_thread_no}")]
                    } else {
                        Vec::new()
                    };
                    let clean_com_str = if is_cross {
                        None
                    } else {
                        env.stream_index
                            .clean_comments
                            .get(&quoted_post.stream_key())
                            .map(String::as_str)
                    };
                    let clean_fb = if clean_com_str.is_none() {
                        quoted_post.clean_com()
                    } else {
                        None
                    };
                    let deeper_min_w = if has_deeper {
                        compute_nested_children_min_inner_width(
                            ui.ctx(),
                            env,
                            &child_path,
                            (nested_avail_w - 28.0).max(140.0),
                        )
                    } else {
                        0.0
                    };
                    let spec = build_post_card_tight_spec(
                        quoted_post,
                        scale,
                        true,
                        padding,
                        &num_prefix,
                        false,
                        false,
                        is_you,
                        quotes_you,
                        false,
                        false,
                        false,
                        false,
                        &leading_lbls,
                        &[],
                        &right_lbls,
                        nested_unavail_info.as_deref(),
                        false,
                        media_spec,
                        nested_replies.len(),
                        clean_com_str.or(clean_fb.as_deref()),
                        None,
                        false,
                        deeper_min_w,
                    );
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
                    .compact(true)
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
                let prefix_owned = num_prefix;
                card = card.header_left(move |ui| {
                    let mut tmp = Vec::new();
                    render_post_header_left(
                        ui,
                        env,
                        quoted_post,
                        &child_board_owned,
                        child_thread_no,
                        &prefix_owned,
                        true,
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
                        ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
                        let btn = egui::Button::new(
                            RichText::new("✕").size(10.0).color(p.text_primary),
                        )
                        .small()
                        .fill(p.danger)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(3));
                        let resp = ui.add(btn);
                        if resp.clicked() {
                            mark_card_pointer_consumed(ui.ctx());
                            if let Ok(mut g) = msg_cell_ref.try_borrow_mut() {
                                g.push(Message::PostStream(
                                    PostStreamMessage::QuoteLeftClicked {
                                        path: unnest_parent,
                                        target: QuoteTarget::Local(quoted_no),
                                    },
                                ));
                            }
                        }
                    });
                }

                if let Some(finfo) = nested_unavail_info {
                    card = card.push_sub_header(move |ui| {
                        ui.label(
                            RichText::new(finfo)
                                .size((10.0 * scale).round())
                                .color(p.text_muted),
                        );
                    });
                }

                if let Some(cm) = configured_media {
                    let path_for_media = child_path.clone();
                    let q_no = if is_cross { quoted_no } else { quoted_post.no };
                    card = card.media(should_push_down, move |ui| {
                        let m_resp = show_egui_post_media(ui, cm, env.media_store, &p);
                        if !for_screenshot
                            && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                        {
                            if m_resp.toggle_zoom_clicked {
                                g.push(Message::PostStream(
                                    PostStreamMessage::ToggleZoomMedia(path_for_media),
                                ));
                            } else if m_resp.toggle_expand_clicked {
                                g.push(Message::PostStream(
                                    PostStreamMessage::ToggleExpandMedia(path_for_media),
                                ));
                            } else if m_resp.secondary_clicked {
                                g.push(Message::PostStream(
                                    PostStreamMessage::OpenMediaExternal(q_no),
                                ));
                            }
                        }
                    });
                }

                if let Some(sub) = quoted_post.clean_sub().filter(|s| !s.is_empty()) {
                    card = card.heading(sub, None);
                }

                if !nested_replies.is_empty() {
                    let path_for_pills = child_path.clone();
                    card = card.pills_row(move |ui| {
                        if let Some(act) = render_reply_backlink_pills(
                            ui,
                            env.tab_id,
                            nested_replies,
                            &path_for_pills,
                            child_you_map,
                            (10.0 * scale).round(),
                            &p,
                            for_screenshot,
                        ) && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                        {
                            push_comment_interaction_message(act, &mut g);
                        }
                    });
                }

                if quoted_post.com.is_some() {
                    let (com_str, is_clean) = if is_cross {
                        (quoted_post.com.as_deref().unwrap_or(""), false)
                    } else {
                        match env
                            .stream_index
                            .clean_comments
                            .get(&quoted_post.stream_key())
                        {
                            Some(clean) => (clean.as_str(), true),
                            None => (quoted_post.com.as_deref().unwrap_or(""), false),
                        }
                    };
                    let path_for_com = child_path.clone();
                    let com_id = env
                        .tab_id
                        .map(|tid| egui_post_comment_id(tid, &path_for_com));
                    card = card.body(move |ui| {
                        if let Some(act) = render_selectable_rich_comment(
                            ui,
                            com_id,
                            comment_cache,
                            com_str,
                            is_clean,
                            child_you_map,
                            env.session.body_pool_clear_epoch,
                            &path_for_com,
                            11.0,
                            scale,
                            &p,
                            !for_screenshot,
                        ) && let Ok(mut g) = msg_cell_ref.try_borrow_mut()
                        {
                            push_comment_interaction_message(act, &mut g);
                        }
                    });
                }

                if has_deeper {
                    let path_for_deeper = child_path.clone();
                    card = card.extra_children(move |ui| {
                        let mut tmp_msgs = Vec::new();
                        let mut tmp_slots = Vec::new();
                        render_nested_replies_recursive(
                            ui,
                            env,
                            root_no,
                            &path_for_deeper,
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

            nested_slot_sink.extend(slot_cell.into_inner());
            out_messages.extend(msg_cell.into_inner());
            nested_slot_sink.push((
                root_no,
                Some(child_path.clone()),
                CardSlotRects {
                    card_rect: resp.card_rect,
                    body_rect: resp.body_rect,
                    media_rect: resp.media_rect,
                },
            ));
            if !for_screenshot && resp.clicked {
                out_messages.push(Message::PostStream(PostStreamMessage::NestedPostFocused(
                    child_path,
                )));
            }
        });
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
    let for_screenshot = env.for_screenshot;
    let post_key = post.stream_key();
    ui.spacing_mut().button_padding = egui::vec2(3.0, 1.0);

    if !for_screenshot && show_select_checkbox {
        let resp = render_post_select_checkbox(ui, is_selected, 11.0, 3, &p);
        if resp.clicked() {
            out_messages.push(Message::PostStream(PostStreamMessage::ToggleSelectPost(
                post_key,
            )));
        }
    }

    if show_source_thread_pill {
        let src_lbl = format!("/{board_code}/#{thread_no}");
        if for_screenshot {
            let _ = universal_card_colored_pill(
                ui,
                &src_lbl,
                11.0,
                egui::vec2(4.0, 1.0),
                3,
                p.bg_input,
                Stroke::new(1.0, p.border_color),
                p.accent,
            );
        } else {
            let btn = egui::Button::new(RichText::new(src_lbl).size(11.0).color(p.accent))
                .small()
                .fill(p.bg_input)
                .stroke(Stroke::new(1.0, p.border_color))
                .corner_radius(CornerRadius::same(3));
            let resp = ui.add(btn);
            if resp.clicked() {
                mark_card_pointer_consumed(ui.ctx());
                out_messages.push(Message::PostStream(PostStreamMessage::OpenThread {
                    board_code: board_code.to_string(),
                    thread_no,
                    post_no: post_key,
                }));
            } else if resp.middle_clicked() {
                mark_middle_press_consumed(ui.ctx());
                out_messages.push(Message::PostStream(PostStreamMessage::OpenThread {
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
        p.text_primary
    };
    let num_text = format!("{number_prefix}{}", post.display_no());
    if for_screenshot {
        ui.label(RichText::new(num_text).size(s_body).color(num_color));
    } else {
        let num_id = egui_post_number_id(env.tab_id, post_key, right_click_jumps_to_post);
        let lbl = egui::Label::new(RichText::new(num_text).size(s_body).color(num_color))
            .selectable(true)
            .sense(egui::Sense::click());
        let resp = ui.push_id(num_id, |ui| ui.add(lbl)).inner;
        ui.ctx().data_mut(|d| d.insert_temp(num_id, resp.rect));
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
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

    if is_you {
        if for_screenshot || right_click_jumps_to_post {
            render_status_pill(ui, "(You)", p.accent_green, p.text_primary);
        } else {
            ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
            let btn = egui::Button::new(RichText::new("(You)").size(10.0).color(p.text_primary))
                .small()
                .fill(p.accent_green)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(3));
            let resp = ui.add(btn);
            ui.spacing_mut().button_padding = egui::vec2(3.0, 1.0);
            if resp.clicked() {
                mark_card_pointer_consumed(ui.ctx());
                out_messages.push(Message::PostStream(PostStreamMessage::TogglePostYou(
                    post.no,
                )));
            }
        }
    } else if quotes_you {
        render_status_pill(
            ui,
            "↩ (You)",
            p.accent_orange,
            contrast_text_on_color(&p, p.accent_orange),
        );
    }

    if show_op_badge && post.is_op() {
        render_status_pill(ui, "OP", p.accent, p.text_primary);
    }
    if show_sticky_badge && post.is_sticky() {
        render_status_pill(ui, "📌 Sticky", p.accent_green, p.text_primary);
    }
    if post.is_archive_subpost() {
        render_status_pill(ui, "Archive", p.bg_card_alt, p.accent);
    }
    if show_deleted_badge && post.is_deleted() {
        render_status_pill(ui, "🗑 Deleted", p.danger, p.text_primary);
    }

    if let Some(ref code) = post.country {
        render_country_flag_badge(
            ui,
            env.tab_id,
            env.client,
            env.archive,
            env.media_store,
            code,
            post.country_name.as_deref(),
            env.font_scale,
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
    if let Some(ref now) = post.now {
        ui.label(RichText::new(now).size(s_meta).color(p.text_muted));
    }
}

pub(crate) fn render_post_select_checkbox(
    ui: &mut Ui,
    is_selected: bool,
    font_size: f32,
    corner_radius: u8,
    palette: &AppPalette,
) -> egui::Response {
    let p = *palette;
    let chk_fg = if is_selected {
        p.text_primary
    } else {
        p.text_muted
    };
    let font_id = egui::FontId::proportional(font_size.max(8.0));
    let (galley, fixed_text_size) = ui.fonts_mut(|f| {
        let g_box = f.layout_no_wrap("☐".to_string(), font_id.clone(), chk_fg);
        let g_chk = f.layout_no_wrap("✓".to_string(), font_id, chk_fg);
        let max_sz = g_box.size().max(g_chk.size());
        let active = if is_selected { g_chk } else { g_box };
        (active, max_sz)
    });
    let pad = egui::vec2(3.0, 1.0);
    let desired_size = (fixed_text_size + pad * 2.0).ceil();
    let (chk_rect, resp) = ui.allocate_exact_size(desired_size, egui::Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if ui.ctx().input(|i| {
            i.pointer.button_pressed(PointerButton::Primary)
                || i.pointer.button_released(PointerButton::Primary)
                || i.pointer.button_pressed(PointerButton::Secondary)
                || i.pointer.button_released(PointerButton::Secondary)
        }) {
            mark_card_pointer_consumed(ui.ctx());
        }
    }
    if resp.clicked() || resp.secondary_clicked() {
        mark_card_pointer_consumed(ui.ctx());
    }
    if ui.is_rect_visible(chk_rect) {
        let fill = if is_selected {
            p.accent
        } else if resp.hovered() {
            p.bg_card_hover
        } else {
            egui::Color32::TRANSPARENT
        };
        let stroke = if is_selected {
            Stroke::new(1.0, p.accent)
        } else if resp.hovered() {
            Stroke::new(1.0, p.border_subtle)
        } else {
            Stroke::NONE
        };
        ui.painter().rect(
            chk_rect,
            CornerRadius::same(corner_radius),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        let text_pos = chk_rect.center() - galley.size() * 0.5;
        ui.painter().galley(text_pos, galley, chk_fg);
    }
    resp
}

pub(crate) fn render_status_pill(
    ui: &mut Ui,
    label: &str,
    fill: egui::Color32,
    fg: egui::Color32,
) {
    let _ = universal_card_colored_pill(
        ui,
        label,
        10.0,
        egui::vec2(4.0, 1.0),
        3,
        fill,
        Stroke::NONE,
        fg,
    );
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
