use std::collections::HashMap;
use std::path::Path;
use iced::widget::{button, column, container, row, scrollable, text, Id};
use iced::{Alignment, Element, Length, Widget};

pub use crate::gui::components::rich_comment::{
    chan_highlighter_format, render_comment_with_clickable_quotes, render_selectable_comment,
    ChanHighlight, ChanHighlighter, QuoteAction,
};
pub use crate::gui::components::PostStreamMessage;
pub use crate::gui::media::{calculate_expanded_image_size, calculate_thumbnail_size};
pub use crate::model::session::ThreadViewMode;

use crate::gui::components::post_card::{build_thread_post_media, PostCard};
use crate::gui::components::toolbar::{
    toolbar_button, toolbar_disabled_button_style, toolbar_toggle_button, Toolbar,
};
use crate::gui::components::ViewContext;
use crate::gui::theme::AppPalette;
use crate::model::api::post::Post;

pub const THREAD_SCROLLABLE_ID: &str = "thread_scrollable";

pub fn gallery_post_card_id(post_no: u64) -> iced::widget::Id {
    iced::widget::Id::from(format!("gallery_post_{}", post_no))
}

pub fn post_path_card_id(path: &[u64]) -> iced::widget::Id {
    let s = format!(
        "post_card_{}",
        path.iter().map(|n| n.to_string()).collect::<Vec<_>>().join("_")
    );
    iced::widget::Id::from(s)
}

pub fn post_card_id(post_no: u64) -> iced::widget::Id {
    post_path_card_id(&[post_no])
}

pub fn post_body_path_card_id(path: &[u64]) -> iced::widget::Id {
    let s = format!(
        "post_body_card_{}",
        path.iter().map(|n| n.to_string()).collect::<Vec<_>>().join("_")
    );
    iced::widget::Id::from(s)
}

pub fn post_body_card_id(post_no: u64) -> iced::widget::Id {
    post_body_path_card_id(&[post_no])
}

/// Renders backlink buttons for posts that quoted the given post (e.g. `Replies: >>123456 >>789012`).
pub fn render_reply_backlinks<'a>(
    replies: Vec<u64>,
    current_path: &[u64],
    bg_color: iced::Color,
    text_size: f32,
    palette: &AppPalette,
) -> Option<Element<'a, PostStreamMessage>> {
    crate::gui::components::rich_comment::render_reply_backlinks(
        replies,
        current_path,
        bg_color,
        text_size,
        palette,
        |action| match action {
            QuoteAction::LeftClicked { path, target } => {
                PostStreamMessage::QuoteLeftClicked { path, target }
            }
            QuoteAction::RightClicked { target } => PostStreamMessage::QuoteRightClicked { target },
        },
    )
}

pub struct ThreadView;

impl ThreadView {
    pub fn view<'a>(
        board_code: &'a str,
        thread_no: u64,
        auto_update: bool,
        auto_update_secs: u64,
        unread_count: usize,
        is_dead: bool,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        let palette = ctx.palette;
        let p = *palette;
        let thread_data = ctx.tab_state.thread_data.as_ref();
        let view_mode = ctx.tab_state.view_mode;
        let search_filter = &ctx.tab_state.search_filter;

        let back_btn = toolbar_button(
            format!("← /{}/", board_code),
            palette,
            PostStreamMessage::BackToBoard,
        );

        let total_posts = thread_data.map(|t| t.posts.len()).unwrap_or(0);
        let total_images = thread_data
            .map(|t| t.posts.iter().filter(|p| p.has_file()).count())
            .unwrap_or(0);

        let all_btn = toolbar_toggle_button(
            "All Posts",
            view_mode == ThreadViewMode::All,
            palette,
            PostStreamMessage::ViewModeChanged(ThreadViewMode::All),
        );

        let images_btn = toolbar_toggle_button(
            "📷 Images",
            view_mode == ThreadViewMode::ImagesOnly,
            palette,
            PostStreamMessage::ViewModeChanged(ThreadViewMode::ImagesOnly),
        );

        let gallery_btn = toolbar_toggle_button(
            "🖼 Gallery",
            view_mode == ThreadViewMode::Gallery,
            palette,
            PostStreamMessage::ViewModeChanged(ThreadViewMode::Gallery),
        );

