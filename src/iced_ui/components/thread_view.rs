use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use iced::widget::{button, column, container, row, scrollable, text, text_editor, Id};
use iced::{Alignment, Element, Length, Widget};

pub use crate::iced_ui::components::rich_comment::{
    chan_highlighter_format, render_comment_with_clickable_quotes, ChanHighlight, ChanHighlighter, QuoteAction,
};
pub use crate::iced_ui::media::{calculate_expanded_image_size, calculate_thumbnail_size};

use crate::iced_ui::components::post_card::{build_thread_post_media, PostCard};
use crate::iced_ui::components::toolbar::Toolbar;
use crate::iced_ui::gif::GifAnimation;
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
    NestedPostFocused(Vec<u64>),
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
        focused_nested_path: Option<&'a [u64]>,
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
            .search("Filter", search_filter, ThreadMessage::FilterChanged)
            .refresh(is_refreshing, ThreadMessage::Refresh)
            .push_right(auto_btn)
            .view();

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
                        focused_nested_path,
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

        crate::iced_ui::components::page_layout::PageLayout::view(
            toolbar_container,
            body_content,
            palette,
        )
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
        focused_nested_path: Option<&'a [u64]>,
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
            focused_nested_path,
        );

        let is_root_focused = is_focused && focused_nested_path.is_none();

        let mut post_card = PostCard::new(post, storage_dir, idx, palette)
            .id(post_card_id(post.no))
            .focused(is_root_focused)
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
        focused_nested_path: Option<&'a [u64]>,
    ) -> Vec<Element<'a, ThreadMessage>> {
        let find_post = move |no| {
            thread_data.and_then(|t| t.find_post(no)).map(|post| {
                crate::iced_ui::components::nested_replies::NestedPostInfo {
                    post,
                    board_code,
                    thread_no,
                    show_board_code: false,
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
            &|path, unnest_no| ThreadMessage::QuoteLeftClicked {
                path,
                target: QuoteTarget::Local(unnest_no),
            },
            &|path, post_no, action| ThreadMessage::CommentAction { path, post_no, action },
            &|action| match action {
                QuoteAction::LeftClicked { path, target } => ThreadMessage::QuoteLeftClicked { path, target },
                QuoteAction::RightClicked { target } => ThreadMessage::QuoteRightClicked { target },
            },
            &ThreadMessage::ToggleExpandMedia,
            &ThreadMessage::OpenMediaExternal,
            &ThreadMessage::NestedPostFocused,
        )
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
        palette: &'a AppPalette,
    ) -> Element<'a, ThreadMessage> {
        let p_no = post.no;
        crate::iced_ui::components::gallery_card::GalleryCard::new(
            post,
            board_code,
            thread_no,
            storage_dir,
            palette,
            gallery_post_card_id(post.no),
        )
        .font_scale(font_scale)
        .focused(is_focused)
        .on_focus(ThreadMessage::PostFocused(orig_idx))
        .on_open_media(ThreadMessage::OpenMediaExternal(p_no))
        .on_right_click(ThreadMessage::SelectPostAndSwitchView {
            post_no: p_no,
            mode: ThreadViewMode::All,
        })
        .view()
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
