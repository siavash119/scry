use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::Wrapping;
use iced::widget::{column, container, mouse_area, row, scrollable, text, Id};
use iced::{Element, Length, Widget};
use std::collections::HashMap;

pub use crate::gui::components::PostStreamMessage;
pub use crate::model::session::MergedPostItem;

use crate::gui::components::post_card::{build_thread_post_media, PostCard};
use crate::gui::components::rich_comment::{render_selectable_comment, QuoteAction};
use crate::gui::components::thread_view::ThreadViewMode;
use crate::gui::components::toolbar::{toolbar_button, toolbar_toggle_button, Toolbar};
use crate::gui::components::ViewContext;

pub const CONTAINER_SCROLLABLE_ID: &str = "container_scrollable";

pub fn container_post_card_id(post_no: u64) -> Id {
    Id::from(format!("container_post_card_{}", post_no))
}

pub fn container_post_body_card_id(post_no: u64) -> Id {
    Id::from(format!("container_post_body_card_{}", post_no))
}

pub fn container_gallery_post_card_id(post_no: u64) -> Id {
    Id::from(format!("container_gallery_post_card_{}", post_no))
}

pub struct ContainerMergedView;

impl ContainerMergedView {
    pub fn view<'a>(
        container_title: &'a str,
        child_thread_count: usize,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        let palette = ctx.palette;
        let p = *palette;
        let merged_posts = &ctx.tab_state.merged_posts;
        let view_mode = ctx.tab_state.view_mode;
        let search_filter = &ctx.tab_state.search_filter;

        let total_posts = merged_posts.len();
        let total_images = merged_posts.iter().filter(|i| i.post.has_file()).count();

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

        let mut toolbar = Toolbar::new(palette)
            .title(format!("📁 {}", container_title))
            .push_pill(format!("{} threads", child_thread_count))
            .push_pill(format!("{} posts", total_posts))
            .push_pill(format!("{} images", total_images));

        let you_reply_count = ctx
            .tab_state
            .visible_you_reply_indices(&crate::model::tab::TabKind::Container, ctx.filters)
            .len();
        if you_reply_count > 0 {
            let you_replies_btn = toolbar_button(
                format!("↩ {} (You)", you_reply_count),
                palette,
                PostStreamMessage::JumpToNextYouReply,
            );
            toolbar = toolbar.push_left(you_replies_btn);
        }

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

        let toolbar = toolbar
            .push_right(all_btn)
            .push_right(images_btn)
            .push_right(gallery_btn)
            .push_right(selected_btn)
            .search("Filter", search_filter, PostStreamMessage::FilterChanged)
            .refresh(ctx.is_refreshing, PostStreamMessage::Refresh)
            .view();

        let mut replies_map: HashMap<u64, Vec<u64>> = HashMap::new();
        for item in merged_posts {
            for q in item.post.extract_reply_quotes() {
                replies_map.entry(q).or_default().push(item.post.no);
            }
        }

