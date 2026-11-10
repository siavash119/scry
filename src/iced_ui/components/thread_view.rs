use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, image, mouse_area, row, scrollable, text, text_editor, text_input, Id, Space};
use iced::{Alignment, ContentFit, Element, Length, Widget};

pub use crate::iced_ui::components::rich_comment::{
    chan_highlighter_format, render_comment_with_clickable_quotes, ChanHighlight, ChanHighlighter, QuoteAction,
};
pub use crate::iced_ui::media::{calculate_expanded_image_size, calculate_thumbnail_size};

use crate::iced_ui::components::post_card::{build_thread_post_media, PostCard};
use crate::iced_ui::components::toolbar::Toolbar;
use crate::iced_ui::gif::GifAnimation;
use crate::iced_ui::media::resolve_thread_thumbnail;
use crate::iced_ui::theme::AppPalette;
use crate::model::api::post::{Post, QuoteTarget};
use crate::model::api::Thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThreadViewMode {
    #[default]
    All,
    ImagesOnly,
    Gallery,
}

#[derive(Debug, Clone)]
pub enum ThreadMessage {
    ViewModeChanged(ThreadViewMode),
    FilterChanged(String),
    Refresh,
    ToggleAutoUpdate,
    BackToBoard,
    ToggleExpandMedia(Vec<u64>),
    PlayVideo(String),
    StopVideo,
    CloseOverlay,
    BacklinkClicked(u64),
    PostFocused(usize),
    Scrolled(iced::widget::scrollable::Viewport),
    JumpToNewPosts,
    RequestLoadGif(PathBuf),
    QuoteLeftClicked {
        path: Vec<u64>,
        target: crate::model::api::post::QuoteTarget,
    },
    QuoteRightClicked {
        target: crate::model::api::post::QuoteTarget,
    },
    CommentAction {
        path: Vec<u64>,
        post_no: u64,
        action: iced::widget::text_editor::Action,
    },
    OpenMediaExternal(u64),
    SelectPostAndSwitchView {
        post_no: u64,
        mode: ThreadViewMode,
    },
}

pub const THREAD_SCROLLABLE_ID: &str = "thread_scrollable";

pub fn gallery_post_card_id(post_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("gallery_post_{}", post_no))
}

pub fn post_path_card_id(path: &[u64]) -> iced::widget::Id {
    let s = format!("post_card_{}", path.iter().map(|n| n.to_string()).collect::<Vec<_>>().join("_"));
    iced::widget::Id::from(s)
}

pub fn post_card_id(post_no: u64) -> iced::widget::Id {
    post_path_card_id(&[post_no])
}

/// Renders backlink buttons for posts that quoted the given post (e.g. `Replies: >>123456 >>789012`).
pub fn render_reply_backlinks<'a>(
    replies: Vec<u64>,
    current_path: &[u64],
    bg_color: iced::Color,
    text_size: f32,
    palette: &AppPalette,
) -> Option<Element<'a, ThreadMessage>> {
    crate::iced_ui::components::rich_comment::render_reply_backlinks(
        replies,
        current_path,
        bg_color,
        text_size,
        palette,
        |action| match action {
            QuoteAction::LeftClicked { path, target } => ThreadMessage::QuoteLeftClicked { path, target },
            QuoteAction::RightClicked { target } => ThreadMessage::QuoteRightClicked { target },
        },
    )
}

pub struct ThreadView;

impl ThreadView {
    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(
        board_code: &'a str,
        thread_no: u64,
        thread_data: Option<&'a Thread>,
        view_mode: ThreadViewMode,
        search_filter: &'a str,
        is_refreshing: bool,
        auto_update: bool,
        unread_count: usize,
        expanded_media: &'a [Vec<u64>],
        nested_quotes: &'a [(Vec<u64>, u64)],
        comment_contents: &'a HashMap<Vec<u64>, text_editor::Content>,
        storage_dir: &'a Path,
        focused_idx: usize,
        gif_cache: &'a HashMap<PathBuf, GifAnimation>,
        elapsed: Duration,
        viewport_height: f32,
        viewport_width: f32,
        highlight_matches: Option<&[usize]>,
        font_scale: f32,
        palette: &'a AppPalette,
        is_dead: bool,
        filters: &'a [crate::model::filter::FilterRule],
    ) -> Element<'a, ThreadMessage> {
        let p = *palette;
        let back_btn = button(text(format!("← /{}/", board_code)))
            .on_press(ThreadMessage::BackToBoard);

