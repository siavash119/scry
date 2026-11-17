use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use iced::advanced::widget::text::Ellipsis;
use iced::widget::text::Wrapping;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, Id, Space};
use iced::{Alignment, Element, Length, Widget};

use crate::gui::components::container_merged_view::{
    container_gallery_post_card_id, container_post_body_card_id, container_post_card_id,
    CONTAINER_SCROLLABLE_ID,
};
use crate::gui::components::post_card::{
    build_thread_post_media_configured, compute_fitted_expanded_image_dims,
    estimate_post_card_height as estimate_card_height, resolve_post_card_width,
    should_push_down_expanded_media, HeaderItemSpec, MeasuredPostLayoutCache, PostCard,
    PostCardWidthSpec, PostMediaLayoutConfig,
};
use crate::gui::components::rich_comment::{
    measure_exact_text_height, render_selectable_comment, QuoteAction,
};
use crate::gui::components::thread_view::{
    gallery_post_card_id, post_body_card_id, post_card_id, ThreadViewMode, THREAD_SCROLLABLE_ID,
};
use bough_iced::{
    PageLayout, Toolbar, toolbar_button, toolbar_disabled_button_style, toolbar_toggle_button,
};
use crate::gui::components::{PostStreamMessage, ViewContext};
use crate::model::session::{
    compute_virtual_stream_plan, PostStream, StreamIndexData, StreamPostRef,
};
use crate::model::settings::PostCardWidthMode;
use crate::model::tab::{ChanRoute, TabKind};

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
            scrollable(container(gallery_grid).padding(16))
                .id(variant.scroller_id())
                .auto_scroll(true)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(move |s| {
                    let vp = s.viewport;
                    let new_y = vp.absolute_offset().y;
                    if s.origin.is_none()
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
            let geometry_key = ctx.tab_state.layout_geometry_key_with_card_width(
                ctx.viewport_width,
                ctx.viewport_height,
                variant.is_container(),
                ctx.font_scale,
                ctx.post_card_width_mode,
                ctx.post_card_max_width,
            );
            if let Ok(mut guard) = ctx.tab_state.measured_layout_cache.write()
                && guard.geometry_key != geometry_key
            {
                guard.geometry_key = geometry_key;
                guard.card_heights.clear();
                guard.card_widths.clear();
                guard.card_y_offsets.clear();
            }
            let mut post_list = KeyedPostColumn::new(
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
                    .binary_search(&ctx.tab_state.focused_idx)
                    .ok();

                let rendered_count = visible_items.len();
                if rendered_count <= 80 {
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
                        post_list.push(item.post.no, card_el);
                    }
                } else {
                    Self::premeasure_window_post_heights(
                        variant,
                        &visible_items,
                        focused_vis_idx,
                        &stream_index,
                        geometry_key,
                        ctx,
                    );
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
                    let effective_scroll_y = if ctx.tab_state.content_height > 0.0
                        && ctx.tab_state.scroll_y + ctx.viewport_height + 60.0
                            >= ctx.tab_state.content_height
                    {
                        f32::MAX
                    } else {
                        ctx.tab_state.scroll_y
                    };
                    let vplan = compute_virtual_stream_plan(
                        &est_heights,
                        effective_scroll_y,
                        ctx.viewport_height,
                        focused_vis_idx,
                    );
                    // Pre-measure any post cards inside the chosen virtualized ranges that haven't
                    // been measured yet, then recompute `vplan` if any height changed so spacer
                    // heights are 100% exact before layout!
                    let mut heights_refined = false;
                    let mut est_heights = est_heights;
                    for range in [Some(vplan.first_range.clone()), vplan.second_range.clone()]
                        .into_iter()
                        .flatten()
                    {
                        for vis_i in range {
                            let item = &visible_items[vis_i];
                            let exact_h = Self::measure_or_get_cached_post_height(
                                variant,
                                item,
                                &stream_index,
                                geometry_key,
                                ctx,
                            );
                            if (est_heights[vis_i] - exact_h).abs() >= 0.5 {
                                est_heights[vis_i] = exact_h;
                                heights_refined = true;
                            }
                        }
                    }
                    let vplan = if heights_refined {
                        compute_virtual_stream_plan(
                            &est_heights,
                            effective_scroll_y,
                            ctx.viewport_height,
                            focused_vis_idx,
                        )
                    } else {
                        vplan
                    };
                    if vplan.top_spacer_px > 0.0 {
                        post_list.push(
                            u64::MAX - 1,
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
                        post_list.push(item.post.no, card_el);
                    }
                    if let Some(second_range) = vplan.second_range {
                        if vplan.middle_spacer_px > 0.0 {
                            post_list.push(
                                u64::MAX - 2,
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
                            post_list.push(item.post.no, card_el);
                        }
                    }
                    if vplan.bottom_spacer_px > 0.0 {
                        post_list.push(
                            u64::MAX - 3,
                            Space::new()
                                .width(Length::Fill)
                                .height(Length::Fixed(vplan.bottom_spacer_px))
                                .boxed(),
                        );
                    }
                }

                if rendered_count == 0 && view_mode == ThreadViewMode::SelectedOnly {
                    post_list.push(
                        u64::MAX - 4,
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
                            u64::MAX - 5,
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
                            u64::MAX - 6,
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

            let prev_scroll_y = ctx.tab_state.scroll_y;
            let prev_vp_h = ctx.tab_state.viewport_height;
            let prev_vp_w = ctx.tab_state.viewport_width;
            scrollable(post_list.into_element())
                .id(variant.scroller_id())
                .auto_scroll(true)
                .on_scroll(move |scroll| {
                    let vp = scroll.viewport;
                    let new_y = vp.absolute_offset().y;
                    if scroll.origin.is_none()
                        || (prev_scroll_y - new_y).abs() >= 0.5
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

    fn estimate_post_card_height(
        variant: PostStreamVariant<'_>,
        item: &StreamPostRef<'_>,
        stream_index: &StreamIndexData,
        ctx: ViewContext<'_, '_>,
    ) -> f32 {
        estimate_card_height(
            &ctx.tab_state.inner,
            &ctx.tab_state.measured_layout_cache,
            item,
            variant.is_container(),
            stream_index,
            ctx.font_scale,
            ctx.viewport_width,
            ctx.viewport_height,
            ctx.post_card_width_mode,
            ctx.post_card_max_width,
        )
    }

    fn premeasure_window_post_heights(
        variant: PostStreamVariant<'_>,
        visible_items: &[StreamPostRef<'_>],
        focused_vis_idx: Option<usize>,
        stream_index: &StreamIndexData,
        geometry_key: (u32, u32, bool, u64),
        ctx: ViewContext<'_, '_>,
    ) {
        let total = visible_items.len();
        if total == 0 {
            return;
        }
        // Reset measured cache if geometry key changed (e.g. viewport width or font scale changed)
        if let Ok(mut guard) = ctx.tab_state.measured_layout_cache.write()
            && guard.geometry_key != geometry_key
        {
            guard.geometry_key = geometry_key;
            guard.card_heights.clear();
            guard.card_widths.clear();
            guard.card_y_offsets.clear();
            guard.total_content_height = 0.0;
        }

        let focus_center = focused_vis_idx.unwrap_or(0).min(total - 1);
        let focus_range = focus_center.saturating_sub(40)..(focus_center + 40).min(total);
        let scroll_center = if ctx.tab_state.content_height > 0.0 {
            let max_scroll = (ctx.tab_state.content_height - ctx.viewport_height).max(1.0);
            let ratio = (ctx.tab_state.scroll_y / max_scroll).clamp(0.0, 1.0);
            ((total as f32 * ratio) as usize).min(total - 1)
        } else {
            focus_center
        };
        let scroll_range = scroll_center.saturating_sub(40)..(scroll_center + 40).min(total);
        let tail_range = total.saturating_sub(48)..total;

        for range in [focus_range, scroll_range, tail_range] {
            for item in &visible_items[range] {
                let _ = Self::measure_or_get_cached_post_height(
                    variant,
                    item,
                    stream_index,
                    geometry_key,
                    ctx,
                );
            }
        }
    }

    fn measure_or_get_cached_post_height(
        variant: PostStreamVariant<'_>,
        item: &StreamPostRef<'_>,
        stream_index: &StreamIndexData,
        geometry_key: (u32, u32, bool, u64),
        ctx: ViewContext<'_, '_>,
    ) -> f32 {
        let post_no = item.post.no;
        if let Ok(guard) = ctx.tab_state.measured_layout_cache.read()
            && guard.geometry_key == geometry_key
            && let Some(&h) = guard.card_heights.get(&post_no)
        {
            return h;
        }
        let (exact_w, exact_h) =
            Self::measure_exact_post_card_size(variant, item, stream_index, ctx);
        if let Ok(mut guard) = ctx.tab_state.measured_layout_cache.write() {
            if guard.geometry_key != geometry_key {
                guard.geometry_key = geometry_key;
                guard.card_heights.clear();
                guard.card_widths.clear();
                guard.card_y_offsets.clear();
                guard.total_content_height = 0.0;
            }
            guard.card_heights.insert(post_no, exact_h);
            guard.card_widths.insert(post_no, exact_w);
        }
        exact_h
    }

    fn measure_exact_post_card_size(
        variant: PostStreamVariant<'_>,
        item: &StreamPostRef<'_>,
        stream_index: &StreamIndexData,
        ctx: ViewContext<'_, '_>,
    ) -> (f32, f32) {
        let post = item.post;
        let is_container = variant.is_container();
        let scale = ctx.font_scale.clamp(0.5, 3.0);
        let s_body = (13.0 * scale).round();
        let s_sub = (15.0 * scale).round();
        let line_h = s_body * 1.3;
        let sub_line_h = s_sub * 1.3;

        let is_you = ctx.tab_state.is_you_post(post.no);
        let quotes_you = ctx.tab_state.quotes_you_post(post);
        let is_matched = ctx
            .highlight_matches
            .map(|m| m.contains(&item.index))
            .unwrap_or(false);
        let is_expanded_media = post.has_file()
            && ctx
                .tab_state
                .expanded_media
                .iter()
                .any(|p| p.len() == 1 && p[0] == post.no);
        let max_thumb_box = if is_container { 175.0 } else { 200.0 };
        let replies_count = stream_index
            .replies_map
            .get(&post.no)
            .map_or(0, Vec::len);
        let clean_com = stream_index.clean_comments.get(&post.no).map(String::as_str);
        let source_label = if is_container {
            Some(format!("/{}/#{}", item.board_code, item.thread_no))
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
        let avail_stream_w = (ctx.viewport_width - 24.0).max(200.0);
        let max_card_outer_w = ctx.effective_max_card_width(avail_stream_w);
        let max_card_inner_w = (max_card_outer_w - 16.0)
            .min(ctx.viewport_width - 40.0)
            .max(160.0);
        let max_exp_h = (ctx.viewport_height - 140.0).max(200.0);
        let (_, card_outer_w) = resolve_post_card_width(
            ctx,
            avail_stream_w,
            &PostCardWidthSpec {
                post,
                font_scale: ctx.font_scale,
                is_compact: false,
                horizontal_padding: 16.0,
                max_outer_width: max_card_outer_w,
                max_stream_width: avail_stream_w,
                max_expanded_height: max_exp_h,
                max_thumb_box,
                is_expanded_media,
                show_file_info: true,
                replies_count,
                clean_comment: clean_com,
                number_prefix: "#",
                has_number_button: true,
                has_select_button: true,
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
                min_inner_width: 0.0,
                body_footer_min_width: 0.0,
            },
        );
        let inner_width = (card_outer_w - 16.0).max(160.0);

        let has_tall_badge = post.is_op() || post.is_sticky() || post.is_deleted();
        let has_you_badge = is_you || quotes_you || is_matched;
        let mut header_row_h = line_h.max(16.3);
        if has_tall_badge {
            header_row_h = header_row_h.max(18.3);
        }
        if has_you_badge || is_container {
            header_row_h = header_row_h.max(17.0);
        }
        let mut top_header_col_h = header_row_h;
        if post.has_file() {
            top_header_col_h += 2.0 + 14.3;
        }

        let is_exp_image = is_expanded_media && !post.is_video();
        let (media_w, media_h) = if post.has_file() {
            let (tw, th) = match (post.tn_w, post.tn_h, post.w, post.h) {
                (_, _, Some(w), Some(h)) if is_exp_image && w > 0 && h > 0 => {
                    (w as f32, h as f32)
                }
                (Some(tw), Some(th), _, _) if tw > 0 && th > 0 => (tw as f32, th as f32),
                (_, _, Some(w), Some(h)) if w > 0 && h > 0 => (w as f32, h as f32),
                _ => (max_thumb_box, max_thumb_box * 0.75),
            };
            if is_exp_image {
                compute_fitted_expanded_image_dims(
                    tw.round().max(1.0) as u32,
                    th.round().max(1.0) as u32,
                    max_card_inner_w,
                    max_exp_h,
                )
            } else {
                let scale_f = (max_thumb_box / tw.max(1.0))
                    .min(max_thumb_box / th.max(1.0))
                    .min(1.0);
                let h = (th * scale_f).round().max(35.0)
                    + if post.is_video() { 22.3 } else { 0.0 };
                ((tw * scale_f).round().max(35.0), h)
            }
        } else {
            (0.0, 0.0)
        };

        let should_push_down = is_exp_image
            && should_push_down_expanded_media(
                max_card_inner_w,
                media_w,
                8.0,
                scale,
                0.0,
            );
        let right_col_width = if post.has_file() && !should_push_down {
            (inner_width - media_w - 8.0).max(40.0)
        } else {
            inner_width
        };

        let mut right_col_items = 0usize;
        let mut right_col_h = 0.0f32;

        if let Some(sub) = post.clean_sub()
            && !sub.is_empty()
        {
            let h = measure_exact_text_height(&sub, s_sub, right_col_width).max(sub_line_h);
            right_col_h += h;
            right_col_items += 1;
        }

        if let Some(replies) = stream_index.replies_map.get(&post.no)
            && !replies.is_empty()
        {
            let pill_w = 88.0;
            let cols = ((right_col_width / pill_w).floor() as usize).max(1);
            let rows = replies.len().div_ceil(cols) as f32;
            right_col_h += rows * 16.3 + (rows - 1.0).max(0.0) * 4.0;
            right_col_items += 1;
        }

        if post.com.is_some() {
            let clean = clean_com.unwrap_or("");
            let text_h = if clean.is_empty() {
                line_h
            } else {
                measure_exact_text_height(clean, s_body, right_col_width).max(line_h)
            };
            // `TextEditor` with `.padding(0)` adds `2.0` (`1px` top + `1px` bottom border inset)
            right_col_h += text_h + 2.0;
            right_col_items += 1;
        }

        if right_col_items > 1 {
            right_col_h += (right_col_items - 1) as f32 * 4.0;
        }

        let body_section_h = if post.has_file() {
            if should_push_down {
                if right_col_items > 0 {
                    media_h + 6.0 + right_col_h
                } else {
                    media_h
                }
            } else {
                media_h.max(right_col_h)
            }
        } else {
            right_col_h
        };

        (card_outer_w, 16.0 + top_header_col_h + 6.0 + body_section_h)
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
        let (file_info_element, media_element, should_push_down, _) =
            build_thread_post_media_configured(
                ctx.with_thumbnail_size(thumb_size),
                board_code,
                thread_no,
                post,
                &current_path,
                PostStreamMessage::ToggleExpandMedia(current_path.clone()),
                Some(PostStreamMessage::OpenMediaExternal(post.no)),
                PostMediaLayoutConfig {
                    max_inner_width: max_card_inner_w,
                    max_expanded_height: max_exp_h,
                    col_gap: 8.0,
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
                let cached_w = if !for_screenshot
                    && nested_max_row_w <= 0.0
                    && let Ok(guard) = ctx.tab_state.measured_layout_cache.read()
                {
                    guard.card_widths.get(&post.no).copied()
                } else {
                    None
                };
                let tight_w = if let Some(w) = cached_w {
                    w
                } else {
                    let is_expanded_media = post.has_file()
                        && ctx
                            .tab_state
                            .expanded_media
                            .iter()
                            .any(|p| p.len() == 1 && p[0] == post.no);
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
                    let (_, w) = resolve_post_card_width(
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
                    );
                    if !for_screenshot
                        && nested_max_row_w <= 0.0
                        && let Ok(mut guard) = ctx.tab_state.measured_layout_cache.write()
                    {
                        guard.card_widths.insert(post.no, w);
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

#[derive(Default)]
struct KeyedPostColumnState {
    keys: Vec<u64>,
    cached_trees: HashMap<u64, iced::advanced::widget::Tree>,
    flex_cache: iced::advanced::layout::flex::Cache,
}

struct KeyedPostColumn<'a, Message> {
    keys: Vec<u64>,
    children: Vec<Element<'a, Message>>,
    spacing: f32,
    padding: iced::Padding,
    measured_cache: Arc<RwLock<MeasuredPostLayoutCache>>,
    geometry_key: (u32, u32, bool, u64),
}

impl<'a, Message> KeyedPostColumn<'a, Message> {
    fn new(
        measured_cache: Arc<RwLock<MeasuredPostLayoutCache>>,
        geometry_key: (u32, u32, bool, u64),
    ) -> Self {
        Self {
            keys: Vec::new(),
            children: Vec::new(),
            spacing: 12.0,
            padding: 12.0.into(),
            measured_cache,
            geometry_key,
        }
    }

    fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    fn padding(mut self, padding: impl Into<iced::Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    fn push(&mut self, key: u64, child: Element<'a, Message>) {
        self.keys.push(key);
        self.children.push(child);
    }

    fn into_element(self) -> Element<'a, Message>
    where
        Message: 'a,
    {
        self.boxed()
    }
}

impl<'a, Message> iced::advanced::widget::Meta for KeyedPostColumn<'a, Message> {}

impl<'a, Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for KeyedPostColumn<'a, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<KeyedPostColumnState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(KeyedPostColumnState::default())
    }

    fn diff(&mut self, tree: &mut iced::advanced::widget::Tree) {
        let state = tree.state.downcast_mut::<KeyedPostColumnState>();

        for (old_key, old_tree) in state.keys.drain(..).zip(tree.children.drain(..)) {
            state.cached_trees.insert(old_key, old_tree);
        }

        tree.children.reserve(self.children.len());
        state.keys.reserve(self.keys.len());

        for (&key, child) in self.keys.iter().zip(self.children.iter_mut()) {
            let mut child_tree = state
                .cached_trees
                .remove(&key)
                .unwrap_or_else(|| iced::advanced::widget::Tree::new(&*child));
            child_tree.diff(child);
            tree.children.push(child_tree);
            state.keys.push(key);
        }

        if state.cached_trees.len() > 256 {
            state.cached_trees.clear();
        }
    }

    fn size(&self) -> iced::Size<Length> {
        iced::Size {
            width: Length::Fill,
            height: Length::Shrink,
        }
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        let state = tree.state.downcast_mut::<KeyedPostColumnState>();

        tree.size = iced::advanced::layout::flex::resolve(
            iced::advanced::layout::flex::Axis::Vertical,
            renderer,
            limits,
            Length::Fill,
            Length::Shrink,
            self.padding,
            self.spacing,
            Alignment::Start,
            &mut tree.children,
            &mut self.children,
            &mut state.flex_cache,
        );

        if let Ok(mut guard) = self.measured_cache.write() {
            if guard.geometry_key != self.geometry_key {
                guard.geometry_key = self.geometry_key;
                guard.card_heights.clear();
                guard.card_widths.clear();
                guard.card_y_offsets.clear();
            }
            guard.total_content_height = tree.size.height;
            for (&key, child_tree) in self.keys.iter().zip(tree.children.iter()) {
                if key < u64::MAX - 16 && child_tree.size.height > 0.0 {
                    guard.card_heights.insert(key, child_tree.size.height);
                    guard.card_widths.insert(key, child_tree.size.width);
                    guard.card_y_offsets.insert(key, child_tree.translation.y);
                }
            }
        }
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        operation.container(None, layout.bounds(), viewport);
        operation.traverse(&mut |operation| {
            self.children
                .iter_mut()
                .zip(layout.iter_mut(&mut tree.children))
                .for_each(|(child, (layout, state))| {
                    child.operate(state, layout, viewport, renderer, operation);
                });
        });
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        renderer: &iced::Renderer,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &iced::Rectangle,
    ) {
        let cull_offscreen = matches!(
            event,
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. })
                | iced::Event::Window(iced::window::Event::RedrawRequested(_))
        );
        for (child, (child_layout, child_tree)) in self
            .children
            .iter_mut()
            .zip(layout.iter_mut(&mut tree.children))
        {
            if cull_offscreen && !child_layout.bounds().intersects(viewport) {
                continue;
            }
            child.update(
                child_tree,
                event,
                child_layout,
                cursor,
                renderer,
                shell,
                viewport,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        self.children
            .iter()
            .zip(layout.iter(&tree.children))
            .filter(|(_, (child_layout, _))| child_layout.bounds().intersects(viewport))
            .map(|(child, (child_layout, child_tree))| {
                child.mouse_interaction(child_tree, child_layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        if layout.bounds().intersects(viewport) {
            for (child, (child_layout, child_tree)) in
                self.children.iter().zip(layout.iter(&tree.children))
            {
                if child_layout.bounds().intersects(viewport) {
                    child.draw(
                        child_tree,
                        renderer,
                        theme,
                        style,
                        child_layout,
                        cursor,
                        viewport,
                    );
                }
            }
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout,
        renderer: &iced::Renderer,
        viewport: &iced::Rectangle,
        translation: iced::Vector,
        window: iced::Size,
    ) -> Vec<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        iced::advanced::overlay::from_children(
            &mut self.children,
            tree,
            layout,
            renderer,
            viewport,
            translation,
            window,
        )
    }
}
