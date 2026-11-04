use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use iced::widget::{button, column, container, image, mouse_area, row, scrollable, text, text_editor, text_input, Space};
use iced::{Alignment, ContentFit, Element, Length};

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
}

pub const THREAD_SCROLLABLE_ID: &str = "thread_scrollable";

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
    if replies.is_empty() {
        return None;
    }

    let p = *palette;
    let mut r_row = row![
        text("Replies:").size(text_size).color(p.text_muted)
    ].spacing(6).align_y(Alignment::Center);

    for reply_no in replies {
        let label = format!(">>{}", reply_no);
        let reply_btn = mouse_area(
            container(text(label).size(text_size).color(p.accent))
                .padding([1, 4])
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(bg_color.into()),
                    border: iced::Border {
                        color: p.border_color,
                        width: 1.0,
                        radius: 3.0.into(),
                    },
                    ..Default::default()
                }),
        )
        .on_press(ThreadMessage::QuoteLeftClicked {
            path: current_path.to_vec(),
            target: QuoteTarget::Local(reply_no),
        })
        .on_right_press(ThreadMessage::QuoteRightClicked {
            target: QuoteTarget::Local(reply_no),
        })
        .interaction(iced::mouse::Interaction::Pointer);

        r_row = r_row.push(reply_btn);
    }

    Some(r_row.wrap().vertical_spacing(4).into())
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
                for post in &thread.posts {
                    if !post.has_file() {
                        continue;
                    }
                    let card = Self::view_gallery_card(board_code, thread_no, post, storage_dir, palette);
                    cards.push(card);
                }
            }
            let gallery_grid = row(cards).spacing(12).wrap();
            scrollable(container(gallery_grid).padding(16)).height(Length::Fill).into()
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
                        .center_x(Length::Fill),
                );
            }

            scrollable(post_list)
                .id(iced::widget::Id::new(THREAD_SCROLLABLE_ID))
                .on_scroll(ThreadMessage::Scrolled)
                .height(Length::Fill)
                .into()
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
            .into()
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
            is_expanded,
            gif_cache,
            elapsed,
            viewport_width,
            viewport_height,
            200.0,
            palette,
            ThreadMessage::ToggleExpandMedia(current_path.clone()),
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

                Some(editor.into())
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
                            .color(p.text_secondary),
                    );

                    if let Some(now) = &quoted_post.now {
                        nested_header = nested_header.push(
                            text(now)
                                .size((10.0 * scale).round())
                                .color(p.text_muted),
                        );
                    }
                    nested_header = nested_header.push(Space::new().width(Length::Fill));
                    nested_header = nested_header.push(unnest_btn);

                    let mut nested_col = column![nested_header].spacing(4).width(Length::Fill);

                    if let Some(sub) = quoted_post.clean_sub() {
                        nested_col = nested_col.push(text(sub).size(s_nested).color(p.text_primary));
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

                            nested_col = nested_col.push(editor);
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
                        is_expanded,
                        gif_cache,
                        elapsed,
                        nested_available_w,
                        available_h,
                        110.0,
                        palette,
                        ThreadMessage::ToggleExpandMedia(child_path.clone()),
                    );

                    let mut nested_card_col = column![].spacing(6);
                    if let Some(media) = nested_media {
                        if should_push_down {
                            nested_card_col = nested_card_col.push(media);
                            nested_card_col = nested_card_col.push(nested_col);
                        } else {
                            let nested_row = row![media, nested_col].spacing(6).align_y(Alignment::Start);
                            nested_card_col = nested_card_col.push(nested_row);
                        }
                    } else {
                        nested_card_col = nested_card_col.push(nested_col);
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

                    elements.push(indented_nested.into());
            }
        }

        elements
    }

    fn view_gallery_card<'a>(
        board_code: &'a str,
        thread_no: u64,
        post: &'a Post,
        storage_dir: &'a Path,
        palette: &AppPalette,
    ) -> Element<'a, ThreadMessage> {
        let p = *palette;
        let p_no = post.no;
        let content: Element<'a, ThreadMessage> = if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, board_code, thread_no, post) {
            let img = image(thumb_path)
                .width(Length::Fixed(150.0))
                .height(Length::Fixed(150.0))
                .content_fit(ContentFit::Contain);

            let action = ThreadMessage::ToggleExpandMedia(vec![p_no]);

            button(img)
                .on_press(action)
                .style(|_theme, _status| iced::widget::button::Style::default())
                .into()
        } else {
            container(text("📷 Loading...").size(12).color(p.text_muted))
                .width(Length::Fixed(150.0))
                .height(Length::Fixed(150.0))
                .center_x(Length::Fixed(150.0))
                .center_y(Length::Fixed(150.0))
                .into()
        };

        container(content)
            .padding(6)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_card.into()),
                border: iced::Border {
                    color: p.border_color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .into()
    }
}
