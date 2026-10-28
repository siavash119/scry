use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use iced::advanced::text::highlighter::{self, Highlighter};
use iced::widget::{button, column, container, image, mouse_area, row, scrollable, text, text_editor, text_input, Space};
use iced::{Alignment, ContentFit, Element, Length};
use crate::iced_ui::gif::GifAnimation;
use crate::iced_ui::media::{resolve_thread_media, resolve_thread_thumbnail};
use crate::iced_ui::theme::{
    ACCENT, ACCENT_GREEN, BG_BASE, BG_CARD, BG_CARD_ALT, BG_INPUT, BG_INPUT_ALT, BG_SURFACE, BORDER_COLOR,
    DANGER, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::model::api::post::{parse_quote_target, Post, QuoteTarget};
use crate::model::api::Thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChanHighlight {
    Greentext,
    Quote,
}

pub struct ChanHighlighter {
    current_line: usize,
}

impl Highlighter for ChanHighlighter {
    type Settings = ();
    type Highlight = ChanHighlight;
    type Iterator<'a> = std::vec::IntoIter<(std::ops::Range<usize>, Self::Highlight)>;

    fn new(_settings: &Self::Settings) -> Self {
        Self { current_line: 0 }
    }

    fn update(&mut self, _new_settings: &Self::Settings) {}

    fn change_line(&mut self, line: usize) {
        self.current_line = line;
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        self.current_line += 1;
        let trimmed = line.trim();
        let mut ranges = Vec::new();

        if trimmed.starts_with('>') && !trimmed.starts_with(">>") {
            ranges.push((0..line.len(), ChanHighlight::Greentext));
        } else {
            let mut start_idx = 0;
            while let Some(rel_idx) = line[start_idx..].find(">>") {
                let quote_start = start_idx + rel_idx;
                let rest = &line[quote_start..];
                let len = rest.chars().take_while(|c| *c == '>' || *c == '/' || c.is_ascii_alphanumeric() || *c == '#').count();
                ranges.push((quote_start..quote_start + len, ChanHighlight::Quote));
                start_idx = quote_start + len.max(2);
            }
        }

        ranges.into_iter()
    }

    fn current_line(&self) -> usize {
        self.current_line
    }
}

pub fn chan_highlighter_format(highlight: &ChanHighlight, _theme: &iced::Theme) -> highlighter::Format<iced::Font> {
    match highlight {
        ChanHighlight::Greentext => highlighter::Format {
            color: Some(ACCENT_GREEN),
            font: None,
        },
        ChanHighlight::Quote => highlighter::Format {
            color: Some(ACCENT),
            font: None,
        },
    }
}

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

pub fn calculate_thumbnail_size(
    tn_w: Option<u32>,
    tn_h: Option<u32>,
    orig_w: Option<u32>,
    orig_h: Option<u32>,
    max_size: f32,
) -> (Length, Length) {
    let (w, h) = match (tn_w, tn_h) {
        (Some(tw), Some(th)) if tw > 0 && th > 0 => (tw, th),
        _ => match (orig_w, orig_h) {
            (Some(ow), Some(oh)) if ow > 0 && oh > 0 => (ow, oh),
            _ => (125, 125),
        },
    };
    let wf = w as f32;
    let hf = h as f32;
    if wf >= hf {
        let scaled_h = (max_size * (hf / wf)).round().max(35.0);
        (Length::Fixed(max_size), Length::Fixed(scaled_h))
    } else {
        let scaled_w = (max_size * (wf / hf)).round().max(35.0);
        (Length::Fixed(scaled_w), Length::Fixed(max_size))
    }
}

/// Calculates the exact fitted width and height for an expanded image, constraining
/// both to available width and available height while maintaining exact aspect ratio.
/// This prevents empty vertical letterbox padding when an ultrawide or tall image expands.
pub fn calculate_expanded_image_size(
    orig_w: Option<u32>,
    orig_h: Option<u32>,
    max_w: f32,
    max_h: f32,
) -> (Length, Length) {
    let (w, h) = match (orig_w, orig_h) {
        (Some(w), Some(h)) if w > 0 && h > 0 => (w as f32, h as f32),
        _ => return (Length::Shrink, Length::Fixed(max_h.max(100.0))),
    };

    let scale_w = (max_w / w).max(0.0);
    let scale_h = (max_h / h).max(0.0);
    let scale = scale_w.min(scale_h).min(1.0);

    let final_w = (w * scale).round().max(1.0);
    let final_h = (h * scale).round().max(1.0);

    (Length::Fixed(final_w), Length::Fixed(final_h))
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
    ) -> Element<'a, ThreadMessage> {
        let back_btn = button(text(format!("← /{}/", board_code)))
            .on_press(ThreadMessage::BackToBoard);

        let title_text = text(format!("Thread #{}", thread_no))
            .size(18)
            .color(TEXT_PRIMARY);

        let total_posts = thread_data.map(|t| t.posts.len()).unwrap_or(0);
        let total_images = thread_data
            .map(|t| t.posts.iter().filter(|p| p.has_file()).count())
            .unwrap_or(0);

        let posts_badge = container(
            text(format!("{} posts", total_posts))
                .size(12)
                .color(TEXT_SECONDARY),
        )
        .padding([4, 8])
        .style(|_theme| iced::widget::container::Style {
            background: Some(BG_INPUT.into()),
            border: iced::Border {
                color: BORDER_COLOR,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        });

        let images_badge = container(
            text(format!("{} images", total_images))
                .size(12)
                .color(TEXT_SECONDARY),
        )
        .padding([4, 8])
        .style(|_theme| iced::widget::container::Style {
            background: Some(BG_INPUT.into()),
            border: iced::Border {
                color: BORDER_COLOR,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        });

        let all_btn = button(text("All Posts"))
            .on_press(ThreadMessage::ViewModeChanged(ThreadViewMode::All))
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if view_mode == ThreadViewMode::All { Some(ACCENT.into()) } else { None },
                text_color: TEXT_PRIMARY,
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });

        let images_btn = button(text("📷 Images"))
            .on_press(ThreadMessage::ViewModeChanged(ThreadViewMode::ImagesOnly))
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if view_mode == ThreadViewMode::ImagesOnly { Some(ACCENT.into()) } else { None },
                text_color: TEXT_PRIMARY,
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });

        let gallery_btn = button(text("🖼 Gallery"))
            .on_press(ThreadMessage::ViewModeChanged(ThreadViewMode::Gallery))
            .style(move |_theme, _status| iced::widget::button::Style {
                background: if view_mode == ThreadViewMode::Gallery { Some(ACCENT.into()) } else { None },
                text_color: TEXT_PRIMARY,
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });

        let refresh_btn = button(text(if is_refreshing { "🔄 Refreshing..." } else { "🔄 Refresh" }))
            .on_press(ThreadMessage::Refresh);

        let auto_btn = button(text(if auto_update { "⏱ Auto (30s): ON" } else { "⏱ Auto (30s): OFF" }))
            .on_press(ThreadMessage::ToggleAutoUpdate);

        let mut toolbar = row![
            back_btn,
            title_text,
            posts_badge,
            images_badge,
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        if unread_count > 0 {
            let unread_badge = button(
                text(format!("▼ +{} new", unread_count))
                    .size(12)
                    .color(TEXT_PRIMARY),
            )
            .padding([4, 8])
            .style(|_theme, _status| iced::widget::button::Style {
                background: Some(ACCENT_GREEN.into()),
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                text_color: TEXT_PRIMARY,
                ..Default::default()
            })
            .on_press(ThreadMessage::JumpToNewPosts);
            toolbar = toolbar.push(unread_badge);
        }

        toolbar = toolbar.push(Space::new().width(Length::Fill));
        toolbar = toolbar.push(all_btn);
        toolbar = toolbar.push(images_btn);
        toolbar = toolbar.push(gallery_btn);
        toolbar = toolbar.push(refresh_btn);
        toolbar = toolbar.push(auto_btn);

        let toolbar_container = container(toolbar.padding(12))
            .width(Length::Fill)
            .style(|_theme| iced::widget::container::Style {
                background: Some(BG_SURFACE.into()),
                border: iced::Border {
                    color: BORDER_COLOR,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            });

        let search_input = text_input("Search posts, comments, authors, or #numbers...", search_filter)
            .on_input(ThreadMessage::FilterChanged)
            .padding(8)
            .width(Length::Fill);

        let search_row = container(search_input)
            .padding([8, 12])
            .width(Length::Fill)
            .style(|_theme| iced::widget::container::Style {
                background: Some(BG_SURFACE.into()),
                border: iced::Border {
                    color: BORDER_COLOR,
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
                    let card = Self::view_gallery_card(board_code, thread_no, post, storage_dir);
                    cards.push(card);
                }
            }
            let gallery_grid = row(cards).spacing(12).wrap();
            scrollable(container(gallery_grid).padding(16)).height(Length::Fill).into()
        } else {
            let mut post_list = column![].spacing(12).padding(12);

            if let Some(thread) = thread_data {
                let q = search_filter.trim().to_lowercase();
                for (idx, post) in thread.posts.iter().enumerate() {
                    if view_mode == ThreadViewMode::ImagesOnly && !post.has_file() {
                        continue;
                    }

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
                        nested_quotes,
                        expanded_media,
                        comment_contents,
                        font_scale,
                    );
                    post_list = post_list.push(card);
                }
            } else {
                post_list = post_list.push(
                    container(text("Loading thread posts...").size(14).color(TEXT_MUTED))
                        .padding(24)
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
            body_content,
        ]
        .width(Length::Fill)
        .height(Length::Fill);

        container(main_layout)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_theme| iced::widget::container::Style {
                background: Some(BG_BASE.into()),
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
        nested_quotes: &'a [(Vec<u64>, u64)],
        expanded_media: &'a [Vec<u64>],
        comment_contents: &'a HashMap<Vec<u64>, text_editor::Content>,
        font_scale: f32,
    ) -> Element<'a, ThreadMessage> {
        let scale = font_scale.clamp(0.5, 3.0);
        let s_body = (13.0 * scale).round();
        let s_sub = (15.0 * scale).round();
        let s_meta = (12.0 * scale).round();

        let post_no_badge = text(format!("#{}", post.no))
            .size(s_body)
            .color(if is_focused { ACCENT } else { TEXT_PRIMARY });

        let mut header_row = row![post_no_badge].spacing(8).align_y(Alignment::Center);

        if is_matched {
            header_row = header_row.push(
                container(text("MATCH").size(10).color(iced::Color::BLACK))
                    .padding([2, 5])
                    .style(|_theme| iced::widget::container::Style {
                        background: Some(crate::iced_ui::theme::MATCH_HIGHLIGHT.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            );
        }

        if post.is_op() {
            header_row = header_row.push(
                container(text("OP").size(11).color(TEXT_PRIMARY))
                    .padding([2, 6])
                    .style(|_theme| iced::widget::container::Style {
                        background: Some(ACCENT.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            );
        }

        if post.is_sticky() {
            header_row = header_row.push(
                container(text("📌 Sticky").size(11).color(TEXT_PRIMARY))
                    .padding([2, 6])
                    .style(|_theme| iced::widget::container::Style {
                        background: Some(ACCENT_GREEN.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            );
        }

        if post.is_deleted() {
            header_row = header_row.push(
                container(text("🗑 Deleted").size(11).color(TEXT_PRIMARY))
                    .padding([2, 6])
                    .style(|_theme| iced::widget::container::Style {
                        background: Some(DANGER.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            );
        }

        if let Some(code) = &post.country {
            let flag_widget = crate::iced_ui::components::render_flag_badge(storage_dir, code, post.country_name.as_deref());
            header_row = header_row.push(flag_widget);
        }

        header_row = header_row.push(text(post.clean_name()).size(s_body).color(TEXT_SECONDARY));

        if let Some(trip) = &post.trip {
            header_row = header_row.push(text(trip).size(s_body).color(ACCENT_GREEN));
        }

        if let Some(now) = &post.now {
            header_row = header_row.push(text(now).size(s_meta).color(TEXT_MUTED));
        }

        let header_clickable = mouse_area(header_row)
            .on_press(ThreadMessage::PostFocused(idx))
            .interaction(iced::mouse::Interaction::Pointer);

        let mut top_header_col = column![header_clickable].spacing(1);

        let available_w = (viewport_width - 48.0).max(200.0);
        let available_h = (viewport_height - 110.0).max(200.0);
        let (img_w, img_h) = calculate_expanded_image_size(post.w, post.h, available_w, available_h);
        let expanded_pixel_w = match img_w {
            Length::Fixed(w) => w,
            _ => 0.0,
        };
        let should_push_down = is_expanded && (expanded_pixel_w > available_w * 0.55 || (available_w - expanded_pixel_w - 8.0) < 300.0);

        // Build media element (thumbnail or expanded image/gif/video)
        let (file_info_element, media_element): (Option<Element<'a, ThreadMessage>>, Option<Element<'a, ThreadMessage>>) = if post.has_file() {
            let fname = post.clean_filename().unwrap_or_else(|| "file".to_string());
            let ext = post.ext.clone().unwrap_or_default();
            let dim = format!("{}x{}", post.w.unwrap_or(0), post.h.unwrap_or(0));
            let post_path = vec![post.no];
            let is_gif = post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".gif")).unwrap_or(false);
            let is_video = post.is_video();

            let file_info = text(format!("📁 {}{} ({})", fname, ext, dim))
                .size(11)
                .color(TEXT_MUTED);

            let media_widget: Element<'a, ThreadMessage> = if is_video {
                // Videos always keep their thumbnail; clicking opens the video directly in native player
                let (t_w, t_h) = calculate_thumbnail_size(post.tn_w, post.tn_h, post.w, post.h, 200.0);
                let thumb_content: Element<'a, ThreadMessage> = if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, board_code, thread_no, post) {
                    image(thumb_path)
                        .width(t_w)
                        .height(t_h)
                        .content_fit(ContentFit::Contain)
                        .into()
                } else {
                    container(text("▶ Video").size(12).color(TEXT_MUTED))
                        .width(t_w)
                        .height(t_h)
                        .center_x(t_w)
                        .center_y(t_h)
                        .into()
                };

                let thumb_btn = button(thumb_content)
                    .on_press(ThreadMessage::ToggleExpandMedia(post_path.clone()))
                    .padding(0)
                    .style(|_theme, _status| iced::widget::button::Style {
                        background: None,
                        border: iced::Border::default(),
                        ..Default::default()
                    });

                let video_tag = container(
                    text(if post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".mp4")).unwrap_or(false) {
                        "▶ MP4"
                    } else {
                        "▶ WEBM"
                    })
                    .size(11)
                    .color(TEXT_PRIMARY),
                )
                .padding([2, 6])
                .style(|_theme| iced::widget::container::Style {
                    background: Some(ACCENT.into()),
                    border: iced::Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });

                column![thumb_btn, video_tag].spacing(4).into()
            } else if is_expanded {
                // Only download/resolve full-size media when the image is expanded
                let (local_path, _remote_url) = resolve_thread_media(storage_dir, board_code, thread_no, post);

                if is_gif {
                    if let Some(anim) = local_path.as_ref().and_then(|p| gif_cache.get(p)) {
                        let handle = anim.frame_at(elapsed);
                        let gif_img = image(handle.clone())
                            .width(img_w)
                            .height(img_h)
                            .content_fit(ContentFit::ScaleDown);

                        button(gif_img)
                            .on_press(ThreadMessage::ToggleExpandMedia(post_path.clone()))
                            .padding(0)
                            .style(|_theme, _status| iced::widget::button::Style::default())
                            .into()
                    } else if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, board_code, thread_no, post) {
                        // Display the thumbnail image while decoding, seamlessly transitioning to animated GIF
                        let img_widget = image(thumb_path)
                            .width(img_w)
                            .height(img_h)
                            .content_fit(ContentFit::ScaleDown);

                        button(img_widget)
                            .on_press(ThreadMessage::ToggleExpandMedia(post_path.clone()))
                            .padding(0)
                            .style(|_theme, _status| iced::widget::button::Style::default())
                            .into()
                    } else {
                        Space::new().into()
                    }
                } else if let Some(p) = local_path {
                    let full_img = image(p)
                        .width(img_w)
                        .height(img_h)
                        .content_fit(ContentFit::ScaleDown);

                    button(full_img)
                        .on_press(ThreadMessage::ToggleExpandMedia(post_path.clone()))
                        .padding(0)
                        .style(|_theme, _status| iced::widget::button::Style::default())
                        .into()
                } else if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, board_code, thread_no, post) {
                    let img_widget = image(thumb_path)
                        .width(img_w)
                        .height(img_h)
                        .content_fit(ContentFit::ScaleDown);

                    button(img_widget)
                        .on_press(ThreadMessage::ToggleExpandMedia(post_path.clone()))
                        .padding(0)
                        .style(|_theme, _status| iced::widget::button::Style::default())
                        .into()
                } else {
                    Space::new().into()
                }
            } else if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, board_code, thread_no, post) {
                let (t_w, t_h) = calculate_thumbnail_size(post.tn_w, post.tn_h, post.w, post.h, 200.0);
                let img_widget = image(thumb_path)
                    .width(t_w)
                    .height(t_h)
                    .content_fit(ContentFit::Contain);

                let thumb_btn = button(img_widget)
                    .on_press(ThreadMessage::ToggleExpandMedia(post_path))
                    .padding(0)
                    .style(|_theme, _status| iced::widget::button::Style {
                        background: None,
                        border: iced::Border::default(),
                        ..Default::default()
                    });

                thumb_btn.into()
            } else {
                Space::new().into()
            };

            (Some(file_info.into()), Some(media_widget))
        } else {
            (None, None)
        };

        if let Some(f_info) = file_info_element {
            top_header_col = top_header_col.push(f_info);
        }

        let mut card_content = column![top_header_col].spacing(6);

        let current_path = vec![post.no];

        // Post replies (backlinks to other posts that replied to this post)
        let replies_to_this = if let Some(t) = thread_data {
            t.replies_to(post.no)
        } else {
            Vec::new()
        };

        let reply_buttons: Option<Element<'a, ThreadMessage>> = if !replies_to_this.is_empty() {
            let mut r_row = row![
                text("Replies:").size(11).color(TEXT_MUTED)
            ].spacing(6).align_y(Alignment::Center);

            for reply_no in replies_to_this {
                let label = format!(">>{}", reply_no);
                let reply_btn = mouse_area(
                    container(text(label).size(11).color(ACCENT))
                        .padding([1, 4])
                        .style(|_theme| iced::widget::container::Style {
                            background: Some(BG_INPUT.into()),
                            border: iced::Border {
                                color: BORDER_COLOR,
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
        } else {
            None
        };

        // Comment body: selectable text_editor with ChanHighlighter (greentext in green, quotes in accent)
        let com_element: Option<Element<'a, ThreadMessage>> = if let Some(com) = &post.com {
            if let Some(content) = comment_contents.get(&current_path) {
                let post_no = post.no;
                let path_cloned = current_path.clone();
                let editor = text_editor(content)
                    .size(s_body)
                    .padding(0)
                    .highlight_with::<ChanHighlighter>((), chan_highlighter_format)
                    .style(|_theme, _status| iced::widget::text_editor::Style {
                        background: iced::Background::Color(iced::Color::TRANSPARENT),
                        border: iced::Border::default(),
                        placeholder: TEXT_MUTED,
                        value: TEXT_PRIMARY,
                        selection: ACCENT,
                    })
                    .on_action(move |action| ThreadMessage::CommentAction { path: path_cloned.clone(), post_no, action });

                Some(editor.into())
            } else {
                Some(Self::render_comment_with_clickable_quotes(com, &current_path, font_scale))
            }
        } else {
            None
        };

        let mut right_col = column![].spacing(4).width(Length::Fill);
        if let Some(sub) = post.clean_sub() {
            right_col = right_col.push(
                text(sub)
                    .size(s_sub)
                    .color(TEXT_PRIMARY),
            );
        }
        if let Some(r_btns) = reply_buttons {
            right_col = right_col.push(r_btns);
        }
        if let Some(com) = com_element {
            right_col = right_col.push(com);
        }

        // Body: only push down text content if necessary (when expanded image is wide or text would be cramped)
        if let Some(media) = media_element {
            if should_push_down {
                card_content = card_content.push(media);
                card_content = card_content.push(right_col);
            } else {
                let body_row = row![media, right_col].spacing(8).align_y(Alignment::Start);
                card_content = card_content.push(body_row);
            }
        } else {
            card_content = card_content.push(right_col);
        }

        // Recursively render nested reply posts (only inside the clicked post branch)
        #[allow(clippy::too_many_arguments)]
        let nested_elements = Self::render_nested_replies(
            &current_path,
            thread_data,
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
        );
        for nested_el in nested_elements {
            card_content = card_content.push(nested_el);
        }

        let post_bg = if idx.is_multiple_of(2) { BG_CARD } else { BG_CARD_ALT };

        let card = container(card_content)
            .id(post_card_id(post.no))
            .padding(8)
            .width(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(post_bg.into()),
                border: iced::Border {
                    color: if is_focused {
                        ACCENT
                    } else if is_matched {
                        crate::iced_ui::theme::MATCH_HIGHLIGHT
                    } else {
                        BORDER_COLOR
                    },
                    width: if is_focused || is_matched { 2.0 } else { 1.0 },
                    radius: 6.0.into(),
                },
                ..Default::default()
            });

        mouse_area(card)
            .on_press(ThreadMessage::PostFocused(idx))
            .into()
    }

    fn render_comment_with_clickable_quotes<'a>(
        raw_com: &str,
        current_path: &[u64],
        font_scale: f32,
    ) -> Element<'a, ThreadMessage> {
        let scale = font_scale.clamp(0.5, 3.0);
        let s_body = (13.0 * scale).round();
        let clean = crate::model::api::clean_html_comment(raw_com);
        let mut com_column = column![].spacing(2);

        for line in clean.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                com_column = com_column.push(Space::new().height(Length::Fixed(6.0)));
                continue;
            }

            let is_greentext = trimmed.starts_with('>') && !trimmed.starts_with(">>");
            let mut line_row = row![].spacing(4);

            for word in line.split_whitespace() {
                if let Some(target) = parse_quote_target(word) {
                    let quote_link = mouse_area(
                        text(word.to_string())
                            .size(s_body)
                            .color(ACCENT),
                    )
                    .on_press(ThreadMessage::QuoteLeftClicked {
                        path: current_path.to_vec(),
                        target: target.clone(),
                    })
                    .on_right_press(ThreadMessage::QuoteRightClicked {
                        target,
                    })
                    .interaction(iced::mouse::Interaction::Pointer);

                    line_row = line_row.push(quote_link);
                } else {
                    let color = if is_greentext {
                        ACCENT_GREEN
                    } else {
                        TEXT_PRIMARY
                    };
                    line_row = line_row.push(
                        text(word.to_string())
                            .size(s_body)
                            .color(color),
                    );
                }
            }

            com_column = com_column.push(line_row.wrap());
        }

        com_column.into()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_nested_replies<'a>(
        current_path: &[u64],
        thread_data: Option<&'a Thread>,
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
    ) -> Vec<Element<'a, ThreadMessage>> {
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
                            .style(|_theme, _status| iced::widget::button::Style {
                                background: Some(DANGER.into()),
                                text_color: TEXT_PRIMARY,
                                border: iced::Border {
                                    radius: 3.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            });

                        let mut nested_header = row![
                            text(format!("↳ Nested Reply #{}", quoted_post.no)).size((11.0 * scale).round()).color(ACCENT),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center);

                        if let Some(code) = &quoted_post.country {
                            let flag_widget = crate::iced_ui::components::render_flag_badge(storage_dir, code, quoted_post.country_name.as_deref());
                            nested_header = nested_header.push(flag_widget);
                        }

                        nested_header = nested_header.push(text(quoted_post.clean_name()).size((11.0 * scale).round()).color(TEXT_SECONDARY));
                        if let Some(now) = &quoted_post.now {
                            nested_header = nested_header.push(text(now).size((10.0 * scale).round()).color(TEXT_MUTED));
                        }
                        nested_header = nested_header.push(Space::new().width(Length::Fill));
                        nested_header = nested_header.push(unnest_btn);

                        let mut nested_col = column![nested_header].spacing(4).width(Length::Fill);

                        if let Some(sub) = quoted_post.clean_sub() {
                            nested_col = nested_col.push(text(sub).size(s_nested).color(TEXT_PRIMARY));
                        }

                        // Replies to this nested post
                        let nested_replies = thread.replies_to(quoted_post.no);
                        if !nested_replies.is_empty() {
                            let mut r_row = row![text("Replies:").size(10).color(TEXT_MUTED)].spacing(4).align_y(Alignment::Center);
                            for reply_no in nested_replies {
                                let label = format!(">>{}", reply_no);
                                let btn = mouse_area(
                                    container(text(label).size(10).color(ACCENT))
                                        .padding([1, 4])
                                        .style(|_theme| iced::widget::container::Style {
                                            background: Some(BG_CARD.into()),
                                            border: iced::Border {
                                                color: BORDER_COLOR,
                                                width: 1.0,
                                                radius: 3.0.into(),
                                            },
                                            ..Default::default()
                                        }),
                                )
                                .on_press(ThreadMessage::QuoteLeftClicked {
                                    path: child_path.clone(),
                                    target: QuoteTarget::Local(reply_no),
                                })
                                .on_right_press(ThreadMessage::QuoteRightClicked {
                                    target: QuoteTarget::Local(reply_no),
                                })
                                .interaction(iced::mouse::Interaction::Pointer);

                                r_row = r_row.push(btn);
                            }
                            nested_col = nested_col.push(r_row.wrap().vertical_spacing(3));
                        }

                        if let Some(com) = &quoted_post.com {
                            if let Some(content) = comment_contents.get(&child_path) {
                                let post_no = quoted_post.no;
                                let path_cloned = child_path.clone();
                                let editor = text_editor(content)
                                    .size(s_nested)
                                    .padding(0)
                                    .highlight_with::<ChanHighlighter>((), chan_highlighter_format)
                                    .style(|_theme, _status| iced::widget::text_editor::Style {
                                        background: iced::Background::Color(iced::Color::TRANSPARENT),
                                        border: iced::Border::default(),
                                        placeholder: TEXT_MUTED,
                                        value: TEXT_PRIMARY,
                                        selection: ACCENT,
                                    })
                                    .on_action(move |action| ThreadMessage::CommentAction { path: path_cloned.clone(), post_no, action });

                                nested_col = nested_col.push(editor);
                            } else {
                                nested_col = nested_col.push(Self::render_comment_with_clickable_quotes(com, &child_path, font_scale));
                            }
                        }

                        let mut nested_media_element: Option<Element<'a, ThreadMessage>> = None;
                        let is_expanded = quoted_post.has_file() && expanded_media.contains(&child_path);

                        if quoted_post.has_file() {
                            if quoted_post.is_video() {
                                let (t_w, t_h) = calculate_thumbnail_size(quoted_post.tn_w, quoted_post.tn_h, quoted_post.w, quoted_post.h, 110.0);
                                let thumb_content: Element<'a, ThreadMessage> = if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, board_code, thread_no, quoted_post) {
                                    image(thumb_path)
                                        .width(t_w)
                                        .height(t_h)
                                        .content_fit(ContentFit::Contain)
                                        .into()
                                } else {
                                    container(text("▶ Video").size(10).color(TEXT_MUTED))
                                        .width(t_w)
                                        .height(t_h)
                                        .center_x(t_w)
                                        .center_y(t_h)
                                        .into()
                                };

                                let thumb_btn = button(thumb_content)
                                    .on_press(ThreadMessage::ToggleExpandMedia(child_path.clone()))
                                    .padding(0)
                                    .style(|_theme, _status| iced::widget::button::Style {
                                        background: None,
                                        border: iced::Border::default(),
                                        ..Default::default()
                                    });

                                nested_media_element = Some(thumb_btn.into());
                            } else if is_expanded {
                                let (local_path, _) = resolve_thread_media(storage_dir, board_code, thread_no, quoted_post);
                                let indent_offset = (child_path.len() as f32 * 20.0) + 48.0;
                                let nested_available_w = (viewport_width - indent_offset).max(200.0);
                                let available_h = (viewport_height - 110.0).max(200.0);
                                let (img_w, img_h) = calculate_expanded_image_size(quoted_post.w, quoted_post.h, nested_available_w, available_h);

                                let is_gif = quoted_post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".gif")).unwrap_or(false);
                                let expanded_content: Element<'a, ThreadMessage> = if is_gif {
                                    if let Some(anim) = local_path.as_ref().and_then(|p| gif_cache.get(p)) {
                                        let handle = anim.frame_at(elapsed);
                                        image(handle.clone()).width(img_w).height(img_h).content_fit(ContentFit::ScaleDown).into()
                                    } else if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, board_code, thread_no, quoted_post) {
                                        image(thumb_path).width(img_w).height(img_h).content_fit(ContentFit::ScaleDown).into()
                                    } else {
                                        Space::new().into()
                                    }
                                } else if let Some(p) = local_path {
                                    image(p).width(img_w).height(img_h).content_fit(ContentFit::ScaleDown).into()
                                } else if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, board_code, thread_no, quoted_post) {
                                    image(thumb_path).width(img_w).height(img_h).content_fit(ContentFit::ScaleDown).into()
                                } else {
                                    Space::new().into()
                                };

                                let exp_btn = button(expanded_content)
                                    .on_press(ThreadMessage::ToggleExpandMedia(child_path.clone()))
                                    .padding(2)
                                    .style(|_theme, _status| iced::widget::button::Style {
                                        background: Some(BG_INPUT.into()),
                                        border: iced::Border {
                                            color: ACCENT,
                                            width: 1.0,
                                            radius: 4.0.into(),
                                        },
                                        ..Default::default()
                                    });

                                nested_media_element = Some(exp_btn.into());
                            } else if let Some(thumb_path) = resolve_thread_thumbnail(storage_dir, board_code, thread_no, quoted_post) {
                                let (t_w, t_h) = calculate_thumbnail_size(quoted_post.tn_w, quoted_post.tn_h, quoted_post.w, quoted_post.h, 110.0);
                                let thumb_btn = button(
                                    image(thumb_path)
                                        .width(t_w)
                                        .height(t_h)
                                        .content_fit(ContentFit::Contain),
                                )
                                .on_press(ThreadMessage::ToggleExpandMedia(child_path.clone()))
                                .padding(0)
                                .style(|_theme, _status| iced::widget::button::Style {
                                    background: None,
                                    border: iced::Border::default(),
                                    ..Default::default()
                                });

                                nested_media_element = Some(thumb_btn.into());
                            }
                        }

                        let mut nested_card_col = column![].spacing(6);
                        if let Some(media) = nested_media_element {
                            let indent_offset = (child_path.len() as f32 * 20.0) + 48.0;
                            let nested_available_w = (viewport_width - indent_offset).max(200.0);
                            let available_h = (viewport_height - 110.0).max(200.0);
                            let (img_w, _) = calculate_expanded_image_size(quoted_post.w, quoted_post.h, nested_available_w, available_h);
                            let exp_pixel_w = match img_w {
                                Length::Fixed(w) => w,
                                _ => 0.0,
                            };
                            let should_push_down = is_expanded && (exp_pixel_w > nested_available_w * 0.55 || (nested_available_w - exp_pixel_w - 6.0) < 250.0);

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

                        // Recursively render deeper nested replies using child_path!
                        let deeper_children = Self::render_nested_replies(
                            &child_path,
                            thread_data,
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
                        );

                        for child in deeper_children {
                            nested_card_col = nested_card_col.push(child);
                        }

                        let nested_bg = if child_idx % 2 == 0 {
                            BG_INPUT
                        } else {
                            BG_INPUT_ALT
                        };

                        let nested_card = container(nested_card_col)
                            .id(post_path_card_id(&child_path))
                            .padding(8)
                            .width(Length::Fill)
                            .style(move |_theme| iced::widget::container::Style {
                                background: Some(nested_bg.into()),
                                border: iced::Border {
                                    color: ACCENT,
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
    ) -> Element<'a, ThreadMessage> {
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
            container(text("📷 Loading...").size(12).color(TEXT_MUTED))
                .width(Length::Fixed(150.0))
                .height(Length::Fixed(150.0))
                .center_x(Length::Fixed(150.0))
                .center_y(Length::Fixed(150.0))
                .into()
        };

        container(content)
            .padding(6)
            .style(|_theme| iced::widget::container::Style {
                background: Some(BG_CARD.into()),
                border: iced::Border {
                    color: BORDER_COLOR,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .into()
    }
}
