use iced::Widget;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, text_editor, Id, Space};
use iced::{Alignment, Element, Length};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::iced_ui::components::post_card::{build_thread_post_media, PostCard};
use crate::iced_ui::components::rich_comment::{
    chan_highlighter_format, render_comment_with_clickable_quotes, render_reply_backlinks,
    ChanHighlighter, QuoteAction,
};
use crate::iced_ui::components::toolbar::Toolbar;
use crate::iced_ui::gif::GifAnimation;
use crate::iced_ui::theme::AppPalette;
use crate::model::api::post::{Post, QuoteTarget};

pub const CONTAINER_SCROLLABLE_ID: &str = "container_scrollable";

pub fn container_post_card_id(post_no: u64) -> Id {
    Id::from(format!("container_post_card_{}", post_no))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedPostItem {
    pub post: Post,
    pub board_code: String,
    pub thread_no: u64,
}

#[derive(Debug, Clone)]
pub enum ContainerMessage {
    FilterChanged(String),
    Refresh,
    PostFocused(usize),
    ToggleExpandMedia(Vec<u64>),
    RequestLoadGif(PathBuf),
    QuoteLeftClicked {
        path: Vec<u64>,
        target: QuoteTarget,
    },
    QuoteRightClicked {
        target: QuoteTarget,
    },
    CommentAction {
        path: Vec<u64>,
        post_no: u64,
        action: iced::widget::text_editor::Action,
    },
    OpenThread {
        board_code: String,
        thread_no: u64,
        post_no: u64,
    },
    Scrolled(iced::widget::scrollable::Viewport),
}

pub struct ContainerMergedView;

impl ContainerMergedView {
    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(
        container_title: &'a str,
        child_thread_count: usize,
        merged_posts: &'a [MergedPostItem],
        search_filter: &'a str,
        is_refreshing: bool,
        focused_idx: usize,
        storage_dir: &'a Path,
        nested_quotes: &'a [(Vec<u64>, u64)],
        expanded_media: &'a [Vec<u64>],
        comment_contents: &'a HashMap<Vec<u64>, text_editor::Content>,
        gif_cache: &'a HashMap<PathBuf, GifAnimation>,
        elapsed: Duration,
        viewport_height: f32,
        viewport_width: f32,
        highlight_matches: Option<&[usize]>,
        font_scale: f32,
        palette: &'a AppPalette,
    ) -> Element<'a, ContainerMessage> {
        let p = *palette;
        let scale = font_scale.clamp(0.5, 3.0);
        let s_body = (13.0 * scale).round();

        let toolbar_container = Toolbar::new(palette)
            .title(format!("Container: {}", container_title))
            .push_pill(format!("{} threads", child_thread_count))
            .push_pill(format!("{} merged posts", merged_posts.len()))
            .search("Search merged posts...", search_filter, ContainerMessage::FilterChanged)
            .refresh(is_refreshing, ContainerMessage::Refresh)
            .view();

        // 1. Precompute O(1) reply backlink map across all merged child posts
        let mut replies_map: HashMap<u64, Vec<u64>> = HashMap::new();
        for item in merged_posts {
            for q in item.post.extract_reply_quotes() {
                replies_map.entry(q).or_default().push(item.post.no);
            }
        }

        let mut post_list = column![].spacing(8).padding(8);

        if merged_posts.is_empty() {
            post_list = post_list.push(
                container(
                    text(if child_thread_count == 0 {
                        "No child threads inside this container. Add threads to view merged posts!"
                    } else {
                        "Loading merged child thread posts..."
                    })
                    .size(14)
                    .color(p.text_muted),
                )
                .padding(24)
                .center_x(Length::Fill)
                .boxed(),
            );
        } else {
            let q = search_filter.trim().to_lowercase();
            for (idx, item) in merged_posts.iter().enumerate() {
                let post = &item.post;
                let sub = post.clean_sub().unwrap_or_default();
                let com = post.clean_com().unwrap_or_default();
                let name = post.clean_name();

                if !q.is_empty()
                    && !sub.to_lowercase().contains(&q)
                    && !com.to_lowercase().contains(&q)
                    && !name.to_lowercase().contains(&q)
                    && !post.no.to_string().contains(&q)
                {
                    continue;
                }

                let is_focused = idx == focused_idx;
                let is_matched = highlight_matches.map(|m| m.contains(&idx)).unwrap_or(false);
                let current_path = vec![post.no];

                let source_badge = mouse_area(
                    container(text(format!("/{}/#{}", item.board_code, item.thread_no)).size(11).color(p.accent))
                        .padding([1, 4])
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(p.bg_input.into()),
                            border: iced::Border {
                                color: p.border_color,
                                width: 1.0,
                                radius: 3.0.into(),
                            },
                            ..Default::default()
                        }),
                )
                .on_press(ContainerMessage::OpenThread {
                    board_code: item.board_code.clone(),
                    thread_no: item.thread_no,
                    post_no: post.no,
                })
                .interaction(iced::mouse::Interaction::Pointer);

                let is_expanded = post.has_file() && expanded_media.contains(&current_path);

                let (file_info, media, should_push_down) = build_thread_post_media(
                    storage_dir,
                    &item.board_code,
                    item.thread_no,
                    post,
                    &current_path,
                    is_expanded,
                    gif_cache,
                    elapsed,
                    viewport_width,
                    viewport_height,
                    175.0,
                    palette,
                    ContainerMessage::ToggleExpandMedia(current_path.clone()),
                    None,
                );

                // Reply backlinks row for this post
                let empty_replies = Vec::new();
                let replies_to_this = replies_map.get(&post.no).unwrap_or(&empty_replies);
                let reply_buttons = render_reply_backlinks(
                    replies_to_this.clone(),
                    &current_path,
                    p.bg_input,
                    11.0,
                    palette,
                    |action| match action {
                        QuoteAction::LeftClicked { path, target } => ContainerMessage::QuoteLeftClicked { path, target },
                        QuoteAction::RightClicked { target } => ContainerMessage::QuoteRightClicked { target },
                    },
                );

                // Comment element with interactive quotes
                let com_element: Option<Element<'a, ContainerMessage>> = if let Some(com) = &post.com {
                    if let Some(content) = comment_contents.get(&current_path) {
                        let post_no = post.no;
                        let path_cloned = current_path.clone();
                        let editor = text_editor(content)
                            .size(s_body)
                            .padding(0)
                            .highlight_with::<ChanHighlighter>((), chan_highlighter_format)
                            .style(move |_theme, _status| iced::widget::text_editor::Style {
                                background: iced::Background::Color(iced::Color::TRANSPARENT),
                                border: iced::Border::default(),
                                placeholder: p.text_muted,
                                value: p.text_primary,
                                selection: p.accent,
                            })
                            .on_action(move |action| ContainerMessage::CommentAction {
                                path: path_cloned.clone(),
                                post_no,
                                action,
                            });
                        Some(editor.boxed())
                    } else {
                        Some(render_comment_with_clickable_quotes(
                            com,
                            &current_path,
                            font_scale,
                            palette,
                            |action| match action {
                                QuoteAction::LeftClicked { path, target } => ContainerMessage::QuoteLeftClicked { path, target },
                                QuoteAction::RightClicked { target } => ContainerMessage::QuoteRightClicked { target },
                            },
                        ))
                    }
                } else {
                    None
                };

                let card = PostCard::new(post, storage_dir, idx, palette)
                    .id(container_post_card_id(post.no))
                    .focused(is_focused)
                    .matched(is_matched)
                    .font_scale(font_scale)
                    .push_leading_header(source_badge)
                    .file_info(file_info)
                    .media(media, should_push_down)
                    .replies_row(reply_buttons)
                    .comment(com_element)
                    .on_press(ContainerMessage::PostFocused(idx))
                    .view();
                let mut card_col = column![card].spacing(4);

                // Nested reply children
                let nested_children = Self::render_nested_replies(
                    &current_path,
                    merged_posts,
                    &replies_map,
                    nested_quotes,
                    expanded_media,
                    storage_dir,
                    gif_cache,
                    elapsed,
                    viewport_height,
                    viewport_width,
                    comment_contents,
                    font_scale,
                    palette,
                );
                for child in nested_children {
                    card_col = card_col.push(child);
                }

                post_list = post_list.push(card_col.boxed());
            }
        }

        let main_layout = column![
            toolbar_container,
            scrollable(post_list)
                .id(Id::new(CONTAINER_SCROLLABLE_ID))
                .on_scroll(|scroll| ContainerMessage::Scrolled(scroll.viewport))
                .height(Length::Fill),
        ]
        .width(Length::Fill)
        .height(Length::Fill);

        container(main_layout)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_base.into()),
                ..Default::default()
            })
            .boxed()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_nested_replies<'a>(
        current_path: &[u64],
        merged_posts: &'a [MergedPostItem],
        replies_map: &HashMap<u64, Vec<u64>>,
        nested_quotes: &'a [(Vec<u64>, u64)],
        expanded_media: &'a [Vec<u64>],
        storage_dir: &'a Path,
        gif_cache: &'a HashMap<PathBuf, GifAnimation>,
        elapsed: Duration,
        viewport_height: f32,
        viewport_width: f32,
        comment_contents: &'a HashMap<Vec<u64>, text_editor::Content>,
        font_scale: f32,
        palette: &'a AppPalette,
    ) -> Vec<Element<'a, ContainerMessage>> {
        let p = *palette;
        let scale = font_scale.clamp(0.5, 3.0);
        let s_nested = (12.0 * scale).round();
        let mut elements = Vec::new();
        if current_path.len() > 15 {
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
            if let Some(item) = merged_posts.iter().find(|i| i.post.no == quoted_no) {
                let quoted_post = &item.post;
                let mut child_path = current_path.to_vec();
                child_path.push(quoted_no);

                let unnest_path = current_path.to_vec();
                let unnest_no = quoted_no;
                let unnest_btn = button(text("✕").size(10))
                    .on_press(ContainerMessage::QuoteLeftClicked {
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

                let mut nested_header = row![
                    text(format!("↳ /{}/#{}", item.board_code, quoted_post.no))
                        .size((11.0 * scale).round())
                        .color(p.accent),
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
                    |action| match action {
                        QuoteAction::LeftClicked { path, target } => ContainerMessage::QuoteLeftClicked { path, target },
                        QuoteAction::RightClicked { target } => ContainerMessage::QuoteRightClicked { target },
                    },
                ) {
                    nested_col = nested_col.push(r_row);
                }

                if let Some(com) = &quoted_post.com {
                    if let Some(content) = comment_contents.get(&child_path) {
                        let post_no = quoted_post.no;
                        let path_cloned = child_path.clone();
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
                            .on_action(move |action| ContainerMessage::CommentAction {
                                path: path_cloned.clone(),
                                post_no,
                                action,
                            });
                        nested_col = nested_col.push(editor.boxed());
                    } else {
                        nested_col = nested_col.push(render_comment_with_clickable_quotes(
                            com,
                            &child_path,
                            font_scale,
                            palette,
                            |action| match action {
                                QuoteAction::LeftClicked { path, target } => ContainerMessage::QuoteLeftClicked { path, target },
                                QuoteAction::RightClicked { target } => ContainerMessage::QuoteRightClicked { target },
                            },
                        ));
                    }
                }

                let is_expanded = quoted_post.has_file() && expanded_media.contains(&child_path);
                let indent_offset = (child_path.len() as f32 * 20.0) + 48.0;
                let nested_available_w = (viewport_width - indent_offset).max(200.0);
                let available_h = (viewport_height - 110.0).max(200.0);

                let (_, nested_media, should_push_down) = build_thread_post_media(
                    storage_dir,
                    &item.board_code,
                    item.thread_no,
                    quoted_post,
                    &child_path,
                    is_expanded,
                    gif_cache,
                    elapsed,
                    nested_available_w,
                    available_h,
                    150.0,
                    palette,
                    ContainerMessage::ToggleExpandMedia(child_path.clone()),
                    None,
                );

                if let Some(media_widget) = nested_media {
                    if should_push_down {
                        nested_col = nested_col.push(media_widget);
                    } else {
                        nested_col = nested_col.push(row![media_widget].spacing(8).boxed());
                    }
                }

                // Recursively render any replies to this child
                let deeper_children = Self::render_nested_replies(
                    &child_path,
                    merged_posts,
                    replies_map,
                    nested_quotes,
                    expanded_media,
                    storage_dir,
                    gif_cache,
                    elapsed,
                    viewport_height,
                    viewport_width,
                    comment_contents,
                    font_scale,
                    palette,
                );
                for deeper in deeper_children {
                    nested_col = nested_col.push(deeper);
                }

                let bg_color = if child_idx % 2 == 0 { p.bg_input } else { p.bg_input_alt };
                let nested_card = container(nested_col)
                    .padding(8)
                    .width(Length::Fill)
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(bg_color.into()),
                        border: iced::Border {
                            color: p.border_color,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    });

                let indent_left = (child_path.len() as f32 * 14.0).min(100.0);
                let nested_row = row![
                    Space::new().width(Length::Fixed(indent_left)),
                    nested_card,
                ]
                .spacing(0)
                .width(Length::Fill);

                elements.push(nested_row.boxed());
            }
        }

        elements
    }
}
