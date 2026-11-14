use std::collections::HashMap;

use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, Id, Space};
use iced::{Alignment, Element, Length, Widget};

use crate::gui::components::container_merged_view::{
    container_gallery_post_card_id, container_post_body_card_id, container_post_card_id,
    CONTAINER_SCROLLABLE_ID,
};
use crate::gui::components::post_card::{build_thread_post_media, PostCard};
use crate::gui::components::rich_comment::{render_selectable_comment, QuoteAction};
use crate::gui::components::thread_view::{
    gallery_post_card_id, post_body_card_id, post_card_id, ThreadViewMode, THREAD_SCROLLABLE_ID,
};
use crate::gui::components::toolbar::{
    toolbar_button, toolbar_disabled_button_style, toolbar_toggle_button, Toolbar,
};
use crate::gui::components::{PostStreamMessage, ViewContext};
use crate::gui::media::{calculate_expanded_image_size, calculate_thumbnail_size};
use crate::model::session::{
    compute_virtual_stream_plan, PostStream, StreamIndexData, StreamPostRef,
};
use crate::model::tab::TabKind;

/// Identifies whether `PostStreamView` is rendering a single thread or a merged container stream.
#[derive(Clone, Copy)]
pub enum PostStreamVariant<'a> {
    Thread {
        board_code: &'a str,
        thread_no: u64,
        auto_update: bool,
        auto_update_secs: u64,
        unread_count: usize,
        is_dead: bool,
    },
    Container {
        container_title: &'a str,
        child_thread_count: usize,
    },
}

impl<'a> PostStreamVariant<'a> {
    fn is_container(&self) -> bool {
        matches!(self, Self::Container { .. })
    }

    fn default_board(&self) -> &'a str {
        match self {
            Self::Thread { board_code, .. } => board_code,
            Self::Container { .. } => "",
        }
    }

    fn scroller_id(&self) -> Id {
        if self.is_container() {
            Id::new(CONTAINER_SCROLLABLE_ID)
        } else {
            Id::new(THREAD_SCROLLABLE_ID)
        }
    }

    fn card_id(&self, post_no: u64) -> Id {
        if self.is_container() {
            container_post_card_id(post_no)
        } else {
            post_card_id(post_no)
        }
    }

    fn body_id(&self, post_no: u64) -> Id {
        if self.is_container() {
            container_post_body_card_id(post_no)
        } else {
            post_body_card_id(post_no)
        }
    }

    fn gallery_card_id(&self, post_no: u64) -> Id {
        if self.is_container() {
            container_gallery_post_card_id(post_no)
        } else {
            gallery_post_card_id(post_no)
        }
    }

    fn tab_kind(&self) -> TabKind {
        match self {
            Self::Thread {
                board_code,
                thread_no,
                ..
            } => TabKind::Thread {
                board_code: (*board_code).to_string(),
                thread_no: *thread_no,
                title: String::new(),
                site: "4chan".to_string(),
            },
            Self::Container { .. } => TabKind::Container,
        }
    }
}

/// Unified GUI renderer for both single-thread (`ThreadView`) and merged-container (`ContainerMergedView`) post streams.
pub struct PostStreamView;

impl PostStreamView {
    pub fn view<'a>(
        variant: PostStreamVariant<'a>,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        let palette = ctx.palette;
        let p = *palette;
        let view_mode = ctx.tab_state.view_mode;
        let search_filter = &ctx.tab_state.search_filter;
        let stream = ctx
            .tab_state
            .post_stream_with_board(variant.default_board());

        let total_posts = stream.as_ref().map(|s| s.len()).unwrap_or(0);
        let total_images = stream
            .as_ref()
            .map(|s| s.iter().filter(|i| i.post.has_file()).count())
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

        let mut toolbar = Toolbar::new(palette);
        let mut auto_btn_opt: Option<Element<'a, PostStreamMessage>> = None;

