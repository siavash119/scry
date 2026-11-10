use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, image, mouse_area, row, scrollable, text, text_editor, text_input, Id, Space};
use iced::{Alignment, Element, Length, Widget};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::iced_ui::components::post_card::{build_thread_post_media, PostCard};
use crate::iced_ui::components::rich_comment::{
    chan_highlighter_format, render_comment_with_clickable_quotes, render_reply_backlinks,
    ChanHighlighter, QuoteAction,
};
use crate::iced_ui::components::thread_view::{check_original_media_exists, format_filesize, ThreadViewMode};
use crate::iced_ui::components::toolbar::Toolbar;
use crate::iced_ui::gif::GifAnimation;
use crate::iced_ui::media::{calculate_thumbnail_size, resolve_thread_thumbnail};
use crate::iced_ui::theme::AppPalette;
use crate::model::api::post::{Post, QuoteTarget};

pub const CONTAINER_SCROLLABLE_ID: &str = "container_scrollable";

pub fn container_post_card_id(post_no: u64) -> Id {
    Id::from(format!("container_post_card_{}", post_no))
}

pub fn container_gallery_post_card_id(post_no: u64) -> Id {
    Id::from(format!("container_gallery_post_card_{}", post_no))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedPostItem {
    pub post: Post,
    pub board_code: String,
    pub thread_no: u64,
}

#[derive(Debug, Clone)]
pub enum ContainerMessage {
    ViewModeChanged(ThreadViewMode),
    FilterChanged(String),
    Refresh,
    PostFocused(usize),
    ToggleExpandMedia(Vec<u64>),
    OpenPostExternal(u64),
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
        view_mode: ThreadViewMode,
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
        filters: &[crate::model::filter::FilterRule],
    ) -> Element<'a, ContainerMessage> {
        let p = *palette;
        let scale = font_scale.clamp(0.5, 3.0);
        let s_body = (13.0 * scale).round();

        let total_posts = merged_posts.len();
        let total_images = merged_posts.iter().filter(|i| i.post.has_file()).count();

        let all_btn = button(text("All Posts"))
            .on_press(ContainerMessage::ViewModeChanged(ThreadViewMode::All))
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if view_mode == ThreadViewMode::All { Some(p.accent.into()) } else { None },
                text_color: p.text_primary,
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });

        let images_btn = button(text("📷 Images"))
            .on_press(ContainerMessage::ViewModeChanged(ThreadViewMode::ImagesOnly))
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if view_mode == ThreadViewMode::ImagesOnly { Some(p.accent.into()) } else { None },
                text_color: p.text_primary,
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });

        let gallery_btn = button(text("🖼 Gallery"))
            .on_press(ContainerMessage::ViewModeChanged(ThreadViewMode::Gallery))
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if view_mode == ThreadViewMode::Gallery { Some(p.accent.into()) } else { None },
                text_color: p.text_primary,
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });

        let toolbar = Toolbar::new(palette)
            .title(format!("📁 {}", container_title))
            .push_pill(format!("{} threads", child_thread_count))
            .push_pill(format!("{} posts", total_posts))
            .push_pill(format!("{} images", total_images))
            .push_right(all_btn)
            .push_right(images_btn)
            .push_right(gallery_btn)
            .refresh(is_refreshing, ContainerMessage::Refresh)
            .view();

        let search_input = text_input("Search posts, comments, authors, or #numbers...", search_filter)
            .id(iced::widget::Id::new(crate::iced_ui::components::toolbar::FILTER_POSTS_INPUT_ID))
            .on_input(ContainerMessage::FilterChanged)
            .padding(8)
            .width(Length::Fill);

        let search_row = container(search_input)
            .padding([8, 12])
            .width(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_surface.into()),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            });

        // 1. Precompute O(1) reply backlink map across all merged child posts
        let mut replies_map: HashMap<u64, Vec<u64>> = HashMap::new();
        for item in merged_posts {
            for q in item.post.extract_reply_quotes() {
                replies_map.entry(q).or_default().push(item.post.no);
            }
        }

        let body_content: Element<'a, ContainerMessage> = if view_mode == ThreadViewMode::Gallery {
            let mut cards = Vec::new();
            for (orig_idx, item) in merged_posts.iter().enumerate() {
                if !item.post.has_file() {
                    continue;
                }
                if !crate::iced_ui::app::state::is_post_visible(
                    &item.post,
                    &item.board_code,
                    view_mode,
                    search_filter,
                    filters,
                ) {
                    continue;
                }
                let is_focused = orig_idx == focused_idx;
                let card = Self::view_container_gallery_card(
                    item,
                    orig_idx,
                    is_focused,
                    storage_dir,
                    font_scale,
                    palette,
                );
                cards.push(card);
            }
            let gallery_grid = row(cards).spacing(12).wrap();
            scrollable(container(gallery_grid).padding(16))
                .id(Id::new(CONTAINER_SCROLLABLE_ID))
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(|s| ContainerMessage::Scrolled(s.viewport))
                .boxed()
        } else {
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
                for (idx, item) in merged_posts.iter().enumerate() {
                    if !crate::iced_ui::app::state::is_post_visible(
                        &item.post,
                        &item.board_code,
                        view_mode,
                        search_filter,
                        filters,
                    ) {
                        continue;
                    }

                    let post = &item.post;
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
                        Some(ContainerMessage::OpenPostExternal(post.no)),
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

            scrollable(post_list)
                .id(Id::new(CONTAINER_SCROLLABLE_ID))
                .on_scroll(|scroll| ContainerMessage::Scrolled(scroll.viewport))
                .height(Length::Fill)
                .boxed()
        };

        let main_layout = column![
            toolbar,
            search_row,
            body_content,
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
                    Some(ContainerMessage::OpenPostExternal(quoted_post.no)),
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

    #[allow(clippy::too_many_arguments)]
    fn view_container_gallery_card<'a>(
        item: &'a MergedPostItem,
        orig_idx: usize,
        is_focused: bool,
        storage_dir: &'a Path,
        font_scale: f32,
        palette: &AppPalette,
    ) -> Element<'a, ContainerMessage> {
        let p = *palette;
        let scale = font_scale.clamp(0.5, 3.0);
        let post = &item.post;
        let p_no = post.no;
        let board_code = &item.board_code;
        let thread_no = item.thread_no;

        // Header: Board pill, Post #, Name, Date
        let source_badge = container(text(format!("/{}/#{}", board_code, thread_no)).size(10).color(p.accent))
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

        let post_num_label = text(format!("#{}", p_no))
            .size((11.0 * scale).round())
            .color(p.accent);

        let date_str = post.now.as_deref().unwrap_or("");
        let date_label = text(date_str)
            .size((10.0 * scale).round())
            .color(p.text_muted);

        let card_header = row![source_badge, post_num_label, date_label]
            .spacing(4)
            .align_y(Alignment::Center);

        // 1. Thumbnail image & badges
        let (t_w, t_h) = calculate_thumbnail_size(post.tn_w, post.tn_h, post.w, post.h, 150.0);
        let thumb_element: Element<'a, ContainerMessage> = if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, board_code, thread_no, post) {
            let img = image(thumb_path)
                .width(t_w)
                .height(t_h)
                .content_fit(iced::ContentFit::Contain);

            let thumb_btn = button(img)
                .on_press(ContainerMessage::OpenPostExternal(p_no))
                .padding(0)
                .style(|_theme, _status| iced::widget::button::Style {
                    background: None,
                    border: iced::Border::default(),
                    ..Default::default()
                });

            let thumb_interactive = mouse_area(thumb_btn)
                .on_right_press(ContainerMessage::OpenThread {
                    board_code: board_code.clone(),
                    thread_no,
                    post_no: p_no,
                });

            thumb_interactive.boxed()
        } else {
            container(text("📷 Loading...").size(11).color(p.text_muted))
                .width(t_w)
                .height(t_h)
                .center_x(t_w)
                .center_y(t_h)
                .boxed()
        };

        let is_video = post.is_video();
        let is_gif = post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".gif")).unwrap_or(false);
        let is_spoiler = post.is_spoiler();

        let mut has_badges = false;
        let mut badges_row: iced::widget::Row<Element<'a, ContainerMessage>> = row![].spacing(4).align_y(Alignment::Center);
        if is_video {
            has_badges = true;
            let tag = if post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".mp4")).unwrap_or(false) {
                "▶ MP4"
            } else {
                "▶ WEBM"
            };
            badges_row = badges_row.push(
                container(text(tag).size(10).color(p.text_primary))
                    .padding([1, 4])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.accent.into()),
                        border: iced::Border { radius: 3.0.into(), ..Default::default() },
                        ..Default::default()
                    })
                    .boxed(),
            );
        } else if is_gif {
            has_badges = true;
            badges_row = badges_row.push(
                container(text("▶ GIF").size(10).color(p.text_primary))
                    .padding([1, 4])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.accent_green.into()),
                        border: iced::Border { radius: 3.0.into(), ..Default::default() },
                        ..Default::default()
                    })
                    .boxed(),
            );
        }
        if is_spoiler {
            has_badges = true;
            badges_row = badges_row.push(
                container(text("⚠️ SPOILER").size(10).color(p.text_primary))
                    .padding([1, 4])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.danger.into()),
                        border: iced::Border { radius: 3.0.into(), ..Default::default() },
                        ..Default::default()
                    })
                    .boxed(),
            );
        }

        let has_local_orig = check_original_media_exists(storage_dir, board_code, thread_no, post);
        if has_local_orig {
            has_badges = true;
            badges_row = badges_row.push(
                container(text("💾 Local").size(9).color(p.accent_green))
                    .padding([1, 3])
                    .style(move |_theme| iced::widget::container::Style {
                        background: Some(p.bg_input.into()),
                        border: iced::Border { radius: 2.0.into(), ..Default::default() },
                        ..Default::default()
                    })
                    .boxed(),
            );
        }

        // 2. File information: filename, dimensions, filesize
        let fname = post.clean_filename().unwrap_or_else(|| "file".to_string());
        let ext = post.ext.clone().unwrap_or_default();
        let fullname = format!("{}{}", fname, ext);

        let filename_label = text(fullname)
            .size((11.0 * scale).round())
            .color(p.text_primary)
            .width(Length::Fill)
            .wrapping(Wrapping::None)
            .ellipsis(Ellipsis::End);

        let dim_str = format!("{}x{}", post.w.unwrap_or(0), post.h.unwrap_or(0));
        let size_str = post.fsize.map(format_filesize).unwrap_or_default();
        let meta_str = if size_str.is_empty() {
            dim_str
        } else {
            format!("{} • {}", dim_str, size_str)
        };
        let meta_label = text(meta_str)
            .size((10.0 * scale).round())
            .color(p.text_muted);

        let mut card_content: iced::widget::Column<Element<'a, ContainerMessage>> = column![
            card_header.boxed(),
            container(thumb_element)
                .width(Length::Fill)
                .center_x(Length::Fill)
                .boxed(),
        ]
        .spacing(4)
        .width(Length::Fixed(160.0));

        if has_badges {
            card_content = card_content.push(badges_row.boxed());
        }
        card_content = card_content.push(filename_label.boxed()).push(meta_label.boxed());

        let card_container = container(card_content)
            .id(container_gallery_post_card_id(p_no))
            .padding(8)
            .width(Length::Fixed(176.0))
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_card.into()),
                border: iced::Border {
                    color: if is_focused { p.accent } else { p.border_color },
                    width: if is_focused { 2.0 } else { 1.0 },
                    radius: 6.0.into(),
                },
                ..Default::default()
            });

        mouse_area(card_container)
            .on_press(ContainerMessage::PostFocused(orig_idx))
            .on_right_press(ContainerMessage::OpenThread {
                board_code: board_code.clone(),
                thread_no,
                post_no: p_no,
            })
            .interaction(iced::mouse::Interaction::Pointer)
            .boxed()
    }
}
