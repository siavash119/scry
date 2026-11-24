use std::collections::HashMap;
use iced::widget::text::Wrapping;
use iced::widget::{Space, button, container, mouse_area, row, text};
use iced::{Element, Length, Widget};

use crate::gui::components::post_card::{
    HeaderItemSpec, PostCard, PostCardWidthSpec, PostMediaLayoutConfig, PostMediaRequest,
    build_thread_post_media_with_zoom, resolve_post_card_width_with_mode,
};
use crate::gui::components::rich_comment::{QuoteAction, render_selectable_comment_with_you};
use crate::gui::components::thread_view::{post_body_path_card_id, post_path_card_id};
use crate::gui::components::{PostStreamMessage, ViewContext};
use crate::model::api::post::{
    Post, QuoteTarget, format_post_key_display, is_cross_thread_child_key,
};
use crate::model::session::CrossQuoteState;
use crate::model::settings::PostCardWidthMode;

pub use crate::model::session::collect_nested_paths_in_order;

pub struct NestedPostInfo<'a> {
    pub post: &'a Post,
    pub board_code: &'a str,
    pub thread_no: u64,
    pub show_board_code: bool,
}

pub fn render_nested_replies<'a>(
    current_path: &[u64],
    find_post: &impl Fn(u64) -> Option<NestedPostInfo<'a>>,
    replies_map: &HashMap<u64, Vec<u64>>,
    for_screenshot: bool,
    ctx: ViewContext<'a, '_>,
) -> Vec<Element<'a, PostStreamMessage>> {
    render_nested_replies_with_width(current_path, find_post, replies_map, for_screenshot, ctx).0
}

pub fn render_nested_replies_with_width<'a>(
    current_path: &[u64],
    find_post: &impl Fn(u64) -> Option<NestedPostInfo<'a>>,
    replies_map: &HashMap<u64, Vec<u64>>,
    for_screenshot: bool,
    ctx: ViewContext<'a, '_>,
) -> (Vec<Element<'a, PostStreamMessage>>, f32) {
    render_nested_replies_with_width_and_board(
        "",
        current_path,
        find_post,
        replies_map,
        for_screenshot,
        ctx,
    )
}