        match variant {
            PostStreamVariant::Thread {
                board_code,
                thread_no,
                auto_update,
                auto_update_secs,
                unread_count,
                is_dead,
            } => {
                let back_btn = toolbar_button(
                    format!("← /{}/", board_code),
                    palette,
                    PostStreamMessage::BackToBoard,
                );
                toolbar = toolbar
                    .push_left(back_btn)
                    .title(format!("Thread #{}", thread_no))
                    .push_pill(format!("{} posts", total_posts))
                    .push_pill(format!("{} images", total_images));

                if is_dead {
                    let dead_badge = container(
                        text("404")
                            .size(11)
                            .wrapping(Wrapping::None)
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
                            .wrapping(Wrapping::None)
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

                let auto_btn = if is_dead {
                    button(
                        text("⏱ Auto: OFF (Dead)")
                            .size(12)
                            .wrapping(Wrapping::None),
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
                auto_btn_opt = Some(auto_btn);
            }
            PostStreamVariant::Container {
                container_title,
                child_thread_count,
            } => {
                toolbar = toolbar
                    .title(format!("📁 {}", container_title))
                    .push_pill(format!("{} threads", child_thread_count))
                    .push_pill(format!("{} posts", total_posts))
                    .push_pill(format!("{} images", total_images));
            }
        }

        let you_reply_count = ctx
            .tab_state
            .visible_you_reply_indices(&variant.tab_kind(), ctx.filters)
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

        toolbar = toolbar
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

        toolbar = toolbar
            .push_right(all_btn)
            .push_right(images_btn)
            .push_right(gallery_btn)
            .push_right(selected_btn)
            .search("Filter", search_filter, PostStreamMessage::FilterChanged)
            .refresh(ctx.is_refreshing, PostStreamMessage::Refresh);

        if let Some(auto_btn) = auto_btn_opt {
            toolbar = toolbar.push_right(auto_btn);
        }

        let toolbar_container = toolbar.view();

        let body_content: Element<'a, PostStreamMessage> = if view_mode == ThreadViewMode::Gallery {
            let mut cards = Vec::new();
            if let Some(ref stream) = stream {
                for item in stream.iter() {
                    if !item.post.has_file() {
                        continue;
                    }
                    if !ctx.tab_state.is_post_visible_in_tab(
                        item.post,
                        item.board_code,
                        ctx.filters,
                    ) {
                        continue;
                    }
                    cards.push(Self::view_gallery_card(variant, item, false, ctx));
                }
            }
            let gallery_grid = row(cards).spacing(12).wrap();
            scrollable(container(gallery_grid).padding(16))
                .id(variant.scroller_id())
                .auto_scroll(true)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(|s| PostStreamMessage::Scrolled(s.viewport))
                .boxed()
        } else {
            let mut post_list = column![].spacing(12).padding(12);

            if let Some(ref stream) = stream {
                let stream_index = ctx.tab_state.stream_index();
                let replies_map = &stream_index.replies_map;
                let mut visible_items: Vec<StreamPostRef<'a>> = Vec::with_capacity(stream.len());
                let mut focused_vis_idx: Option<usize> = None;

                for item in stream.iter() {
                    if !ctx.tab_state.is_post_visible_in_tab(
                        item.post,
                        item.board_code,
                        ctx.filters,
                    ) {
                        continue;
                    }
                    if item.index == ctx.tab_state.focused_idx {
                        focused_vis_idx = Some(visible_items.len());
                    }
                    visible_items.push(item);
                }

                let rendered_count = visible_items.len();
                if rendered_count <= 80 {
                    for item in visible_items {
                        post_list = post_list.push(Self::view_single_post(
                            variant,
                            stream,
                            item,
                            replies_map,
                            &stream_index,
                            false,
                            ctx,
                        ));
                    }
                } else {
                    let est_heights: Vec<f32> = visible_items
                        .iter()
                        .map(|item| {
                            Self::estimate_post_card_height(
                                variant,
                                item,
                                &stream_index,
                                ctx,
                            )
                        })
                        .collect();
                    let vplan = compute_virtual_stream_plan(
                        &est_heights,
                        ctx.tab_state.scroll_y,
                        ctx.viewport_height,
                        focused_vis_idx,
                    );
                    if vplan.top_spacer_px > 0.0 {
                        post_list = post_list.push(
                            Space::new()
                                .width(Length::Fill)
                                .height(Length::Fixed(vplan.top_spacer_px))
                                .boxed(),
                        );
                    }
                    for &item in &visible_items[vplan.first_range] {
                        post_list = post_list.push(Self::view_single_post(
                            variant,
                            stream,
                            item,
                            replies_map,
                            &stream_index,
                            false,
                            ctx,
                        ));
                    }
                    if let Some(second_range) = vplan.second_range {
                        if vplan.middle_spacer_px > 0.0 {
                            post_list = post_list.push(
                                Space::new()
                                    .width(Length::Fill)
                                    .height(Length::Fixed(vplan.middle_spacer_px))
                                    .boxed(),
                            );
                        }
                        for &item in &visible_items[second_range] {
                            post_list = post_list.push(Self::view_single_post(
                                variant,
                                stream,
                                item,
                                replies_map,
                                &stream_index,
                                false,
                                ctx,
                            ));
                        }
                    }
                    if vplan.bottom_spacer_px > 0.0 {
                        post_list = post_list.push(
                            Space::new()
                                .width(Length::Fill)
                                .height(Length::Fixed(vplan.bottom_spacer_px))
                                .boxed(),
                        );
                    }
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
                match variant {
                    PostStreamVariant::Thread { is_dead, .. } => {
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
                    PostStreamVariant::Container {
                        child_thread_count, ..
                    } => {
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
                    }
                }
            }

            scrollable(post_list)
                .id(variant.scroller_id())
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
        variant: PostStreamVariant<'a>,
        post_nos: &[u64],
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        let p = *ctx.palette;
        let view_mode = ctx.tab_state.view_mode;
        let stream = ctx
            .tab_state
            .post_stream_with_board(variant.default_board());

        if view_mode == ThreadViewMode::Gallery {
            let mut cards = Vec::new();
            if let Some(ref stream) = stream {
                for item in stream.iter() {
                    if !post_nos.contains(&item.post.no) || !item.post.has_file() {
                        continue;
                    }
                    cards.push(Self::view_gallery_card(variant, item, true, ctx));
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
            let mut post_list = column![]
                .spacing(12)
                .padding(12)
                .width(Length::Fixed(ctx.viewport_width));
            if let Some(ref stream) = stream {
                let stream_index = ctx.tab_state.stream_index();
                let replies_map = &stream_index.replies_map;
                for item in stream.iter() {
                    if !post_nos.contains(&item.post.no) {
                        continue;
                    }
                    post_list = post_list.push(Self::view_single_post(
                        variant,
                        stream,
                        item,
                        replies_map,
                        &stream_index,
                        true,
                        ctx,
                    ));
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

    fn estimate_post_card_height(
        variant: PostStreamVariant<'_>,
        item: &StreamPostRef<'_>,
        stream_index: &StreamIndexData,
        ctx: ViewContext<'_, '_>,
    ) -> f32 {
        let scale = ctx.font_scale.clamp(0.5, 3.0);
        let post = item.post;
        let mut header_h = 24.0 * scale + 18.0; // header row + card vertical padding/border
        let mut media_h = 0.0f32;
        let mut media_w = 0.0f32;
        let mut should_push_down = false;

        let available_w = (ctx.viewport_width - 48.0).max(200.0);
        let available_h = (ctx.viewport_height - 140.0).max(200.0);

        if post.has_file() {
            header_h += 18.0; // file_info row
            let is_expanded = ctx
                .tab_state
                .expanded_media
                .iter()
                .any(|p| p.len() == 1 && p[0] == post.no);
            if is_expanded && !post.is_video() {
                let (w_len, h_len) =
                    calculate_expanded_image_size(post.w, post.h, available_w, available_h);
                if let Length::Fixed(w) = w_len {
                    media_w = w;
                }
                if let Length::Fixed(h) = h_len {
                    media_h = h;
                }
                should_push_down =
                    media_w > available_w * 0.55 || (available_w - media_w - 8.0) < 300.0;
            } else {
                let thumb_size = if variant.is_container() { 175.0 } else { 200.0 };
                let (w_len, h_len) = calculate_thumbnail_size(
                    post.tn_w, post.tn_h, post.w, post.h, thumb_size,
                );
                if let Length::Fixed(w) = w_len {
                    media_w = w;
                }
                if let Length::Fixed(h) = h_len {
                    media_h = h;
                }
                if post.is_video() {
                    media_h += 24.0;
                }
            }
        }

        let text_area_w = if post.has_file() && !should_push_down {
            (available_w - media_w - 16.0).max(200.0)
        } else {
            available_w
        };
        let char_w = (7.2 * scale).max(4.0);
        let chars_per_line = (text_area_w / char_w).max(20.0);
        let line_h = (13.0 * scale).round() * 1.35;

        let mut right_col_h = 0.0f32;
        if post.sub.as_ref().is_some_and(|s| !s.is_empty()) {
            right_col_h += 22.0 * scale;
        }
        if let Some(replies) = stream_index.replies_map.get(&post.no)
            && !replies.is_empty()
        {
            let rows = ((replies.len() as f32 * 78.0) / text_area_w).ceil().max(1.0);
            right_col_h += rows * 22.0 * scale + 4.0;
        }
        if let Some(clean) = stream_index.clean_comments.get(&post.no)
            && !clean.is_empty()
        {
            let mut total_lines = 0usize;
            for line in clean.lines() {
                let l_chars = line.len();
                if l_chars == 0 {
                    total_lines += 1;
                } else {
                    total_lines += ((l_chars as f32) / chars_per_line).ceil() as usize;
                }
            }
            right_col_h += (total_lines.max(1) as f32) * line_h + 4.0;
        }

        let body_h = if post.has_file() {
            if should_push_down {
                media_h + 6.0 + right_col_h
            } else {
                media_h.max(right_col_h)
            }
        } else {
            right_col_h
        };

        let nested_count = ctx
            .tab_state
            .nested_quotes
            .iter()
            .filter(|(p, _)| p.first() == Some(&post.no))
            .count();
        let nested_h = (nested_count as f32) * 115.0 * scale;

        (header_h + body_h + nested_h).max(48.0)
    }

    fn view_single_post<'a>(
        variant: PostStreamVariant<'a>,
        stream: &PostStream<'a>,
        item: StreamPostRef<'a>,
        replies_map: &HashMap<u64, Vec<u64>>,
        stream_index: &StreamIndexData,
        for_screenshot: bool,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        let palette = ctx.palette;
        let p = *palette;
        let post = item.post;
        let idx = item.index;
        let board_code = item.board_code;
        let thread_no = item.thread_no;
        let current_path = vec![post.no];
        let is_focused = !for_screenshot && idx == ctx.tab_state.focused_idx;
        let is_matched = !for_screenshot
            && ctx
                .highlight_matches
                .map(|m| m.contains(&idx))
                .unwrap_or(false);

        let thumb_size = if variant.is_container() { 175.0 } else { 200.0 };
        let (file_info_element, media_element, should_push_down) = build_thread_post_media(
            ctx.with_thumbnail_size(thumb_size),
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
            variant.is_container(),
            stream,
            &current_path,
            replies_map,
            stream_index,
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
            .id(variant.card_id(post.no))
            .body_id(variant.body_id(post.no))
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

        if variant.is_container() {
            let source_badge = mouse_area(
                container(
                    text(format!("/{}/#{}", board_code, thread_no))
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
                board_code: board_code.to_string(),
                thread_no,
                post_no: post.no,
            })
            .interaction(iced::mouse::Interaction::Pointer);
            post_card = post_card.push_leading_header(source_badge);
        }

        if !for_screenshot {
            post_card = post_card.on_toggle_select(PostStreamMessage::ToggleSelectPost(post.no));
        }

        for nested_el in nested_elements {
            post_card = post_card.push_extra_child(nested_el);
        }

        post_card.view()
    }

    fn render_nested_replies<'a>(
        is_container: bool,
        stream: &PostStream<'a>,
        current_path: &[u64],
        replies_map: &HashMap<u64, Vec<u64>>,
        stream_index: &StreamIndexData,
        ctx: ViewContext<'a, '_>,
    ) -> Vec<Element<'a, PostStreamMessage>> {
        let stream_copy = *stream;
        let find_post = move |no| {
            stream_index
                .post_index_by_no
                .get(&no)
                .and_then(|&idx| stream_copy.get(idx))
                .or_else(|| stream_copy.find_by_no(no))
                .map(|item| crate::gui::components::nested_replies::NestedPostInfo {
                    post: item.post,
                    board_code: item.board_code,
                    thread_no: item.thread_no,
                    show_board_code: is_container,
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
        variant: PostStreamVariant<'a>,
        item: StreamPostRef<'a>,
        for_screenshot: bool,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, PostStreamMessage> {
        let p = *ctx.palette;
        let post = item.post;
        let p_no = post.no;
        let orig_idx = item.index;
        let board_code = item.board_code;
        let thread_no = item.thread_no;
        let is_focused = !for_screenshot && orig_idx == ctx.tab_state.focused_idx;
        let is_selected = !for_screenshot && ctx.tab_state.is_post_selected(p_no);

        let right_click_msg = if variant.is_container() {
            PostStreamMessage::OpenThread {
                board_code: board_code.to_string(),
                thread_no,
                post_no: p_no,
            }
        } else {
            PostStreamMessage::SelectPostAndSwitchView {
                post_no: p_no,
                mode: ThreadViewMode::All,
            }
        };

        let mut card = crate::gui::components::gallery_card::GalleryCard::new(
            post,
            board_code,
            thread_no,
            ctx.storage_dir,
            ctx.palette,
            variant.gallery_card_id(p_no),
        )
        .font_scale(ctx.font_scale)
        .focused(is_focused)
        .selected(is_selected)
        .on_focus(PostStreamMessage::PostFocused(orig_idx))
        .on_open_media(PostStreamMessage::OpenMediaExternal(p_no))
        .on_right_click(right_click_msg);

        if variant.is_container() {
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
            card = card.source_badge(Some(source_badge.boxed()));
        }

        if !for_screenshot {
            card = card.on_toggle_select(PostStreamMessage::ToggleSelectPost(p_no));
        }

        card.view()
    }
}
