use iced::widget::{column, container, mouse_area, scrollable, text, Id};
use iced::{Element, Length};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::iced_ui::components::post_card::{build_thread_post_media, PostCard};
use crate::iced_ui::components::rich_comment::render_comment_static;
use crate::iced_ui::components::toolbar::Toolbar;
use crate::iced_ui::gif::GifAnimation;
use crate::iced_ui::theme::{ACCENT, BG_BASE, BG_INPUT, BORDER_COLOR, TEXT_MUTED};
use crate::model::api::post::Post;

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
    ToggleExpandMedia(u64),
    RequestLoadGif(PathBuf),
    OpenThread {
        board_code: String,
        thread_no: u64,
        post_no: u64,
    },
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
        expanded_media: &'a [Vec<u64>],
        gif_cache: &'a HashMap<PathBuf, GifAnimation>,
        elapsed: Duration,
        viewport_height: f32,
        viewport_width: f32,
        highlight_matches: Option<&[usize]>,
        font_scale: f32,
    ) -> Element<'a, ContainerMessage> {
        let toolbar_container = Toolbar::new()
            .title(format!("Container: {}", container_title))
            .push_pill(format!("{} threads", child_thread_count))
            .push_pill(format!("{} merged posts", merged_posts.len()))
            .search("Search merged posts...", search_filter, ContainerMessage::FilterChanged)
            .refresh(is_refreshing, ContainerMessage::Refresh)
            .view();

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
                    .color(TEXT_MUTED),
                )
                .padding(24)
                .center_x(Length::Fill),
            );
        } else {
            let q = search_filter.trim().to_lowercase();
            for (idx, item) in merged_posts.iter().enumerate() {
                let p = &item.post;
                let sub = p.clean_sub().unwrap_or_default();
                let com = p.clean_com().unwrap_or_default();
                let name = p.clean_name();

                if !q.is_empty()
                    && !sub.to_lowercase().contains(&q)
                    && !com.to_lowercase().contains(&q)
                    && !name.to_lowercase().contains(&q)
                    && !p.no.to_string().contains(&q)
                {
                    continue;
                }

                let is_focused = idx == focused_idx;
                let is_matched = highlight_matches.map(|m| m.contains(&idx)).unwrap_or(false);

                let source_badge = mouse_area(
                    container(text(format!("/{}/#{}", item.board_code, item.thread_no)).size(11).color(ACCENT))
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
                .on_press(ContainerMessage::OpenThread {
                    board_code: item.board_code.clone(),
                    thread_no: item.thread_no,
                    post_no: p.no,
                })
                .interaction(iced::mouse::Interaction::Pointer);

                let is_expanded = p.has_file() && expanded_media.contains(&vec![p.no]);

                let (file_info, media, should_push_down) = build_thread_post_media(
                    storage_dir,
                    &item.board_code,
                    item.thread_no,
                    p,
                    is_expanded,
                    gif_cache,
                    elapsed,
                    viewport_width,
                    viewport_height,
                    175.0,
                    ContainerMessage::ToggleExpandMedia(p.no),
                );

                let comment_widget = p.com.as_deref().map(|c| render_comment_static(c, font_scale));

                let card = PostCard::new(p, storage_dir, idx)
                    .id(container_post_card_id(p.no))
                    .focused(is_focused)
                    .matched(is_matched)
                    .font_scale(font_scale)
                    .push_leading_header(source_badge)
                    .file_info(file_info)
                    .media(media, should_push_down)
                    .comment(comment_widget)
                    .on_press(ContainerMessage::PostFocused(idx))
                    .view();

                post_list = post_list.push(card);
            }
        }

        let main_layout = column![
            toolbar_container,
            scrollable(post_list)
                .id(Id::new(CONTAINER_SCROLLABLE_ID))
                .height(Length::Fill),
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
}
