use std::collections::HashMap;
use iced::widget::text::Wrapping;
use iced::widget::{Space, button, row, text};
use iced::{Element, Length, Widget};

use crate::gui::components::post_card::{
    HeaderItemSpec, PostCard, PostCardWidthSpec, PostMediaLayoutConfig, PostMediaRequest,
    build_thread_post_media_with_zoom, resolve_post_card_width_with_mode,
};
use crate::gui::components::rich_comment::{QuoteAction, render_selectable_comment};
use crate::gui::components::thread_view::{post_body_path_card_id, post_path_card_id};
use crate::gui::components::{PostStreamMessage, ViewContext};
use crate::model::api::post::{Post, QuoteTarget};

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
    let mut elements: Vec<Element<'a, PostStreamMessage>> = Vec::new();
    let mut max_row_width = 0.0f32;
    let palette = ctx.palette;
    let p = *palette;
    let nested_quotes = &ctx.tab_state.nested_quotes;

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
        if let Some(info) = find_post(quoted_no) {
            let quoted_post = info.post;
            let mut child_path = current_path.to_vec();
            child_path.push(quoted_no);

            let num_prefix = if info.show_board_code {
                format!("↳ /{}/#", info.board_code)
            } else {
                "↳ #".to_string()
            };

            let quoted_key = quoted_post.stream_key();
            let is_you = ctx.tab_state.is_you_post(quoted_post.no);
            let quotes_you = ctx.tab_state.quotes_you_post(quoted_post);

            let nested_replies = replies_map.get(&quoted_key).cloned().unwrap_or_default();
            let replies_row =
                crate::gui::components::rich_comment::render_reply_backlinks_with_you(
                    nested_replies,
                    &child_path,
                    p.bg_card,
                    10.0,
                    palette,
                    &ctx.tab_state.you_posts,
                    |action| match action {
                        QuoteAction::LeftClicked { path, target } => {
                            PostStreamMessage::QuoteLeftClicked { path, target }
                        }
                        QuoteAction::RightClicked { target } => {
                            PostStreamMessage::QuoteRightClicked { target }
                        }
                    },
                );

            let comment_el = quoted_post
                .com
                .as_deref()
                .map(|com| render_selectable_comment(ctx, com, &child_path, quoted_key, 11.0));

            let (deeper_children, deeper_max_row_w) = render_nested_replies_with_width(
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
            let (_, nested_media, should_push_down, _) = build_thread_post_media_with_zoom(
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
                        .then_some(PostStreamMessage::OpenMediaExternal(quoted_post.no)),
                    layout: PostMediaLayoutConfig {
                        max_inner_width: (avail_nested_outer_w - 16.0).max(160.0),
                        max_expanded_height: available_h,
                        col_gap: 10.0,
                        extra_min_text_width: 0.0,
                    },
                },
            );

            let is_expanded_media = nested_media_mode.is_expanded();
            let replies_count = replies_map.get(&quoted_key).map_or(0, Vec::len);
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
                    show_file_info: false,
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
                    leading_header_items: &[],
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
                .media(nested_media, should_push_down)
                .replies_row(replies_row)
                .comment(comment_el);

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
                card = card
                    .push_right_header(unnest_btn)
                    .on_number_click(PostStreamMessage::QuotePostInThread {
                        board_code: info.board_code.to_string(),
                        thread_no: info.thread_no,
                        post_no: quoted_key,
                    })
                    .on_number_right_click(PostStreamMessage::QuoteRightClicked {
                        target: QuoteTarget::Local(quoted_key),
                    })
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
