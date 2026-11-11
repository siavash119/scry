use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, text_editor, Id};
use iced::{Element, Length, Widget};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::iced_ui::components::post_card::{build_thread_post_media, PostCard};
use crate::iced_ui::components::rich_comment::{
    chan_highlighter_format, render_comment_with_clickable_quotes, render_reply_backlinks,
    ChanHighlighter, QuoteAction,
};
use crate::iced_ui::components::thread_view::ThreadViewMode;
use crate::iced_ui::components::toolbar::Toolbar;
use crate::iced_ui::gif::GifAnimation;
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
    NestedPostFocused(Vec<u64>),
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
        focused_nested_path: Option<&'a [u64]>,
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
            .search("Filter", search_filter, ContainerMessage::FilterChanged)
            .refresh(is_refreshing, ContainerMessage::Refresh)
            .view();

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

                    let is_root_focused = is_focused && focused_nested_path.is_none();

                    let card = PostCard::new(post, storage_dir, idx, palette)
                        .id(container_post_card_id(post.no))
                        .focused(is_root_focused)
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
                        focused_nested_path,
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

        crate::iced_ui::components::page_layout::PageLayout::view(
            toolbar,
            body_content,
            palette,
        )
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
        focused_nested_path: Option<&'a [u64]>,
    ) -> Vec<Element<'a, ContainerMessage>> {
        let find_post = move |no| {
            merged_posts.iter().find(|i| i.post.no == no).map(|item| {
                crate::iced_ui::components::nested_replies::NestedPostInfo {
                    post: &item.post,
                    board_code: &item.board_code,
                    thread_no: item.thread_no,
                    show_board_code: true,
                }
            })
        };

        crate::iced_ui::components::nested_replies::render_nested_replies(
            current_path,
            &find_post,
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
            &|path, unnest_no| ContainerMessage::QuoteLeftClicked {
                path,
                target: QuoteTarget::Local(unnest_no),
            },
            &|path, post_no, action| ContainerMessage::CommentAction { path, post_no, action },
            &|action| match action {
                QuoteAction::LeftClicked { path, target } => ContainerMessage::QuoteLeftClicked { path, target },
                QuoteAction::RightClicked { target } => ContainerMessage::QuoteRightClicked { target },
            },
            &ContainerMessage::ToggleExpandMedia,
            &ContainerMessage::OpenPostExternal,
            &ContainerMessage::NestedPostFocused,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn view_container_gallery_card<'a>(
        item: &'a MergedPostItem,
        orig_idx: usize,
        is_focused: bool,
        storage_dir: &'a Path,
        font_scale: f32,
        palette: &'a AppPalette,
    ) -> Element<'a, ContainerMessage> {
        let p = *palette;
        let post = &item.post;
        let p_no = post.no;
        let board_code = &item.board_code;
        let thread_no = item.thread_no;

        let source_badge = container(
            text(format!("/{}/#{}", board_code, thread_no))
                .size(10)
                .color(p.accent)
                .wrapping(Wrapping::None)
                .ellipsis(Ellipsis::End),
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

        crate::iced_ui::components::gallery_card::GalleryCard::new(
            post,
            board_code,
            thread_no,
            storage_dir,
            palette,
            container_gallery_post_card_id(p_no),
        )
        .font_scale(font_scale)
        .focused(is_focused)
        .source_badge(Some(source_badge.boxed()))
        .on_focus(ContainerMessage::PostFocused(orig_idx))
        .on_open_media(ContainerMessage::OpenPostExternal(p_no))
        .on_right_click(ContainerMessage::OpenThread {
            board_code: board_code.clone(),
            thread_no,
            post_no: p_no,
        })
        .view()
    }
}