pub fn render_nested_replies_with_width_and_board<'a>(
    host_board: &str,
    current_path: &[u64],
    find_post: &impl Fn(u64) -> Option<NestedPostInfo<'a>>,
    replies_map: &HashMap<u64, Vec<u64>>,
    for_screenshot: bool,
    ctx: ViewContext<'a, '_>,
) -> (Vec<Element<'a, PostStreamMessage>>, f32) {
    let mut elements: Vec<Element<'a, PostStreamMessage>> = Vec::new();
    let mut max_row_width = 0.0f32;
    let palette = ctx.palette;
    let p = *palette;
    let nested_quotes = ctx.tab_state.nested_quotes();

    if nested_quotes.is_empty() {
        return (elements, 0.0);
    }

    let mut child_posts: Vec<u64> = Vec::new();
    for (parent_path, quoted_no) in nested_quotes {
        if parent_path == current_path {
            if current_path.len() > 12 || current_path.last() == Some(quoted_no) {
                continue;
            }
            if !child_posts.contains(quoted_no) {
                child_posts.push(*quoted_no);
            }
        }
    }
    child_posts.sort_unstable();

    for (child_idx, quoted_no) in child_posts.into_iter().enumerate() {
        let is_cross = is_cross_thread_child_key(quoted_no);
        let mut child_path = current_path.to_vec();
        child_path.push(quoted_no);

        if is_cross {
            if let Some(CrossQuoteState::CloudflareChallenge {
                board_code,
                post_key,
                domain,
                url,
                ..
            }) = ctx.tab_state.cross_quote_states().get(&quoted_no)
            {
                let disp = format_post_key_display(*post_key);
                let quote_hdr = format!("↳ /{board_code}/#{disp}");
                let s_body = (11.0 * ctx.font_scale.clamp(0.5, 3.0)).round();
                let stream_avail_parent_w = (ctx.viewport_width - 24.0).max(200.0);
                let max_parent_outer_w = ctx.effective_max_card_width(stream_avail_parent_w);
                let depth_indent = (child_path.len().saturating_sub(1) as f32) * 40.0 + 16.0;
                let stream_avail_nested_w = (stream_avail_parent_w - depth_indent).max(200.0);
                let avail_nested_outer_w = (max_parent_outer_w - depth_indent).max(200.0);
                let status_outer_w = avail_nested_outer_w.min(760.0);
                max_row_width = max_row_width.max(status_outer_w + 24.0);

                let mut hdr_row = row![text(quote_hdr).size(s_body).color(p.accent)]
                    .spacing(8)
                    .align_y(iced::Alignment::Center);
                if !for_screenshot {
                    let unnest_path = current_path.to_vec();
                    let unnest_btn = button(text("✕").size(10).wrapping(Wrapping::None))
                        .on_press(PostStreamMessage::QuoteLeftClicked {
                            path: unnest_path,
                            target: QuoteTarget::Local(quoted_no),
                        })
                        .padding([1, 4])
                        .style(move |_theme, _status| iced::widget::button::Style {
                            background: Some(p.danger.into()),
                            text_color: p.text_primary,
                            border: iced::Border {
                                radius: 3.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        });
                    hdr_row = hdr_row
                        .push(Space::new().width(Length::Fill).boxed())
                        .push(unnest_btn.boxed());
                }

                let body_el: Element<'a, PostStreamMessage> = if !for_screenshot {
                    crate::gui::components::post_stream_view::render_cf_challenge_banner_iced(
                        domain,
                        url,
                        ctx.client
                            .cookie_store()
                            .has_unverified_clearance_ua_in_context(
                                domain,
                                ctx.client.is_private_scope(),
                            ),
                        Some(quoted_no),
                        ctx.font_scale,
                        palette,
                    )
                } else {
                    text(format!("Cloudflare Clearance Required ({domain})"))
                        .size(s_body)
                        .color(p.accent_orange)
                        .boxed()
                };

                let col = iced::widget::column![hdr_row, body_el]
                    .spacing(6)
                    .width(Length::Fixed(stream_avail_nested_w.min(760.0)));
                elements.push(
                    row![Space::new().width(Length::Fixed(20.0)), col]
                        .spacing(4)
                        .boxed(),
                );
                continue;
            }

            let status_opt: Option<(String, bool)> =
                match ctx.tab_state.cross_quote_states().get(&quoted_no) {
                    Some(CrossQuoteState::Loading {
                        board_code,
                        post_key,
                        ..
                    }) => Some((
                        format!(
                            "↳ /{}/#{} — Fetching thread…",
                            board_code,
                            format_post_key_display(*post_key)
                        ),
                        false,
                    )),
                    Some(CrossQuoteState::NotFound {
                        board_code,
                        post_key,
                    }) => Some((
                        format!(
                            "↳ /{}/#{} — Not found on 4chan or external archives",
                            board_code,
                            format_post_key_display(*post_key)
                        ),
                        true,
                    )),
                    Some(
                        CrossQuoteState::Resolved { .. }
                        | CrossQuoteState::CloudflareChallenge { .. },
                    ) => None,
                    None => continue,
                };

            if let Some((status_label, is_not_found)) = status_opt {
                let nested_bg = if child_idx % 2 == 0 {
                    p.bg_input
                } else {
                    p.bg_input_alt
                };
                let is_nested_focused = !for_screenshot
                    && ctx.tab_state.focused_nested_path() == Some(child_path.as_slice());
                let border_color = if is_nested_focused {
                    p.accent
                } else {
                    p.border_subtle
                };
                let border_width = if is_nested_focused { 1.5 } else { 1.0 };
                let fg = if is_not_found { p.text_muted } else { p.accent };
                let s_body = (11.0 * ctx.font_scale.clamp(0.5, 3.0)).round();

                let stream_avail_parent_w = (ctx.viewport_width - 24.0).max(200.0);
                let max_parent_outer_w = ctx.effective_max_card_width(stream_avail_parent_w);
                let depth_indent = (child_path.len().saturating_sub(1) as f32) * 40.0 + 16.0;
                let stream_avail_nested_w = (stream_avail_parent_w - depth_indent).max(200.0);
                let avail_nested_outer_w = (max_parent_outer_w - depth_indent).max(200.0);
                let (status_w_len, status_outer_w) = match ctx.post_card_width_mode {
                    PostCardWidthMode::Expand => (Length::Fill, stream_avail_nested_w),
                    PostCardWidthMode::Fixed => (Length::Fixed(avail_nested_outer_w), avail_nested_outer_w),
                    PostCardWidthMode::Tight => {
                        let w = 420.0_f32.min(stream_avail_nested_w);
                        (Length::Fixed(w), w)
                    }
                };
                max_row_width = max_row_width.max(status_outer_w + 24.0);

                let mut hdr_row = row![text(status_label).size(s_body).color(fg)]
                    .spacing(8)
                    .align_y(iced::Alignment::Center);
                if !for_screenshot {
                    let unnest_path = current_path.to_vec();
                    let unnest_btn = button(text("✕").size(10).wrapping(Wrapping::None))
                        .on_press(PostStreamMessage::QuoteLeftClicked {
                            path: unnest_path,
                            target: QuoteTarget::Local(quoted_no),
                        })
                        .padding([1, 4])
                        .style(move |_theme, _status| iced::widget::button::Style {
                            background: Some(p.danger.into()),
                            text_color: p.text_primary,
                            border: iced::Border {
                                radius: 3.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        });
                    hdr_row = hdr_row
                        .push(Space::new().width(Length::Fill).boxed())
                        .push(unnest_btn.boxed());
                }

                let inner_card = container(hdr_row)
                    .id(post_path_card_id(&child_path))
                    .padding(8)
                    .width(status_w_len)
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(nested_bg.into()),
                        border: iced::Border {
                            color: border_color,
                            width: border_width,
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    });

                let card_el: Element<'a, PostStreamMessage> = if for_screenshot {
                    inner_card.boxed()
                } else {
                    mouse_area(inner_card)
                        .on_press(PostStreamMessage::NestedPostFocused(child_path))
                        .boxed()
                };
                let row_len = if matches!(status_w_len, Length::Fixed(_)) {
                    Length::Fixed(status_outer_w + 24.0)
                } else {
                    Length::Fill
                };
                elements.push(
                    row![Space::new().width(Length::Fixed(20.0)), card_el]
                        .spacing(4)
                        .width(row_len)
                        .boxed(),
                );
                continue;
            }
        }

        let resolved_info = if is_cross {
            ctx.tab_state
                .cross_post_by_child_key(quoted_no)
                .map(|(p, t_no, b_code)| NestedPostInfo {
                    post: p,
                    board_code: b_code,
                    thread_no: t_no,
                    show_board_code: true,
                })
        } else {
            find_post(quoted_no)
        };

        if let Some(info) = resolved_info {
            let quoted_post = info.post;

            let num_prefix = if info.show_board_code {
                format!("↳ /{}/#", info.board_code)
            } else {
                "↳ #".to_string()
            };

            let quoted_key = quoted_post.stream_key();
            let comment_cache_key = if is_cross { quoted_no } else { quoted_key };
            let empty_you_map: HashMap<u64, String> = HashMap::new();
            let child_you_map = ctx
                .tab_state
                .you_posts_for_board(host_board, info.board_code)
                .unwrap_or(&empty_you_map);
            let is_you = child_you_map.contains_key(&quoted_post.no);
            let quotes_you =
                ctx.tab_state
                    .quotes_you_post_on_board(host_board, info.board_code, quoted_post);

            let nested_replies = if is_cross {
                ctx.tab_state
                    .cross_threads_replies()
                    .get(&(info.board_code.to_string(), info.thread_no))
                    .and_then(|m| m.get(&quoted_key))
                    .cloned()
                    .unwrap_or_default()
            } else {
                replies_map.get(&quoted_key).cloned().unwrap_or_default()
            };
            let replies_count = nested_replies.len();
            let replies_row =
                crate::gui::components::rich_comment::render_reply_backlinks_with_you(
                    nested_replies,
                    &child_path,
                    p.bg_card,
                    10.0,
                    palette,
                    child_you_map,
                    |action| match action {
                        QuoteAction::LeftClicked { path, target } => {
                            PostStreamMessage::QuoteLeftClicked { path, target }
                        }
                        QuoteAction::RightClicked { path, target } => {
                            PostStreamMessage::QuoteRightClickedAt { path, target }
                        }
                    },
                );

            let comment_el = quoted_post.com.as_deref().map(|com| {
                render_selectable_comment_with_you(
                    ctx,
                    com,
                    &child_path,
                    comment_cache_key,
                    11.0,
                    child_you_map,
                )
            });

            let (deeper_children, deeper_max_row_w) = render_nested_replies_with_width_and_board(
                host_board,
                &child_path,
                find_post,
                replies_map,
                for_screenshot,
                ctx,
            );

            let stream_avail_parent_w = (ctx.viewport_width - 24.0).max(200.0);
            let max_parent_outer_w = ctx.effective_max_card_width(stream_avail_parent_w);
            let depth_indent = (child_path.len().saturating_sub(1) as f32) * 40.0 + 16.0;
            let stream_avail_nested_w = (stream_avail_parent_w - depth_indent).max(200.0);
            let avail_nested_outer_w = (max_parent_outer_w - depth_indent).max(200.0);
            let available_h = (ctx.viewport_height - 110.0).max(200.0);

            let nested_media_mode = ctx.tab_state.media_expansion_mode_at_path(&child_path);
            let ext_media_no = if is_cross { quoted_no } else { quoted_post.no };
            let (nested_file_info, nested_media, should_push_down, _) =
                build_thread_post_media_with_zoom(
                ctx.with_layout(stream_avail_nested_w + 24.0, available_h, 110.0),
                PostMediaRequest {
                    board_code: info.board_code,
                    thread_no: info.thread_no,
                    post: quoted_post,
                    current_path: &child_path,
                    expansion_mode: nested_media_mode,
                    on_toggle_media: (!for_screenshot)
                        .then(|| PostStreamMessage::ToggleExpandMedia(child_path.clone())),
                    on_toggle_zoom: (!for_screenshot)
                        .then(|| PostStreamMessage::ToggleZoomMedia(child_path.clone())),
                    on_open_external: (!for_screenshot)
                        .then_some(PostStreamMessage::OpenMediaExternal(ext_media_no)),
                    layout: PostMediaLayoutConfig {
                        max_inner_width: (avail_nested_outer_w - 16.0).max(160.0),
                        max_expanded_height: available_h,
                        col_gap: 10.0,
                        extra_min_text_width: 0.0,
                    },
                },
            );

            let is_expanded_media = nested_media_mode.is_expanded();
            let source_pill_lbl = is_cross.then(|| format!("/{}/#{}", info.board_code, info.thread_no));
            let mut leading_items = Vec::new();
            if let Some(ref lbl) = source_pill_lbl {
                leading_items.push(HeaderItemSpec {
                    label: lbl,
                    font_size: 11.0,
                    horizontal_padding: 8.0,
                });
            }
            let unnest_spec = [HeaderItemSpec {
                label: "✕",
                font_size: 10.0,
                horizontal_padding: 8.0,
            }];
            let right_items: &[HeaderItemSpec<'_>] = if for_screenshot { &[] } else { &unnest_spec };
            let (nested_card_len, nested_outer_w) = resolve_post_card_width_with_mode(
                ctx,
                stream_avail_nested_w,
                &PostCardWidthSpec {
                    post: quoted_post,
                    font_scale: ctx.font_scale,
                    is_compact: true,
                    horizontal_padding: 16.0,
                    max_outer_width: avail_nested_outer_w,
                    max_stream_width: stream_avail_nested_w,
                    max_expanded_height: available_h,
                    max_thumb_box: 110.0,
                    is_expanded_media,
                    show_file_info: quoted_post.archive_media_unavailable,
                    replies_count,
                    clean_comment: None,
                    number_prefix: &num_prefix,
                    has_number_button: !for_screenshot,
                    has_select_button: false,
                    has_delete_button: false,
                    is_you,
                    quotes_you,
                    is_matched: false,
                    show_op_badge: false,
                    show_sticky_badge: false,
                    show_deleted_badge: false,
                    leading_header_items: &leading_items,
                    trailing_header_items: &[],
                    right_header_items: right_items,
                    min_inner_width: deeper_max_row_w,
                    body_footer_min_width: 0.0,
                },
                nested_media_mode,
            );
            max_row_width = max_row_width.max(nested_outer_w + 24.0);

            let nested_bg = if child_idx % 2 == 0 {
                p.bg_input
            } else {
                p.bg_input_alt
            };
            let is_nested_focused =
                !for_screenshot && ctx.tab_state.focused_nested_path() == Some(child_path.as_slice());

            let mut card = PostCard::new(quoted_post, child_idx, palette)
                .flag_from_ctx(ctx)
                .id(post_path_card_id(&child_path))
                .body_id(post_body_path_card_id(&child_path))
                .compact(true)
                .show_subject_when_compact(true)
                .for_screenshot(for_screenshot)
                .padding(8)
                .card_width(nested_card_len)
                .font_scale(ctx.font_scale)
                .number_prefix(num_prefix)
                .number_color(p.accent)
                .focused(is_nested_focused)
                .is_you(is_you)
                .quotes_you(quotes_you)
                .background(nested_bg)
                .file_info(if quoted_post.archive_media_unavailable {
                    nested_file_info.or_else(|| {
                        Some(
                            text("[File unavailable on archive]")
                                .size((10.0 * ctx.font_scale).round())
                                .color(p.text_muted)
                                .boxed(),
                        )
                    })
                } else {
                    None
                })
                .media(nested_media, should_push_down)
                .replies_row(replies_row)
                .comment(comment_el);

            if let Some(lbl) = source_pill_lbl {
                let source_badge_inner = container(
                    text(lbl)
                        .size(11)
                        .wrapping(Wrapping::None)
                        .color(p.accent),
                )
                .padding([1, 4])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_input.into()),
                    border: iced::Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                });
                if for_screenshot {
                    card = card.push_leading_header(source_badge_inner);
                } else {
                    let source_badge = mouse_area(source_badge_inner)
                        .on_press(PostStreamMessage::OpenThread {
                            board_code: info.board_code.to_string(),
                            thread_no: info.thread_no,
                            post_no: quoted_key,
                        })
                        .interaction(iced::mouse::Interaction::Pointer);
                    card = card.push_leading_header(source_badge);
                }
            }

            if !for_screenshot {
                let unnest_path = current_path.to_vec();
                let unnest_btn = button(text("✕").size(10).wrapping(Wrapping::None))
                    .on_press(PostStreamMessage::QuoteLeftClicked {
                        path: unnest_path,
                        target: QuoteTarget::Local(quoted_no),
                    })
                    .padding([1, 4])
                    .style(move |_theme, _status| iced::widget::button::Style {
                        background: Some(p.danger.into()),
                        text_color: p.text_primary,
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                let num_right_msg = if is_cross {
                    PostStreamMessage::OpenThread {
                        board_code: info.board_code.to_string(),
                        thread_no: info.thread_no,
                        post_no: quoted_key,
                    }
                } else {
                    PostStreamMessage::QuoteRightClicked {
                        target: QuoteTarget::Local(quoted_key),
                    }
                };
                card = card
                    .push_right_header(unnest_btn)
                    .on_number_click(PostStreamMessage::QuotePostInThread {
                        board_code: info.board_code.to_string(),
                        thread_no: info.thread_no,
                        post_no: quoted_key,
                    })
                    .on_number_right_click(num_right_msg)
                    .on_press(PostStreamMessage::NestedPostFocused(child_path));
            }

            for child in deeper_children {
                card = card.push_extra_child(child);
            }

            let row_len = if matches!(nested_card_len, Length::Fixed(_)) {
                Length::Fixed(nested_outer_w + 24.0)
            } else {
                Length::Fill
            };
            let indented_nested = row![Space::new().width(Length::Fixed(20.0)), card.view()]
                .spacing(4)
                .width(row_len);

            elements.push(indented_nested.boxed());
        }
    }

    (elements, max_row_width)
}
