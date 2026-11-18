use std::collections::HashMap;
use std::sync::Arc;

use bough_core::{VIRTUAL_STREAM_THRESHOLD, is_within_geometry_lookahead};
use bough_iced::{
    BOTTOM_SPACER_KEY, KeyedVirtualColumn, MIDDLE_SPACER_KEY, PLACEHOLDER_KEY, PageLayout,
    TOP_SPACER_KEY, Toolbar, toolbar_button, toolbar_disabled_button_style, toolbar_toggle_button,
};
use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, Id, Space};
use iced::{Alignment, Element, Length, Widget};

use crate::gui::components::container_merged_view::{
    container_gallery_post_card_id, container_post_body_card_id, container_post_card_id,
    CONTAINER_SCROLLABLE_ID,
};
use crate::gui::components::post_card::{
    build_thread_post_media_with_zoom, compute_stream_post_card_geometry,
    resolve_post_card_width_with_mode, stream_item_cache_key, HeaderItemSpec, PostCard,
    PostCardWidthSpec, PostMediaLayoutConfig,
};
use crate::gui::components::rich_comment::{render_selectable_comment, QuoteAction};
use crate::gui::components::thread_view::{
    gallery_post_card_id, post_body_card_id, post_card_id, ThreadViewMode, THREAD_SCROLLABLE_ID,
};
use crate::gui::components::{PostStreamMessage, ViewContext};
use crate::model::session::{PostStream, StreamIndexData, StreamPostRef};
use crate::model::settings::PostCardWidthMode;
use crate::model::tab::{ChanRoute, TabKind};

