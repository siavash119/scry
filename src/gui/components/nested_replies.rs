use std::collections::HashMap;
use iced::widget::{button, column, container, mouse_area, row, text, Space};
use iced::{Alignment, Element, Length, Widget};

use crate::gui::components::post_card::{
    build_thread_post_media, resolve_post_card_width, PostCardWidthSpec,
};
use crate::gui::components::rich_comment::{render_selectable_comment, QuoteAction};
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
    ctx: ViewContext<'a, '_>,
) -> Vec<Element<'a, PostStreamMessage>> {
    render_nested_replies_with_width(current_path, find_post, replies_map, ctx).0
}

pub fn render_nested_replies_with_width<'a>(
    current_path: &[u64],
    find_post: &impl Fn(u64) -> Option<NestedPostInfo<'a>>,
    replies_map: &HashMap<u64, Vec<u64>>,
    ctx: ViewContext<'a, '_>,
) -> (Vec<Element<'a, PostStreamMessage>>, f32) {
    let mut elements: Vec<Element<'a, PostStreamMessage>> = Vec::new();
    let mut max_row_width = 0.0f32;
    let palette = ctx.palette;
    let p = *palette;
    let scale = ctx.font_scale.clamp(0.5, 3.0);
    let s_nested = (11.0 * scale).round();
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

            let unnest_path = current_path.to_vec();
            let unnest_no = quoted_no;
            let unnest_btn = button(text("✕").size(10))
                .on_press(PostStreamMessage::QuoteLeftClicked {
                    path: unnest_path,
                    target: QuoteTarget::Local(unnest_no),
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

            let header_title = if info.show_board_code {
                format!("↳ /{}/#{}", info.board_code, quoted_post.no)
            } else {
                format!("↳ #{}", quoted_post.no)
            };

            let post_number_btn = mouse_area(
                text(header_title)
                    .size((11.0 * scale).round())
                    .color(p.accent),
            )
            .on_press(PostStreamMessage::QuotePost(quoted_post.no))
            .on_right_press(PostStreamMessage::QuoteRightClicked {
                target: QuoteTarget::Local(quoted_post.no),
            })
            .interaction(iced::mouse::Interaction::Pointer);

            let mut nested_header = row![post_number_btn].spacing(6).align_y(Alignment::Center);

            if ctx.tab_state.is_you_post(quoted_post.no) {
                nested_header = nested_header.push(
                    container(text("(You)").size((9.0 * scale).round()).color(p.bg_base))
                        .padding([1, 4])
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(p.accent_green.into()),
                            border: iced::Border {
                                radius: 2.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                        .boxed(),
                );
            } else if ctx.tab_state.quotes_you_post(quoted_post) {
                nested_header = nested_header.push(
                    container(text("↩ (You)").size((9.0 * scale).round()).color(p.bg_base))
                        .padding([1, 4])
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(p.accent_orange.into()),
                            border: iced::Border {
                                radius: 2.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        })
                        .boxed(),
                );
            }

            if let Some(code) = &quoted_post.country {
                let flag_widget = crate::gui::components::render_flag_badge(
                    ctx.storage_dir,
                    code,
                    quoted_post.country_name.as_deref(),
                    palette,
                );
                nested_header = nested_header.push(flag_widget);
            }

            nested_header = nested_header.push(
                text(quoted_post.clean_name())
                    .size((11.0 * scale).round())
                    .color(p.text_secondary)
                    .boxed(),
            );

            if let Some(now) = &quoted_post.now {
                nested_header = nested_header.push(
                    text(now)
                        .size((10.0 * scale).round())
                        .color(p.text_muted)
                        .boxed(),
                );
            }
            nested_header = nested_header.push(Space::new().width(Length::Fill).boxed());
            nested_header = nested_header.push(unnest_btn.boxed());

            let mut nested_col = column![nested_header].spacing(4).width(Length::Fill);

            if let Some(sub) = quoted_post.clean_sub() {
                nested_col = nested_col.push(text(sub).size(s_nested).color(p.text_primary).boxed());
            }

            // Replies to this nested post
            let nested_replies = replies_map.get(&quoted_post.no).cloned().unwrap_or_default();
            if let Some(r_row) = crate::gui::components::rich_comment::render_reply_backlinks_with_you(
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
            ) {
                nested_col = nested_col.push(r_row);
            }

            if let Some(com) = &quoted_post.com {
                nested_col = nested_col.push(render_selectable_comment(
                    ctx,
                    com,
                    &child_path,
                    quoted_post.no,
                    11.0,
                ));
            }

            let indent_offset = (child_path.len() as f32 * 20.0) + 48.0;
            let nested_available_w = (ctx.viewport_width - indent_offset).max(200.0);
            let available_h = (ctx.viewport_height - 110.0).max(200.0);

            let (_, nested_media, should_push_down) = build_thread_post_media(
                ctx.with_layout(nested_available_w, available_h, 110.0),
                info.board_code,
                info.thread_no,
                quoted_post,
                &child_path,
                PostStreamMessage::ToggleExpandMedia(child_path.clone()),
                Some(PostStreamMessage::OpenMediaExternal(quoted_post.no)),
            );

            let mut nested_card_col = column![].spacing(6);
            if let Some(media) = nested_media {
                if should_push_down {
                    nested_card_col = nested_card_col.push(media.boxed());
                    nested_card_col = nested_card_col.push(nested_col.boxed());
                } else {
                    let nested_row = row![media, nested_col].spacing(6).align_y(Alignment::Start);
                    nested_card_col = nested_card_col.push(nested_row.boxed());
                }
            } else {
                nested_card_col = nested_card_col.push(nested_col.boxed());
            }

            // Recursively render deeper nested replies using child_path
            let (deeper_children, deeper_max_row_w) =
                render_nested_replies_with_width(&child_path, find_post, replies_map, ctx);

            let max_parent_outer_w = ctx.effective_max_card_width(ctx.viewport_width - 24.0);
            let depth_indent = (child_path.len().saturating_sub(1) as f32) * 40.0 + 16.0;
            let avail_nested_outer_w = (max_parent_outer_w - depth_indent).max(200.0);
            let is_expanded_media = ctx.tab_state.expanded_media.contains(&child_path);
            let replies_count = replies_map.get(&quoted_post.no).map_or(0, Vec::len);
            let mut extra_hdr_w = 32.0; // unnest '✕' button + spacing
            if info.show_board_code {
                extra_hdr_w += 36.0;
            }
            if ctx.tab_state.is_you_post(quoted_post.no)
                || ctx.tab_state.quotes_you_post(quoted_post)
            {
                extra_hdr_w += 52.0;
            }
            let (nested_card_len, nested_outer_w) = resolve_post_card_width(
                ctx,
                avail_nested_outer_w,
                &PostCardWidthSpec {
                    post: quoted_post,
                    font_scale: ctx.font_scale,
                    is_compact: true,
                    horizontal_padding: 16.0,
                    max_outer_width: avail_nested_outer_w,
                    max_thumb_box: 110.0,
                    is_expanded_media,
                    show_file_info: false,
                    replies_count,
                    clean_comment: None,
                    extra_header_width: extra_hdr_w,
                    min_inner_width: deeper_max_row_w,
                },
            );
            max_row_width = max_row_width.max(nested_outer_w + 24.0);

            let (nested_card_content, nested_outer_padding): (
                Element<'a, PostStreamMessage>,
                iced::Padding,
            ) = if deeper_children.is_empty() {
                let body_container = container(nested_card_col)
                    .id(post_body_path_card_id(&child_path))
                    .padding(8)
                    .width(Length::Fill)
                    .boxed();
                (body_container, 0.0.into())
            } else {
                let body_container = container(nested_card_col)
                    .id(post_body_path_card_id(&child_path))
                    .padding(iced::Padding {
                        top: 8.0,
                        right: 0.0,
                        bottom: 0.0,
                        left: 0.0,
                    })
                    .width(Length::Fill)
                    .boxed();
                let mut deeper_col = column![].spacing(6).width(Length::Fill);
                for child in deeper_children {
                    deeper_col = deeper_col.push(child);
                }
                let deeper_container = container(deeper_col)
                    .padding(iced::Padding {
                        top: 0.0,
                        right: 0.0,
                        bottom: 8.0,
                        left: 0.0,
                    })
                    .width(Length::Fill)
                    .boxed();
                (
                    column![body_container, deeper_container]
                        .spacing(12)
                        .width(Length::Fill)
                        .boxed(),
                    iced::Padding {
                        top: 0.0,
                        right: 8.0,
                        bottom: 0.0,
                        left: 8.0,
                    },
                )
            };

            let nested_bg = if child_idx % 2 == 0 {
                p.bg_input
            } else {
                p.bg_input_alt
            };

            let is_nested_focused =
                ctx.tab_state.focused_nested_path.as_deref() == Some(child_path.as_slice());
            let border_color = if is_nested_focused { p.accent } else { p.border_color };
            let border_width = if is_nested_focused { 2.0 } else { 1.0 };

            let nested_card = container(nested_card_content)
                .id(post_path_card_id(&child_path))
                .padding(nested_outer_padding)
                .width(nested_card_len)
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(nested_bg.into()),
                    border: iced::Border {
                        color: border_color,
                        width: border_width,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                });

            let interactive_card = mouse_area(nested_card)
                .on_press(PostStreamMessage::NestedPostFocused(child_path.clone()))
                .interaction(iced::mouse::Interaction::Pointer);

            let row_len = if matches!(nested_card_len, Length::Fixed(_)) {
                Length::Shrink
            } else {
                Length::Fill
            };
            let indented_nested = row![
                Space::new().width(Length::Fixed(20.0)),
                interactive_card,
            ]
            .spacing(4)
            .width(row_len);

            elements.push(indented_nested.boxed());
        }
    }

    (elements, max_row_width)
}
