use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use iced::widget::{button, column, container, mouse_area, row, text, text_editor, Space};
use iced::{Alignment, Element, Length, Widget};

use crate::iced_ui::components::post_card::build_thread_post_media;
use crate::iced_ui::components::rich_comment::{
    chan_highlighter_format, render_comment_with_clickable_quotes, render_reply_backlinks,
    ChanHighlighter, QuoteAction,
};
use crate::iced_ui::components::thread_view::post_path_card_id;
use crate::iced_ui::gif::GifAnimation;
use crate::iced_ui::theme::AppPalette;
use crate::model::api::post::Post;

pub struct NestedPostInfo<'a> {
    pub post: &'a Post,
    pub board_code: &'a str,
    pub thread_no: u64,
    pub show_board_code: bool,
}

/// Recursively collects all active nested post paths under `root_post_no` in visual pre-order depth-first traversal.
pub fn collect_nested_paths_in_order(
    root_post_no: u64,
    nested_quotes: &[(Vec<u64>, u64)],
) -> Vec<Vec<u64>> {
    let mut result = Vec::new();

    fn dfs(current_path: Vec<u64>, nested_quotes: &[(Vec<u64>, u64)], result: &mut Vec<Vec<u64>>) {
        let mut children = Vec::new();
        for (parent_path, quoted_no) in nested_quotes {
            if parent_path == &current_path {
                if current_path.len() > 12 || current_path.last() == Some(quoted_no) {
                    continue;
                }
                if !children.contains(quoted_no) {
                    children.push(*quoted_no);
                }
            }
        }
        children.sort_unstable();

        for child_no in children {
            let mut next_path = current_path.clone();
            next_path.push(child_no);
            result.push(next_path.clone());
            dfs(next_path, nested_quotes, result);
        }
    }

    dfs(vec![root_post_no], nested_quotes, &mut result);
    result
}

#[allow(clippy::too_many_arguments)]
pub fn render_nested_replies<'a, Message: 'a + Clone>(
    current_path: &[u64],
    find_post: &impl Fn(u64) -> Option<NestedPostInfo<'a>>,
    replies_map: &HashMap<u64, Vec<u64>>,
    nested_quotes: &'a [(Vec<u64>, u64)],
    storage_dir: &'a Path,
    expanded_media: &'a [Vec<u64>],
    gif_cache: &'a HashMap<PathBuf, GifAnimation>,
    elapsed: Duration,
    viewport_height: f32,
    viewport_width: f32,
    comment_contents: &'a HashMap<Vec<u64>, text_editor::Content>,
    font_scale: f32,
    palette: &'a AppPalette,
    focused_nested_path: Option<&[u64]>,
    on_unnest: &(impl Fn(Vec<u64>, u64) -> Message + 'static),
    on_comment_action: &'a (impl Fn(Vec<u64>, u64, iced::widget::text_editor::Action) -> Message + 'static),
    on_quote_click: &'a (impl Fn(QuoteAction) -> Message + 'static),
    on_toggle_expand: &(impl Fn(Vec<u64>) -> Message + 'static),
    on_open_media_external: &(impl Fn(u64) -> Message + 'static),
    on_focus_nested: &'a (impl Fn(Vec<u64>) -> Message + 'static),
) -> Vec<Element<'a, Message>> {
    let mut elements: Vec<Element<'a, Message>> = Vec::new();
    let p = *palette;
    let scale = font_scale.clamp(0.5, 3.0);
    let s_nested = (11.0 * scale).round();

    if nested_quotes.is_empty() {
        return elements;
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
                .on_press(on_unnest(unnest_path, unnest_no))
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

            let mut nested_header = row![
                text(header_title).size((11.0 * scale).round()).color(p.accent),
            ]
            .spacing(6)
            .align_y(Alignment::Center);

            if let Some(code) = &quoted_post.country {
                let flag_widget = crate::iced_ui::components::render_flag_badge(
                    storage_dir,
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
            if let Some(r_row) = render_reply_backlinks(
                nested_replies,
                &child_path,
                p.bg_card,
                10.0,
                palette,
                on_quote_click,
            ) {
                nested_col = nested_col.push(r_row);
            }

            if let Some(com) = &quoted_post.com {
                if let Some(content) = comment_contents.get(&child_path) {
                    let post_no = quoted_post.no;
                    let path_cloned = child_path.clone();
                    let on_comment = on_comment_action;
                    let editor = text_editor(content)
                        .size(s_nested)
                        .padding(0)
                        .highlight_with::<ChanHighlighter>((), chan_highlighter_format)
                        .style(move |_theme, _status| iced::widget::text_editor::Style {
                            background: iced::Background::Color(iced::Color::TRANSPARENT),
                            border: iced::Border::default(),
                            placeholder: p.text_muted,
                            value: p.text_primary,
                            selection: p.accent,
                        })
                        .on_action(move |action| on_comment(path_cloned.clone(), post_no, action));

                    nested_col = nested_col.push(editor.boxed());
                } else {
                    nested_col = nested_col.push(render_comment_with_clickable_quotes(
                        com,
                        &child_path,
                        font_scale,
                        palette,
                        on_quote_click,
                    ));
                }
            }

            let is_expanded = quoted_post.has_file() && expanded_media.contains(&child_path);
            let indent_offset = (child_path.len() as f32 * 20.0) + 48.0;
            let nested_available_w = (viewport_width - indent_offset).max(200.0);
            let available_h = (viewport_height - 110.0).max(200.0);

            let (_, nested_media, should_push_down) = build_thread_post_media(
                storage_dir,
                info.board_code,
                info.thread_no,
                quoted_post,
                &child_path,
                is_expanded,
                gif_cache,
                elapsed,
                nested_available_w,
                available_h,
                110.0,
                palette,
                on_toggle_expand(child_path.clone()),
                Some(on_open_media_external(quoted_post.no)),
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
            let deeper_children = render_nested_replies(
                &child_path,
                find_post,
                replies_map,
                nested_quotes,
                storage_dir,
                expanded_media,
                gif_cache,
                elapsed,
                viewport_height,
                viewport_width,
                comment_contents,
                font_scale,
                palette,
                focused_nested_path,
                on_unnest,
                on_comment_action,
                on_quote_click,
                on_toggle_expand,
                on_open_media_external,
                on_focus_nested,
            );

            for child in deeper_children {
                nested_card_col = nested_card_col.push(child);
            }

            let nested_bg = if child_idx % 2 == 0 {
                p.bg_input
            } else {
                p.bg_input_alt
            };

            let is_nested_focused = focused_nested_path == Some(child_path.as_slice());
            let border_color = if is_nested_focused { p.accent } else { p.border_color };
            let border_width = if is_nested_focused { 2.0 } else { 1.0 };

            let nested_card = container(nested_card_col)
                .id(post_path_card_id(&child_path))
                .padding(8)
                .width(Length::Fill)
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
                .on_press(on_focus_nested(child_path.clone()))
                .interaction(iced::mouse::Interaction::Pointer);

            let indented_nested = row![
                Space::new().width(Length::Fixed(20.0)),
                interactive_card,
            ]
            .spacing(4)
            .width(Length::Fill);

            elements.push(indented_nested.boxed());
        }
    }

    elements
}