const THREAD_PLACEHOLDER_KEY: u64 = PLACEHOLDER_KEY - 1;
const CONTAINER_PLACEHOLDER_KEY: u64 = PLACEHOLDER_KEY - 2;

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
            } => TabKind::View(ChanRoute::Thread {
                board_code: (*board_code).to_string(),
                thread_no: *thread_no,
                title: String::new(),
                site: "4chan".to_string(),
            }),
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

        let stream_index = ctx.tab_state.stream_index();
        let total_posts = stream.as_ref().map(|s| s.len()).unwrap_or(0);
        let total_images = stream_index.total_images;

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
            .search_for_tab(ctx.tab_id, "Filter", search_filter, PostStreamMessage::FilterChanged)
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
            let prev_scroll_y = ctx.tab_state.scroll_y;
            let prev_vp_h = ctx.tab_state.viewport_height;
            let prev_vp_w = ctx.tab_state.viewport_width;
            let has_suppressed_clamp = ctx.tab_state.suppress_next_scroll_focus_clamp;
            let has_realign = ctx.tab_state.pending_scroll_realign.is_some();
            scrollable(container(gallery_grid).padding(16))
                .id(variant.scroller_id())
                .auto_scroll(true)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(move |s| {
                    let vp = s.viewport;
                    let new_y = vp.absolute_offset().y;
                    if s.origin.is_none()
                        || has_suppressed_clamp
                        || has_realign
                        || (prev_scroll_y - new_y).abs() >= 0.5
                        || (prev_vp_h - vp.bounds.height).abs() >= 0.5
                        || (prev_vp_w - vp.bounds.width).abs() >= 0.5
                    {
                        Some(PostStreamMessage::Scrolled(vp))
                    } else {
                        None
                    }
                })
                .boxed()
        } else {
            let vstream = ctx
                .tab_state
                .post_virtual_stream(ctx.viewport_width, ctx.viewport_height);
            let geometry_key = ctx.tab_state.layout_geometry_key_with_card_width(
                ctx.viewport_width,
                ctx.viewport_height,
                variant.is_container(),
                ctx.font_scale,
                ctx.post_card_width_mode,
                ctx.post_card_max_width,
            );
            if let Ok(mut guard) = ctx.tab_state.measured_layout_cache.write() {
                guard.ensure_key(geometry_key);
            }
            let mut post_list = KeyedVirtualColumn::new(
                Arc::clone(&ctx.tab_state.measured_layout_cache),
                geometry_key,
            )
            .spacing(12.0)
            .padding(12.0);

            if let Some(ref stream) = stream {
                let replies_map = &stream_index.replies_map;
                let vis = ctx
                    .tab_state
                    .stream_visibility(variant.default_board(), ctx.filters);
                let mut visible_items: Vec<StreamPostRef<'a>> =
                    Vec::with_capacity(vis.visible_indices.len());
                for &idx in &vis.visible_indices {
                    if let Some(item) = stream.get(idx) {
                        visible_items.push(item);
                    }
                }
                let focused_vis_idx = vis
                    .visible_indices
                    .binary_search(&vstream.focused_idx)
                    .ok();

                let rendered_count = visible_items.len();
                if rendered_count <= VIRTUAL_STREAM_THRESHOLD {
                    for item in visible_items {
                        let (card_el, _) = Self::view_single_post(
                            variant,
                            stream,
                            item,
                            replies_map,
                            &stream_index,
                            false,
                            ctx,
                        );
                        let key =
                            stream_item_cache_key(variant.is_container(), item.board_code, item.post.no);
                        post_list.push(key, card_el);
                    }
                } else {
                    let mut is_exact_flags = vec![false; rendered_count];
                    let mut est_heights = vec![0.0f32; rendered_count];
                    let mut missing_items: Vec<(usize, u64, bool)> = Vec::new();

                    // Snapshot cached card & estimated heights in a single short read lock
                    if let Ok(guard) = ctx.tab_state.measured_layout_cache.read()
                        && guard.geometry_key == geometry_key
                    {
                        for (vis_i, item) in visible_items.iter().enumerate() {
                            let key = stream_item_cache_key(
                                variant.is_container(),
                                item.board_code,
                                item.post.no,
                            );
                            if let Some(&exact_h) = guard.card_heights.get(&key) {
                                is_exact_flags[vis_i] = true;
                                est_heights[vis_i] = exact_h;
                                continue;
                            }
                            let near = is_within_geometry_lookahead(
                                vis_i,
                                rendered_count,
                                focused_vis_idx,
                                vstream.scroll_y,
                                vstream.content_height,
                            );
                            if !near && let Some(&approx_h) = guard.estimated_heights.get(&key) {
                                est_heights[vis_i] = approx_h;
                                continue;
                            }
                            missing_items.push((vis_i, key, near));
                        }
                    } else {
                        for (vis_i, item) in visible_items.iter().enumerate() {
                            let key = stream_item_cache_key(
                                variant.is_container(),
                                item.board_code,
                                item.post.no,
                            );
                            let near = is_within_geometry_lookahead(
                                vis_i,
                                rendered_count,
                                focused_vis_idx,
                                vstream.scroll_y,
                                vstream.content_height,
                            );
                            missing_items.push((vis_i, key, near));
                        }
                    }

                    let mut newly_measured: Vec<(u64, f32, f32, bool)> =
                        Vec::with_capacity(missing_items.len());
                    for (vis_i, key, near) in missing_items {
                        let item = &visible_items[vis_i];
                        let is_matched = ctx
                            .highlight_matches
                            .map(|m| m.contains(&item.index))
                            .unwrap_or(false);
                        let (w, h) = compute_stream_post_card_geometry(
                            &ctx.tab_state.inner,
                            item,
                            variant.is_container(),
                            &stream_index,
                            ctx.font_scale,
                            ctx.viewport_width,
                            ctx.viewport_height,
                            ctx.post_card_width_mode,
                            ctx.post_card_max_width,
                            is_matched,
                            near,
                        );
                        is_exact_flags[vis_i] = near;
                        newly_measured.push((key, w, h, near));
                        est_heights[vis_i] = h;
                    }

                    let mut vplan = vstream.plan(&est_heights, focused_vis_idx);

                    // Ensure every card inside the chosen mounted slices has an exact pre-layout height
                    let mut heights_refined = false;
                    for range in [Some(vplan.first_range.clone()), vplan.second_range.clone()]
                        .into_iter()
                        .flatten()
                    {
                        for vis_i in range {
                            if is_exact_flags[vis_i] {
                                continue;
                            }
                            let item = &visible_items[vis_i];
                            let key = stream_item_cache_key(
                                variant.is_container(),
                                item.board_code,
                                item.post.no,
                            );
                            let is_matched = ctx
                                .highlight_matches
                                .map(|m| m.contains(&item.index))
                                .unwrap_or(false);
                            let (exact_w, exact_h) = compute_stream_post_card_geometry(
                                &ctx.tab_state.inner,
                                item,
                                variant.is_container(),
                                &stream_index,
                                ctx.font_scale,
                                ctx.viewport_width,
                                ctx.viewport_height,
                                ctx.post_card_width_mode,
                                ctx.post_card_max_width,
                                is_matched,
                                true,
                            );
                            is_exact_flags[vis_i] = true;
                            newly_measured.push((key, exact_w, exact_h, true));
                            if (est_heights[vis_i] - exact_h).abs() >= 0.5 {
                                est_heights[vis_i] = exact_h;
                                heights_refined = true;
                            }
                        }
                    }
                    if heights_refined {
                        vplan = vstream.plan(&est_heights, focused_vis_idx);
                    }

                    if !newly_measured.is_empty()
                        && let Ok(mut guard) = ctx.tab_state.measured_layout_cache.write()
                    {
                        guard.ensure_key(geometry_key);
                        for (key, w, h, exact) in newly_measured {
                            if exact {
                                guard.card_heights.insert(key, h);
                                guard.card_widths.insert(key, w);
                            } else {
                                guard.estimated_heights.insert(key, h);
                            }
                        }
                    }

                    if vplan.top_spacer_px > 0.0 {
                        post_list.push(
                            TOP_SPACER_KEY,
                            Space::new()
                                .width(Length::Fill)
                                .height(Length::Fixed(vplan.top_spacer_px))
                                .boxed(),
                        );
                    }
                    for &item in &visible_items[vplan.first_range] {
                        let (card_el, _) = Self::view_single_post(
                            variant,
                            stream,
                            item,
                            replies_map,
                            &stream_index,
                            false,
                            ctx,
                        );
                        let key =
                            stream_item_cache_key(variant.is_container(), item.board_code, item.post.no);
                        post_list.push(key, card_el);
                    }
                    if let Some(second_range) = vplan.second_range {
                        if vplan.middle_spacer_px > 0.0 {
                            post_list.push(
                                MIDDLE_SPACER_KEY,
                                Space::new()
                                    .width(Length::Fill)
                                    .height(Length::Fixed(vplan.middle_spacer_px))
                                    .boxed(),
                            );
                        }
                        for &item in &visible_items[second_range] {
                            let (card_el, _) = Self::view_single_post(
                                variant,
                                stream,
                                item,
                                replies_map,
                                &stream_index,
                                false,
                                ctx,
                            );
                            let key = stream_item_cache_key(
                                variant.is_container(),
                                item.board_code,
                                item.post.no,
                            );
                            post_list.push(key, card_el);
                        }
                    }
                    if vplan.bottom_spacer_px > 0.0 {
                        post_list.push(
                            BOTTOM_SPACER_KEY,
                            Space::new()
                                .width(Length::Fill)
                                .height(Length::Fixed(vplan.bottom_spacer_px))
                                .boxed(),
                        );
                    }
                }

                if rendered_count == 0 && view_mode == ThreadViewMode::SelectedOnly {
                    post_list.push(
                        PLACEHOLDER_KEY,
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
                        post_list.push(
                            THREAD_PLACEHOLDER_KEY,
                            container(empty_msg)
                                .padding(32)
                                .center_x(Length::Fill)
                                .boxed(),
                        );
                    }
                    PostStreamVariant::Container {
                        child_thread_count, ..
                    } => {
                        post_list.push(
                            CONTAINER_PLACEHOLDER_KEY,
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

            let prev_scroll_y = vstream.scroll_y;
            let prev_vp_h = vstream.viewport_height;
            let prev_vp_w = vstream.viewport_width;
            let prev_content_h = vstream.content_height;
            let has_suppressed_clamp = vstream.suppress_next_scroll_focus_clamp;
            let has_realign = ctx.tab_state.pending_scroll_realign.is_some();
            scrollable(post_list.into_element())
                .id(variant.scroller_id())
                .auto_scroll(true)
                .on_scroll(move |scroll| {
                    let vp = scroll.viewport;
                    let new_y = vp.absolute_offset().y;
                    if scroll.origin.is_none()
                        || has_suppressed_clamp
                        || has_realign
                        || (prev_scroll_y - new_y).abs() >= 0.5
                        || (prev_content_h - vp.content.height).abs() >= 1.0
                        || (prev_vp_h - vp.bounds.height).abs() >= 0.5
                        || (prev_vp_w - vp.bounds.width).abs() >= 0.5
                    {
                        Some(PostStreamMessage::Scrolled(vp))
                    } else {
                        None
                    }
                })
                .height(Length::Fill)
                .boxed()
        };

        PageLayout::view(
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
            let mut max_card_outer_w = 0.0_f32;
            let mut post_cards = Vec::new();
            if let Some(ref stream) = stream {
                let stream_index = ctx.tab_state.stream_index();
                let replies_map = &stream_index.replies_map;
                for item in stream.iter() {
                    if !post_nos.contains(&item.post.no) {
                        continue;
                    }
                    let (card_el, card_w) = Self::view_single_post(
                        variant,
                        stream,
                        item,
                        replies_map,
                        &stream_index,
                        true,
                        ctx,
                    );
                    max_card_outer_w = max_card_outer_w.max(card_w);
                    post_cards.push(card_el);
                }
            }
            let root_w = if ctx.post_card_width_mode == PostCardWidthMode::Expand
                || max_card_outer_w <= 0.0
            {
                Length::Fixed(ctx.viewport_width)
            } else {
                Length::Fixed((max_card_outer_w + 24.0).min(ctx.viewport_width).max(224.0))
            };
            let post_list = column(post_cards)
                .spacing(12)
                .padding(12)
                .width(root_w);
            container(post_list)
                .width(root_w)
                .style(move |_theme| iced::widget::container::Style {
                    background: Some(p.bg_base.into()),
                    ..Default::default()
                })
                .boxed()
        }
    }

    fn view_single_post<'a>(
        variant: PostStreamVariant<'a>,
        stream: &PostStream<'a>,
        item: StreamPostRef<'a>,
        replies_map: &HashMap<u64, Vec<u64>>,
        stream_index: &StreamIndexData,
        for_screenshot: bool,
        ctx: ViewContext<'a, '_>,
    ) -> (Element<'a, PostStreamMessage>, f32) {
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
        let avail_stream_w = (ctx.viewport_width - 24.0).max(200.0);
        let max_card_outer_w = ctx.effective_max_card_width(avail_stream_w);
        let max_card_inner_w = (max_card_outer_w - 16.0)
            .min(ctx.viewport_width - 40.0)
            .max(160.0);
        let max_exp_h = (ctx.viewport_height - 140.0).max(200.0);
        let media_mode = ctx.tab_state.media_expansion_mode_at_path(&current_path);
        let (file_info_element, media_element, should_push_down, _) =
            build_thread_post_media_with_zoom(
                ctx.with_thumbnail_size(thumb_size),
                board_code,
                thread_no,
                post,
                &current_path,
                media_mode,
                (!for_screenshot)
                    .then(|| PostStreamMessage::ToggleExpandMedia(current_path.clone())),
                (!for_screenshot)
                    .then(|| PostStreamMessage::ToggleZoomMedia(current_path.clone())),
                (!for_screenshot).then_some(PostStreamMessage::OpenMediaExternal(post.no)),
                PostMediaLayoutConfig {
                    max_inner_width: max_card_inner_w,
                    max_expanded_height: max_exp_h,
                    col_gap: 12.0,
                    extra_min_text_width: 0.0,
                },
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

        let (nested_elements, nested_max_row_w) = Self::render_nested_replies(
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
        let avail_stream_w = (ctx.viewport_width - 24.0).max(200.0);
        let (card_width_len, card_outer_w) = match ctx.post_card_width_mode {
            PostCardWidthMode::Expand => (Length::Fill, avail_stream_w),
            PostCardWidthMode::Fixed => {
                if ctx.post_card_max_width > 0.0 {
                    let w = ctx.effective_max_card_width(avail_stream_w);
                    (Length::Fixed(w), w)
                } else {
                    (Length::Fill, avail_stream_w)
                }
            }
            PostCardWidthMode::Tight => {
                let cache_key =
                    stream_item_cache_key(variant.is_container(), board_code, post.no);
                let cached_w = if !for_screenshot
                    && nested_max_row_w <= 0.0
                    && let Ok(guard) = ctx.tab_state.measured_layout_cache.read()
                {
                    guard.card_widths.get(&cache_key).copied()
                } else {
                    None
                };
                let tight_w = if let Some(w) = cached_w {
                    w
                } else {
                    let is_expanded_media = media_mode.is_expanded();
                    let source_label = if variant.is_container() {
                        Some(format!("/{}/#{}", board_code, thread_no))
                    } else {
                        None
                    };
                    let mut leading_items = Vec::new();
                    if let Some(ref lbl) = source_label {
                        leading_items.push(HeaderItemSpec {
                            label: lbl,
                            font_size: 11.0,
                            horizontal_padding: 8.0,
                        });
                    }
                    let (_, w) = resolve_post_card_width_with_mode(
                        ctx,
                        avail_stream_w,
                        &PostCardWidthSpec {
                            post,
                            font_scale: ctx.font_scale,
                            is_compact: false,
                            horizontal_padding: 16.0,
                            max_outer_width: ctx.effective_max_card_width(avail_stream_w),
                            max_stream_width: avail_stream_w,
                            max_expanded_height: (ctx.viewport_height - 140.0).max(200.0),
                            max_thumb_box: thumb_size,
                            is_expanded_media,
                            show_file_info: true,
                            replies_count: replies_to_this.len(),
                            clean_comment: stream_index
                                .clean_comments
                                .get(&post.no)
                                .map(String::as_str),
                            number_prefix: "#",
                            has_number_button: true,
                            has_select_button: !for_screenshot,
                            has_delete_button: true,
                            is_you,
                            quotes_you,
                            is_matched,
                            show_op_badge: true,
                            show_sticky_badge: true,
                            show_deleted_badge: true,
                            leading_header_items: &leading_items,
                            trailing_header_items: &[],
                            right_header_items: &[],
                            min_inner_width: nested_max_row_w,
                            body_footer_min_width: 0.0,
                        },
                        media_mode,
                    );
                    if !for_screenshot
                        && nested_max_row_w <= 0.0
                        && let Ok(mut guard) = ctx.tab_state.measured_layout_cache.write()
                    {
                        guard.card_widths.insert(cache_key, w);
                    }
                    w
                };
                (Length::Fixed(tight_w), tight_w)
            }
        };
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

        let mut post_card = PostCard::new(post, idx, palette)
            .flag_from_ctx(ctx)
            .id(variant.card_id(post.no))
            .body_id(variant.body_id(post.no))
            .card_width(card_width_len)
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
            .on_number_click(PostStreamMessage::QuotePostInThread {
                board_code: board_code.to_string(),
                thread_no,
                post_no: post.no,
            })
            .on_toggle_you(PostStreamMessage::TogglePostYou(post.no))
            .on_delete_request(PostStreamMessage::OpenDeletePost(post.no))
            .on_press(PostStreamMessage::PostFocused(idx));

        if variant.is_container() {
            let source_badge = mouse_area(
                container(
                    text(format!("/{}/#{}", board_code, thread_no))
                        .size(11)
                        .wrapping(Wrapping::None)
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

        (post_card.view(), card_outer_w)
    }

    fn render_nested_replies<'a>(
        is_container: bool,
        stream: &PostStream<'a>,
        current_path: &[u64],
        replies_map: &HashMap<u64, Vec<u64>>,
        stream_index: &StreamIndexData,
        ctx: ViewContext<'a, '_>,
    ) -> (Vec<Element<'a, PostStreamMessage>>, f32) {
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

        crate::gui::components::nested_replies::render_nested_replies_with_width(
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
            ctx,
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