        let total_posts = thread_data.map(|t| t.posts.len()).unwrap_or(0);
        let total_images = thread_data
            .map(|t| t.posts.iter().filter(|p| p.has_file()).count())
            .unwrap_or(0);

        let all_btn = button(text("All Posts"))
            .on_press(ThreadMessage::ViewModeChanged(ThreadViewMode::All))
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
            .on_press(ThreadMessage::ViewModeChanged(ThreadViewMode::ImagesOnly))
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
            .on_press(ThreadMessage::ViewModeChanged(ThreadViewMode::Gallery))
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if view_mode == ThreadViewMode::Gallery { Some(p.accent.into()) } else { None },
                text_color: p.text_primary,
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });

        let auto_btn = button(text(if is_dead {
            "⏱ Auto: OFF (Dead)"
        } else if auto_update {
            "⏱ Auto (30s): ON"
        } else {
            "⏱ Auto (30s): OFF"
        }))
        .on_press(ThreadMessage::ToggleAutoUpdate);

        let mut toolbar = Toolbar::new(palette)
            .push_left(back_btn)
            .title(format!("Thread #{}", thread_no))
            .push_pill(format!("{} posts", total_posts))
            .push_pill(format!("{} images", total_images));

        if is_dead {
            let dead_badge = container(
                text("404")
                    .size(11)
                    .color(p.text_primary),
            )
            .padding([3, 7])
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.danger.into()),
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });
            toolbar = toolbar.push_left(dead_badge);
        }

        if unread_count > 0 {
            let unread_badge = button(
                text(format!("▼ +{} new", unread_count))
                    .size(12)
                    .color(p.text_primary),
            )
            .padding([4, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(p.accent_green.into()),
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                text_color: p.text_primary,
                ..Default::default()
            })
            .on_press(ThreadMessage::JumpToNewPosts);
            toolbar = toolbar.push_left(unread_badge);
        }

        let toolbar_container = toolbar
            .push_right(all_btn)
            .push_right(images_btn)
            .push_right(gallery_btn)
            .refresh(is_refreshing, ThreadMessage::Refresh)
            .push_right(auto_btn)
            .view();

        let search_input = text_input("Search posts, comments, authors, or #numbers...", search_filter)
            .id(iced::widget::Id::new(crate::iced_ui::components::toolbar::FILTER_POSTS_INPUT_ID))
            .on_input(ThreadMessage::FilterChanged)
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

        // Body Content: Gallery or Posts Stream
        let body_content: Element<'a, ThreadMessage> = if view_mode == ThreadViewMode::Gallery {
            let mut cards = Vec::new();
            if let Some(thread) = thread_data {
                for (orig_idx, post) in thread.posts.iter().enumerate() {
                    if !post.has_file() {
                        continue;
                    }
                    if !crate::iced_ui::app::state::is_post_visible(post, board_code, view_mode, search_filter, filters) {
                        continue;
                    }
                    let is_focused = orig_idx == focused_idx;
                    let card = Self::view_gallery_card(
                        board_code,
                        thread_no,
                        post,
                        orig_idx,
                        is_focused,
                        storage_dir,
                        font_scale,
                        palette,
                    );
                    cards.push(card);
                }
            }
            let gallery_grid = row(cards).spacing(12).wrap();
            scrollable(container(gallery_grid).padding(16))
                .id(Id::new(THREAD_SCROLLABLE_ID))
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(|s| ThreadMessage::Scrolled(s.viewport))
                .boxed()
        } else {
            let mut post_list = column![].spacing(12).padding(12);

            if let Some(thread) = thread_data {
                let mut replies_map: HashMap<u64, Vec<u64>> = HashMap::new();
                for p in &thread.posts {
                    for q in p.extract_reply_quotes() {
                        replies_map.entry(q).or_default().push(p.no);
                    }
                }

                for (idx, post) in thread.posts.iter().enumerate() {
                    if !crate::iced_ui::app::state::is_post_visible(
                        post,
                        board_code,
                        view_mode,
                        search_filter,
                        filters,
                    ) {
                        continue;
                    }

                    let is_focused = idx == focused_idx;
                    let is_matched = highlight_matches.map(|m| m.contains(&idx)).unwrap_or(false);
                    let is_expanded = expanded_media.contains(&vec![post.no]);
                    let card = Self::view_single_post(
                        board_code,
                        thread_no,
                        post,
                        is_expanded,
                        storage_dir,
                        is_focused,
                        is_matched,
                        idx,
                        gif_cache,
                        elapsed,
                        viewport_height,
                        viewport_width,
                        thread_data,
                        &replies_map,
                        nested_quotes,
                        expanded_media,
                        comment_contents,
                        font_scale,
                        palette,
                    );
                    post_list = post_list.push(card);
                }
            } else {
                let empty_msg = if is_dead {
                    column![
                        text("404 Not Found").size(22).color(p.danger),
                        text("This thread does not exist or has been pruned from the server.").size(13).color(p.text_secondary),
                    ]
                    .spacing(6)
                    .align_x(Alignment::Center)
                } else {
                    column![
                        text("Loading thread posts...").size(14).color(p.text_muted)
                    ]
                    .align_x(Alignment::Center)
                };

                post_list = post_list.push(
                    container(empty_msg)
                        .padding(32)
                        .center_x(Length::Fill)
                        .boxed(),
                );
            }

            scrollable(post_list)
                .id(iced::widget::Id::new(THREAD_SCROLLABLE_ID))
                .on_scroll(|scroll| ThreadMessage::Scrolled(scroll.viewport))
                .height(Length::Fill)
                .boxed()
        };

        let main_layout = column![
            toolbar_container,
            search_row,
        ];

        let main_layout = main_layout
            .push(body_content)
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
    fn view_single_post<'a>(
        board_code: &'a str,
        thread_no: u64,
        post: &'a Post,
        is_expanded: bool,
        storage_dir: &'a Path,
        is_focused: bool,
        is_matched: bool,
        idx: usize,
        gif_cache: &'a HashMap<PathBuf, GifAnimation>,
        elapsed: Duration,
        viewport_height: f32,
        viewport_width: f32,
        thread_data: Option<&'a Thread>,
        replies_map: &HashMap<u64, Vec<u64>>,
        nested_quotes: &'a [(Vec<u64>, u64)],
        expanded_media: &'a [Vec<u64>],
        comment_contents: &'a HashMap<Vec<u64>, text_editor::Content>,
        font_scale: f32,
        palette: &'a AppPalette,
    ) -> Element<'a, ThreadMessage> {
        let p = *palette;
        let scale = font_scale.clamp(0.5, 3.0);
        let s_body = (13.0 * scale).round();
        let current_path = vec![post.no];

        let (file_info_element, media_element, should_push_down) = build_thread_post_media(
            storage_dir,
            board_code,
            thread_no,
            post,
            &current_path,
            is_expanded,
            gif_cache,
            elapsed,
            viewport_width,
            viewport_height,
            200.0,
            palette,
            ThreadMessage::ToggleExpandMedia(current_path.clone()),
            Some(ThreadMessage::OpenMediaExternal(post.no)),
        );

        let empty_replies = Vec::new();
        let replies_to_this = replies_map.get(&post.no).unwrap_or(&empty_replies);
        let reply_buttons = render_reply_backlinks(replies_to_this.clone(), &current_path, p.bg_input, 11.0, palette);

        let com_element: Option<Element<'a, ThreadMessage>> = if let Some(com) = &post.com {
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
                    .on_action(move |action| ThreadMessage::CommentAction { path: path_cloned.clone(), post_no, action });

                Some(editor.boxed())
            } else {
                Some(render_comment_with_clickable_quotes(
                    com,
                    &current_path,
                    font_scale,
                    palette,
                    |action| match action {
                        QuoteAction::LeftClicked { path, target } => ThreadMessage::QuoteLeftClicked { path, target },
                        QuoteAction::RightClicked { target } => ThreadMessage::QuoteRightClicked { target },
                    },
                ))
            }
        } else {
            None
        };

        let nested_elements = Self::render_nested_replies(
            &current_path,
            thread_data,
            replies_map,
            nested_quotes,
            storage_dir,
            board_code,
            thread_no,
            expanded_media,
            gif_cache,
            elapsed,
            viewport_height,
            viewport_width,
            comment_contents,
            font_scale,
            palette,
        );

        let mut post_card = PostCard::new(post, storage_dir, idx, palette)
            .id(post_card_id(post.no))
            .focused(is_focused)
            .matched(is_matched)
            .font_scale(font_scale)
            .show_badges(true, true, true)
            .file_info(file_info_element)
            .media(media_element, should_push_down)
            .replies_row(reply_buttons)
            .comment(com_element)
            .on_press(ThreadMessage::PostFocused(idx));

        for nested_el in nested_elements {
            post_card = post_card.push_extra_child(nested_el);
        }

        post_card.view()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_nested_replies<'a>(
        current_path: &[u64],
        thread_data: Option<&'a Thread>,
        replies_map: &HashMap<u64, Vec<u64>>,
        nested_quotes: &'a [(Vec<u64>, u64)],
        storage_dir: &'a Path,
        board_code: &'a str,
        thread_no: u64,
        expanded_media: &'a [Vec<u64>],
        gif_cache: &'a HashMap<PathBuf, GifAnimation>,
        elapsed: Duration,
        viewport_height: f32,
        viewport_width: f32,
        comment_contents: &'a HashMap<Vec<u64>, text_editor::Content>,
        font_scale: f32,
        palette: &'a AppPalette,
    ) -> Vec<Element<'a, ThreadMessage>> {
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
            if let Some(thread) = thread_data
                && let Some(quoted_post) = thread.find_post(quoted_no) {
                    let mut child_path = current_path.to_vec();
                    child_path.push(quoted_no);

                    let unnest_path = current_path.to_vec();
                    let unnest_no = quoted_no;
                    let unnest_btn = button(text("✕").size(10))
                        .on_press(ThreadMessage::QuoteLeftClicked {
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
                        text(format!("↳ #{}", quoted_post.no)).size((11.0 * scale).round()).color(p.accent),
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
                    if let Some(r_row) = render_reply_backlinks(nested_replies, &child_path, p.bg_card, 10.0, palette) {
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
                                .on_action(move |action| ThreadMessage::CommentAction { path: path_cloned.clone(), post_no, action });

                            nested_col = nested_col.push(editor.boxed());
                        } else {
                            nested_col = nested_col.push(render_comment_with_clickable_quotes(
                                com,
                                &child_path,
                                font_scale,
                                palette,
                                |action| match action {
                                    QuoteAction::LeftClicked { path, target } => ThreadMessage::QuoteLeftClicked { path, target },
                                    QuoteAction::RightClicked { target } => ThreadMessage::QuoteRightClicked { target },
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
                        board_code,
                        thread_no,
                        quoted_post,
                        &child_path,
                        is_expanded,
                        gif_cache,
                        elapsed,
                        nested_available_w,
                        available_h,
                        110.0,
                        palette,
                        ThreadMessage::ToggleExpandMedia(child_path.clone()),
                        Some(ThreadMessage::OpenMediaExternal(quoted_post.no)),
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
                    let deeper_children = Self::render_nested_replies(
                        &child_path,
                        thread_data,
                        replies_map,
                        nested_quotes,
                        storage_dir,
                        board_code,
                        thread_no,
                        expanded_media,
                        gif_cache,
                        elapsed,
                        viewport_height,
                        viewport_width,
                        comment_contents,
                        font_scale,
                        palette,
                    );

                    for child in deeper_children {
                        nested_card_col = nested_card_col.push(child);
                    }

                    let nested_bg = if child_idx % 2 == 0 {
                        p.bg_input
                    } else {
                        p.bg_input_alt
                    };

                    let nested_card = container(nested_card_col)
                        .id(post_path_card_id(&child_path))
                        .padding(8)
                        .width(Length::Fill)
                        .style(move |_theme| iced::widget::container::Style {
                            background: Some(nested_bg.into()),
                            border: iced::Border {
                                color: p.accent,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        });

                    let indented_nested = row![
                        Space::new().width(Length::Fixed(20.0)),
                        nested_card,
                    ]
                    .spacing(4)
                    .width(Length::Fill);

                    elements.push(indented_nested.boxed());
            }
        }

        elements
    }

    #[allow(clippy::too_many_arguments)]
    fn view_gallery_card<'a>(
        board_code: &'a str,
        thread_no: u64,
        post: &'a Post,
        orig_idx: usize,
        is_focused: bool,
        storage_dir: &'a Path,
        font_scale: f32,
        palette: &AppPalette,
    ) -> Element<'a, ThreadMessage> {
        let p = *palette;
        let scale = font_scale.clamp(0.5, 3.0);
        let p_no = post.no;

        // 1. Thumbnail image & badges
        let (t_w, t_h) = calculate_thumbnail_size(post.tn_w, post.tn_h, post.w, post.h, 150.0);
        let thumb_element: Element<'a, ThreadMessage> = if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, board_code, thread_no, post) {
            let img = image(thumb_path)
                .width(t_w)
                .height(t_h)
                .content_fit(ContentFit::Contain);

            let thumb_btn = button(img)
                .on_press(ThreadMessage::OpenMediaExternal(p_no))
                .padding(0)
                .style(|_theme, _status| iced::widget::button::Style {
                    background: None,
                    border: iced::Border::default(),
                    ..Default::default()
                });

            let thumb_interactive = mouse_area(thumb_btn)
                .on_right_press(ThreadMessage::SelectPostAndSwitchView {
                    post_no: p_no,
                    mode: ThreadViewMode::All,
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
        let mut badges_row: iced::widget::Row<Element<'a, ThreadMessage>> = row![].spacing(4).align_y(Alignment::Center);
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
            .color(p.text_muted)
            .width(Length::Fill)
            .wrapping(Wrapping::None)
            .ellipsis(Ellipsis::End);

        // 3. Post number & author header
        let post_no_str = format!("#{}", post.no);
        let post_no_label = text(post_no_str)
            .size((11.0 * scale).round())
            .color(if is_focused { p.accent } else { p.text_secondary });

        let author_str = post.clean_name();
        let author_label = text(author_str)
            .size((10.0 * scale).round())
            .color(p.text_muted)
            .wrapping(Wrapping::None)
            .ellipsis(Ellipsis::End);

        let header_row = row![
            post_no_label,
            Space::new().width(Length::Fill),
            author_label,
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill);

        // 4. Card layout column
        let mut card_col: iced::widget::Column<Element<'a, ThreadMessage>> = column![
            header_row.boxed(),
            container(thumb_element)
                .width(Length::Fill)
                .center_x(Length::Fill)
                .boxed(),
        ]
        .spacing(4)
        .align_x(Alignment::Center)
        .width(Length::Fixed(174.0));

        if has_badges {
            card_col = card_col.push(badges_row.boxed());
        }

        card_col = card_col
            .push(filename_label.boxed())
            .push(meta_label.boxed());

        // 5. Card container with mouse_area for selection click and right click visit post
        let card_container = container(card_col)
            .id(gallery_post_card_id(post.no))
            .padding(8)
            .width(Length::Fixed(190.0))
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
            .on_press(ThreadMessage::PostFocused(orig_idx))
            .on_right_press(ThreadMessage::SelectPostAndSwitchView {
                post_no: p_no,
                mode: ThreadViewMode::All,
            })
            .interaction(iced::mouse::Interaction::Pointer)
            .boxed()
    }
}

pub(crate) fn check_original_media_exists(storage_dir: &Path, board_code: &str, thread_no: u64, post: &Post) -> bool {
    if let (Some(tim), Some(ext)) = (post.tim, &post.ext) {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let clean_ext = if ext.starts_with('.') { ext.clone() } else { format!(".{}", ext) };
        let filename = format!("{}{}", tim, clean_ext);
        let path = crate::model::api::client::find_thread_archive_dir(storage_dir, &clean_board, thread_no)
            .unwrap_or_else(|| crate::model::api::client::thread_archive_dir(storage_dir, &clean_board, post.time, thread_no))
            .join(&filename);
        path.exists() && crate::model::api::client::is_real_media_file(&path)
    } else {
        false
    }
}

pub(crate) fn format_filesize(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}