        let body_content: Element<'a, PostStreamMessage> = if view_mode == ThreadViewMode::Gallery {
            let mut cards = Vec::new();
            for (orig_idx, item) in merged_posts.iter().enumerate() {
                if !item.post.has_file() {
                    continue;
                }
                if !ctx.tab_state.is_post_visible_in_tab(
                    &item.post,
                    &item.board_code,
                    ctx.filters,
                ) {
                    continue;
                }
                let card = Self::view_container_gallery_card(item, orig_idx, false, ctx);
                cards.push(card);
            }
            let gallery_grid = row(cards).spacing(12).wrap();
            scrollable(container(gallery_grid).padding(16))
                .id(Id::new(CONTAINER_SCROLLABLE_ID))
                .auto_scroll(true)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(|s| PostStreamMessage::Scrolled(s.viewport))
                .boxed()
        } else {
            let mut post_list = column![].spacing(12).padding(12);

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
                let mut rendered_count = 0usize;
                for (idx, item) in merged_posts.iter().enumerate() {
                    if !ctx.tab_state.is_post_visible_in_tab(
                        &item.post,
                        &item.board_code,
                        ctx.filters,
                    ) {
                        continue;
                    }

                    rendered_count += 1;
                    let card = Self::view_single_container_post(item, idx, &replies_map, false, ctx);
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
            }

            scrollable(post_list)
                .id(Id::new(CONTAINER_SCROLLABLE_ID))
                .auto_scroll(true)
                .on_scroll(|scroll| PostStreamMessage::Scrolled(scroll.viewport))
                .height(Length::Fill)
                .boxed()
        };

        crate::gui::components::page_layout::PageLayout::view(toolbar, body_content, palette)
    }

    pub fn render_screenshot_element<'a>(
        post_nos: &[u64],
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        let p = *ctx.palette;
        let merged_posts = &ctx.tab_state.merged_posts;
        let view_mode = ctx.tab_state.view_mode;

        if view_mode == ThreadViewMode::Gallery {
            let mut cards = Vec::new();
            for (orig_idx, item) in merged_posts.iter().enumerate() {
                if !post_nos.contains(&item.post.no) || !item.post.has_file() {
                    continue;
                }
                cards.push(Self::view_container_gallery_card(item, orig_idx, true, ctx));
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
            let mut replies_map: HashMap<u64, Vec<u64>> = HashMap::new();
            for item in merged_posts {
                for q in item.post.extract_reply_quotes() {
                    replies_map.entry(q).or_default().push(item.post.no);
                }
            }

            let mut post_list = column![].spacing(12).padding(12).width(Length::Fixed(ctx.viewport_width));
            for (idx, item) in merged_posts.iter().enumerate() {
                if !post_nos.contains(&item.post.no) {
                    continue;
                }
                let card = Self::view_single_container_post(item, idx, &replies_map, true, ctx);
                post_list = post_list.push(card);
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

    fn view_single_container_post<'a>(
        item: &'a MergedPostItem,
        idx: usize,
        replies_map: &HashMap<u64, Vec<u64>>,
        for_screenshot: bool,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        let palette = ctx.palette;
        let p = *palette;
        let post = &item.post;
        let is_focused = !for_screenshot && idx == ctx.tab_state.focused_idx;
        let is_matched = !for_screenshot && ctx.highlight_matches.map(|m| m.contains(&idx)).unwrap_or(false);
        let current_path = vec![post.no];

        let source_badge = mouse_area(
            container(
                text(format!("/{}/#{}", item.board_code, item.thread_no))
                    .size(11)
                    .color(p.accent),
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
            }),
        )
        .on_press(PostStreamMessage::OpenThread {
            board_code: item.board_code.clone(),
            thread_no: item.thread_no,
            post_no: post.no,
        })
        .interaction(iced::mouse::Interaction::Pointer);

        let (file_info, media, should_push_down) = build_thread_post_media(
            ctx.with_thumbnail_size(175.0),
            &item.board_code,
            item.thread_no,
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

        let is_root_focused = is_focused && ctx.tab_state.focused_nested_path.is_none();
        let is_selected = !for_screenshot && ctx.tab_state.is_post_selected(post.no);
        let is_you = ctx.tab_state.is_you_post(post.no);
        let quotes_you = ctx.tab_state.quotes_you_post(post);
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

        let mut card = PostCard::new(post, ctx.storage_dir, idx, palette)
            .id(container_post_card_id(post.no))
            .body_id(container_post_body_card_id(post.no))
            .focused(is_root_focused)
            .matched(is_matched)
            .selected(is_selected)
            .is_you(is_you)
            .quotes_you(quotes_you)
            .font_scale(ctx.font_scale)
            .push_leading_header(source_badge)
            .file_info(file_info)
            .media(media, should_push_down)
            .replies_row(reply_buttons)
            .comment(com_element)
            .delete_bar(delete_bar)
            .on_number_click(PostStreamMessage::QuotePost(post.no))
            .on_toggle_you(PostStreamMessage::TogglePostYou(post.no))
            .on_delete_request(PostStreamMessage::OpenDeletePost(post.no))
            .on_press(PostStreamMessage::PostFocused(idx));

        if !for_screenshot {
            card = card.on_toggle_select(PostStreamMessage::ToggleSelectPost(post.no));
        }

        let nested_children = Self::render_nested_replies(&current_path, replies_map, ctx);
        for child in nested_children {
            card = card.push_extra_child(child);
        }

        card.view()
    }

    fn render_nested_replies<'a>(
        current_path: &[u64],
        replies_map: &HashMap<u64, Vec<u64>>,
        ctx: ViewContext<'a, '_>,
    ) -> Vec<Element<'a, PostStreamMessage>> {
        let merged_posts = &ctx.tab_state.merged_posts;
        let find_post = move |no| {
            merged_posts.iter().find(|i| i.post.no == no).map(|item| {
                crate::gui::components::nested_replies::NestedPostInfo {
                    post: &item.post,
                    board_code: &item.board_code,
                    thread_no: item.thread_no,
                    show_board_code: true,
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

    fn view_container_gallery_card<'a>(
        item: &'a MergedPostItem,
        orig_idx: usize,
        for_screenshot: bool,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        let p = *ctx.palette;
        let post = &item.post;
        let p_no = post.no;
        let board_code = &item.board_code;
        let thread_no = item.thread_no;
        let is_focused = !for_screenshot && orig_idx == ctx.tab_state.focused_idx;
        let is_selected = !for_screenshot && ctx.tab_state.is_post_selected(p_no);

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

        let mut card = crate::gui::components::gallery_card::GalleryCard::new(
            post,
            board_code,
            thread_no,
            ctx.storage_dir,
            ctx.palette,
            container_gallery_post_card_id(p_no),
        )
        .font_scale(ctx.font_scale)
        .focused(is_focused)
        .selected(is_selected)
        .source_badge(Some(source_badge.boxed()))
        .on_focus(PostStreamMessage::PostFocused(orig_idx))
        .on_open_media(PostStreamMessage::OpenMediaExternal(p_no))
        .on_right_click(PostStreamMessage::OpenThread {
            board_code: board_code.clone(),
            thread_no,
            post_no: p_no,
        });

        if !for_screenshot {
            card = card.on_toggle_select(PostStreamMessage::ToggleSelectPost(p_no));
        }

        card.view()
    }
}