        let auto_btn = if is_dead {
            button(
                text("⏱ Auto: OFF (Dead)")
                    .size(12)
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .padding([4, 8])
            .style(move |_theme, _status| toolbar_disabled_button_style(&p))
            .boxed()
        } else {
            let label = if auto_update {
                format!("⏱ Auto ({}s): ON", auto_update_secs)
            } else {
                format!("⏱ Auto ({}s): OFF", auto_update_secs)
            };
            toolbar_toggle_button(
                label,
                auto_update,
                palette,
                PostStreamMessage::ToggleAutoUpdate,
            )
        };

        let mut toolbar = Toolbar::new(palette)
            .push_left(back_btn)
            .title(format!("Thread #{}", thread_no))
            .push_pill(format!("{} posts", total_posts))
            .push_pill(format!("{} images", total_images));

        if is_dead {
            let dead_badge = container(
                text("404")
                    .size(11)
                    .wrapping(iced::widget::text::Wrapping::None)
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
            let unread_you = ctx.tab_state.unread_you_count;
            let badge_label = if unread_you > 0 {
                format!("▼ +{} new ({} You)", unread_count, unread_you)
            } else {
                format!("▼ +{} new", unread_count)
            };
            let badge_bg = if unread_you > 0 {
                p.accent_orange
            } else {
                p.accent_green
            };
            let unread_badge = button(
                text(badge_label)
                    .size(12)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(p.text_primary),
            )
            .padding([4, 8])
            .style(move |_theme, _status| iced::widget::button::Style {
                background: Some(badge_bg.into()),
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                text_color: p.text_primary,
                ..Default::default()
            })
            .on_press(PostStreamMessage::JumpToNewPosts);
            toolbar = toolbar.push_left(unread_badge);
        }

        let you_reply_count = ctx
            .tab_state
            .visible_you_reply_indices(
                &crate::model::tab::TabKind::Thread {
                    board_code: board_code.to_string(),
                    thread_no,
                    title: String::new(),
                    site: "4chan".to_string(),
                },
                ctx.filters,
            )
            .len();
        if you_reply_count > 0 {
            let you_replies_btn = toolbar_button(
                format!("↩ {} (You)", you_reply_count),
                palette,
                PostStreamMessage::JumpToNextYouReply,
            );
            toolbar = toolbar.push_left(you_replies_btn);
        }

        let reply_btn = toolbar_toggle_button(
            "✏ Reply",
            ctx.tab_state.draft.is_open,
            palette,
            PostStreamMessage::ToggleQuickReply,
        );

        let selected_count = ctx.tab_state.selected_posts.len();
        let selected_mode_label = if selected_count > 0 {
            format!("✓ Selected ({})", selected_count)
        } else {
            "✓ Selected".to_string()
        };
        let selected_mode_target = if view_mode == ThreadViewMode::SelectedOnly {
            ThreadViewMode::All
        } else {
            ThreadViewMode::SelectedOnly
        };
        let selected_btn = toolbar_toggle_button(
            selected_mode_label,
            view_mode == ThreadViewMode::SelectedOnly,
            palette,
            PostStreamMessage::ViewModeChanged(selected_mode_target),
        );
        let shot_post_label = if selected_count > 0 {
            format!("📸 Selected ({})", selected_count)
        } else {
            "📸 Post".to_string()
        };
        let shot_post_btn = toolbar_button(
            shot_post_label,
            palette,
            PostStreamMessage::ScreenshotSelectedPosts,
        );
        let shot_thread_btn = toolbar_button(
            "📸 Thread",
            palette,
            PostStreamMessage::ScreenshotThread,
        );

        let mut toolbar = toolbar
            .push_left(reply_btn)
            .push_left(shot_post_btn)
            .push_left(shot_thread_btn);

        if selected_count > 0 {
            let clear_sel_btn = toolbar_button(
                format!("✕ Clear ({})", selected_count),
                palette,
                PostStreamMessage::ClearSelectedPosts,
            );
            toolbar = toolbar.push_left(clear_sel_btn);
        }

        if let Some(ref status) = ctx.tab_state.screenshot_status {
            toolbar = toolbar.push_pill(status.clone());
        }

        let toolbar_container = toolbar
            .push_right(all_btn)
            .push_right(images_btn)
            .push_right(gallery_btn)
            .push_right(selected_btn)
            .search("Filter", search_filter, PostStreamMessage::FilterChanged)
            .refresh(ctx.is_refreshing, PostStreamMessage::Refresh)
            .push_right(auto_btn)
            .view();

        let body_content: Element<'a, PostStreamMessage> = if view_mode == ThreadViewMode::Gallery {
            let mut cards = Vec::new();
            if let Some(thread) = thread_data {
                for (orig_idx, post) in thread.posts.iter().enumerate() {
                    if !post.has_file() {
                        continue;
                    }
                    if !ctx
                        .tab_state
                        .is_post_visible_in_tab(post, board_code, ctx.filters)
                    {
                        continue;
                    }
                    let card = Self::view_gallery_card(
                        board_code,
                        thread_no,
                        post,
                        orig_idx,
                        false,
                        ctx,
                    );
                    cards.push(card);
                }
            }
            let gallery_grid = row(cards).spacing(12).wrap();
            scrollable(container(gallery_grid).padding(16))
                .id(Id::new(THREAD_SCROLLABLE_ID))
                .auto_scroll(true)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(|s| PostStreamMessage::Scrolled(s.viewport))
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

                let mut rendered_count = 0usize;
                for (idx, post) in thread.posts.iter().enumerate() {
                    if !ctx
                        .tab_state
                        .is_post_visible_in_tab(post, board_code, ctx.filters)
                    {
                        continue;
                    }

                    rendered_count += 1;
                    let card = Self::view_single_post(
                        board_code,
                        thread_no,
                        post,
                        idx,
                        &replies_map,
                        false,
                        ctx,
                    );
                    post_list = post_list.push(card);
                }

                if rendered_count == 0 && view_mode == ThreadViewMode::SelectedOnly {
                    post_list = post_list.push(
                        container(
                            text("No selected posts to display. Click ☐ on a post header or press 'Alt+s' to select posts.")
                                .size(14)
                                .color(p.text_muted),
                        )
                        .padding(24)
                        .center_x(Length::Fill)
                        .boxed(),
                    );
                }
            } else {
                let empty_msg = if is_dead {
                    column![
                        text("404 Not Found").size(22).color(p.danger),
                        text("This thread does not exist or has been pruned from the server.")
                            .size(13)
                            .color(p.text_secondary),
                    ]
                    .spacing(6)
                    .align_x(Alignment::Center)
                } else {
                    column![text("Loading thread posts...").size(14).color(p.text_muted)]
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
                .auto_scroll(true)
                .on_scroll(|scroll| PostStreamMessage::Scrolled(scroll.viewport))
                .height(Length::Fill)
                .boxed()
        };

        crate::gui::components::page_layout::PageLayout::view(
            toolbar_container,
            body_content,
            palette,
        )
    }

    pub fn render_screenshot_element<'a>(
        board_code: &'a str,
        thread_no: u64,
        post_nos: &[u64],
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        let p = *ctx.palette;
        let thread_data = ctx.tab_state.thread_data.as_ref();
        let view_mode = ctx.tab_state.view_mode;

        if view_mode == ThreadViewMode::Gallery {
            let mut cards = Vec::new();
            if let Some(thread) = thread_data {
                for (orig_idx, post) in thread.posts.iter().enumerate() {
                    if !post_nos.contains(&post.no) || !post.has_file() {
                        continue;
                    }
                    cards.push(Self::view_gallery_card(
                        board_code,
                        thread_no,
                        post,
                        orig_idx,
                        true,
                        ctx,
                    ));
                }
            }
            let gallery_grid = row(cards).spacing(12).wrap();
            container(gallery_grid)
                .padding(16)
                .width(Length::Fixed(ctx.viewport_width))
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_base.into()),
                    ..Default::default()
                })
                .boxed()
        } else {
            let mut post_list = column![].spacing(12).padding(12).width(Length::Fixed(ctx.viewport_width));
            if let Some(thread) = thread_data {
                let mut replies_map: HashMap<u64, Vec<u64>> = HashMap::new();
                for p in &thread.posts {
                    for q in p.extract_reply_quotes() {
                        replies_map.entry(q).or_default().push(p.no);
                    }
                }
                for (idx, post) in thread.posts.iter().enumerate() {
                    if !post_nos.contains(&post.no) {
                        continue;
                    }
                    let card = Self::view_single_post(
                        board_code,
                        thread_no,
                        post,
                        idx,
                        &replies_map,
                        true,
                        ctx,
                    );
                    post_list = post_list.push(card);
                }
            }
            container(post_list)
                .width(Length::Fixed(ctx.viewport_width))
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_base.into()),
                    ..Default::default()
                })
                .boxed()
        }
    }

    fn view_single_post<'a>(
        board_code: &'a str,
        thread_no: u64,
        post: &'a Post,
        idx: usize,
        replies_map: &HashMap<u64, Vec<u64>>,
        for_screenshot: bool,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        let palette = ctx.palette;
        let p = *palette;
        let current_path = vec![post.no];
        let is_focused = !for_screenshot && idx == ctx.tab_state.focused_idx;
        let is_matched = !for_screenshot && ctx.highlight_matches.map(|m| m.contains(&idx)).unwrap_or(false);

        let (file_info_element, media_element, should_push_down) = build_thread_post_media(
            ctx.with_thumbnail_size(200.0),
            board_code,
            thread_no,
            post,
            &current_path,
            PostStreamMessage::ToggleExpandMedia(current_path.clone()),
            Some(PostStreamMessage::OpenMediaExternal(post.no)),
        );

        let empty_replies = Vec::new();
        let replies_to_this = replies_map.get(&post.no).unwrap_or(&empty_replies);
        let reply_buttons = crate::gui::components::rich_comment::render_reply_backlinks_with_you(
            replies_to_this.clone(),
            &current_path,
            p.bg_input,
            11.0,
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
        );

        let com_element: Option<Element<'a, PostStreamMessage>> = post
            .com
            .as_ref()
            .map(|com| render_selectable_comment(ctx, com, &current_path, post.no, 13.0));

        let nested_elements = Self::render_nested_replies(
            &current_path,
            board_code,
            thread_no,
            replies_map,
            ctx,
        );

        let is_root_focused = is_focused && ctx.tab_state.focused_nested_path.is_none();
        let is_you = ctx.tab_state.is_you_post(post.no);
        let quotes_you = ctx.tab_state.quotes_you_post(post);
        let is_selected = !for_screenshot && ctx.tab_state.is_post_selected(post.no);
        let delete_bar = if for_screenshot {
            None
        } else {
            ctx.tab_state
                .delete_confirm
                .as_ref()
                .filter(|d| d.post_no == post.no)
                .map(|d| {
                    crate::gui::components::quick_reply::QuickReplyPanel::view_delete_confirmation(
                        d, palette,
                    )
                    .map(PostStreamMessage::QuickReply)
                    .boxed()
                })
        };

        let mut post_card = PostCard::new(post, ctx.storage_dir, idx, palette)
            .id(post_card_id(post.no))
            .body_id(post_body_card_id(post.no))
            .focused(is_root_focused)
            .matched(is_matched)
            .selected(is_selected)
            .is_you(is_you)
            .quotes_you(quotes_you)
            .font_scale(ctx.font_scale)
            .show_badges(true, true, true)
            .file_info(file_info_element)
            .media(media_element, should_push_down)
            .replies_row(reply_buttons)
            .comment(com_element)
            .delete_bar(delete_bar)
            .on_number_click(PostStreamMessage::QuotePost(post.no))
            .on_toggle_you(PostStreamMessage::TogglePostYou(post.no))
            .on_delete_request(PostStreamMessage::OpenDeletePost(post.no))
            .on_press(PostStreamMessage::PostFocused(idx));

        if !for_screenshot {
            post_card = post_card.on_toggle_select(PostStreamMessage::ToggleSelectPost(post.no));
        }

        for nested_el in nested_elements {
            post_card = post_card.push_extra_child(nested_el);
        }

        post_card.view()
    }

    fn render_nested_replies<'a>(
        current_path: &[u64],
        board_code: &'a str,
        thread_no: u64,
        replies_map: &HashMap<u64, Vec<u64>>,
        ctx: ViewContext<'a, '_>,
    ) -> Vec<Element<'a, PostStreamMessage>> {
        let thread_data = ctx.tab_state.thread_data.as_ref();
        let find_post = move |no| {
            thread_data.and_then(|t| t.find_post(no)).map(|post| {
                crate::gui::components::nested_replies::NestedPostInfo {
                    post,
                    board_code,
                    thread_no,
                    show_board_code: false,
                }
            })
        };

        crate::gui::components::nested_replies::render_nested_replies(
            current_path,
            &find_post,
            replies_map,
            ctx,
        )
    }

    fn view_gallery_card<'a>(
        board_code: &'a str,
        thread_no: u64,
        post: &'a Post,
        orig_idx: usize,
        for_screenshot: bool,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        let p_no = post.no;
        let is_focused = !for_screenshot && orig_idx == ctx.tab_state.focused_idx;
        let is_selected = !for_screenshot && ctx.tab_state.is_post_selected(p_no);
        let mut card = crate::gui::components::gallery_card::GalleryCard::new(
            post,
            board_code,
            thread_no,
            ctx.storage_dir,
            ctx.palette,
            gallery_post_card_id(post.no),
        )
        .font_scale(ctx.font_scale)
        .focused(is_focused)
        .selected(is_selected)
        .on_focus(PostStreamMessage::PostFocused(orig_idx))
        .on_open_media(PostStreamMessage::OpenMediaExternal(p_no))
        .on_right_click(PostStreamMessage::SelectPostAndSwitchView {
            post_no: p_no,
            mode: ThreadViewMode::All,
        });
        if !for_screenshot {
            card = card.on_toggle_select(PostStreamMessage::ToggleSelectPost(p_no));
        }
        card.view()
    }
}

pub(crate) fn check_original_media_exists(
    storage_dir: &Path,
    board_code: &str,
    thread_no: u64,
    post: &Post,
) -> bool {
    crate::model::archive_store::ArchiveStore::new(storage_dir)
        .get_existing_thread_media(board_code, thread_no, post)
        .is_some()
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
