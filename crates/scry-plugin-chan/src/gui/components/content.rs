use iced::widget::{Space, responsive, text};
use iced::{Element, Widget};

use crate::core::{ChanCore, TabSession};
use crate::gui::components::ViewContext;
use crate::gui::components::board_view::BoardView;
use crate::gui::components::container_merged_view::ContainerMergedView;
use crate::gui::components::thread_view::ThreadView;
use crate::gui::iced_view::{ChanIcedEvent, ChanIcedView};
use crate::model::tab::{ChanRoute, TabId};

pub struct ContentArea;

impl ContentArea {
    pub fn view_plugin_route<'a>(
        plugin: &'a ChanCore,
        view: &'a ChanIcedView,
        tab_id: TabId,
        route: &ChanRoute,
        snap: scry_iced::PluginSnapshot<'a, ChanRoute, TabSession>,
        plugin_ctx: scry_iced::PluginViewContext<'a>,
    ) -> Element<'a, ChanIcedEvent> {
        let tab_state = snap.tab(tab_id).unwrap_or(&plugin.default_state);
        let view_cache = view.view_caches.get_or_default(tab_id);
        let is_refreshing = tab_state.manual_refresh_wave().is_active();
        let auto_update_threads = plugin.settings.auto_update_threads;
        let auto_update_interval_secs = plugin.settings.effective_auto_update_interval_secs();
        let ui_font_size = plugin_ctx.ui_font_size;
        let font_scale = scry_core::post_font_scale(plugin_ctx.post_font_size);
        let op_comment_max_height = plugin.settings.effective_op_comment_max_height();
        let post_card_width_mode = plugin.settings.post_card_width_mode;
        let post_card_max_width = plugin.settings.effective_post_card_max_width();
        let gallery_layout_mode = plugin.settings.gallery_layout_mode;
        let show_flag_names = plugin.settings.show_flag_names;
        let is_private = plugin_ctx.is_private || snap.is_tab_private(tab_id);
        let supports_posting = plugin.route_supports_posting(route);
        let repo = &plugin.repo;
        let media = snap.media;
        let p = plugin_ctx.palette;
        let image_scaling_mode = plugin_ctx.image_scaling_mode;
        let timestamp_display_mode = plugin_ctx.timestamp_display_mode;
        let smooth_wheel_scrolling = plugin_ctx.smooth_wheel_scrolling;
        let scale_factor = plugin_ctx.scale_factor;
        let modifiers = plugin_ctx.modifiers;
        let hint_mode = plugin_ctx.hint_mode;
        let quote_hover_preview = plugin_ctx.quote_hover_preview;
        let hover_channel = view.hover_channel.clone();
        let filters = plugin.compiled_filters.as_slice();
        let route_cloned = route.clone();
        let highlight_on = tab_state.in_page_search_highlight()
            || plugin_ctx.search.is_some_and(|s| s.highlight_enabled);
        let is_search_open = plugin_ctx.search.is_some();

        let badge = snap.tab_badge(tab_id);
        let node_unread = badge.map_or(0, |b| b.primary_count);
        let node_dead = badge.is_some_and(|b| b.alert_label.is_some());
        let open_route = snap.route(tab_id);
        let node_board_code: &'a str = match open_route {
            Some(
                ChanRoute::Board { board_code, .. }
                | ChanRoute::Thread { board_code, .. }
                | ChanRoute::Catalog { board_code, .. },
            ) => board_code.as_str(),
            _ => "",
        };

        let responsive_layout = responsive(move |size| {
            let vp_w = size.width;
            let vp_h = size.height;

            let board_code = match &route_cloned {
                ChanRoute::Board { board_code, .. } | ChanRoute::Thread { board_code, .. } => {
                    board_code.as_str()
                }
                _ => "",
            };
            let matches = if highlight_on || is_search_open {
                tab_state.matching_visible_post_indices(board_code, filters)
            } else {
                Vec::new()
            };
            let highlight_matches = if highlight_on {
                Some(matches.as_slice())
            } else {
                None
            };

            let ctx = ViewContext {
                tab_id,
                tab_state,
                view_cache,
                repo,
                is_private,
                supports_posting,
                media,
                viewport_width: vp_w,
                viewport_height: vp_h,
                max_thumbnail_size: 200.0,
                highlight_matches,
                ui_font_size,
                font_scale,
                op_comment_max_height,
                post_card_width_mode,
                post_card_max_width,
                gallery_layout_mode,
                show_flag_names,
                palette: &p,
                filters,
                is_refreshing,
                image_scaling_mode,
                timestamp_display_mode,
                smooth_wheel_scrolling,
                scale_factor,
                modifiers,
                hint_mode,
                hover_channel: Some(&hover_channel),
                quote_hover_preview,
            };

            match &route_cloned {
                ChanRoute::Board { page, .. } => {
                    BoardView::view(node_board_code, *page as usize, ctx)
                }
                ChanRoute::Thread { thread_no, .. } => {
                    let effective_unread = tab_state.unread_count().max(node_unread);
                    let is_dead = node_dead || tab_state.is_dead();
                    let auto_update =
                        tab_state.is_auto_update_enabled(auto_update_threads) && !is_dead;
                    let auto_update_secs = if auto_update {
                        tab_state.remaining_auto_update_secs(
                            auto_update_interval_secs,
                            std::time::Instant::now(),
                        )
                    } else {
                        auto_update_interval_secs
                    };
                    ThreadView::view(
                        node_board_code,
                        *thread_no,
                        auto_update,
                        auto_update_secs,
                        effective_unread,
                        is_dead,
                        ctx,
                    )
                }
                ChanRoute::Catalog { .. } => {
                    // Rendered directly via `ChanIcedView::catalog_standard_view` before reaching
                    // `ContentArea::view_plugin_route`.
                    Space::new().width(0).height(0).boxed()
                }
                ChanRoute::Custom { url, title } => {
                    text(format!("Custom View: {} ({})", title, url))
                        .color(p.text_primary)
                        .boxed()
                }
            }
        });

        scry_iced::PageLayout::view(
            Space::new().width(0).height(0).boxed(),
            responsive_layout.boxed(),
            &p,
        )
    }

    pub fn view_plugin_container<'a>(
        plugin: &'a ChanCore,
        view: &'a ChanIcedView,
        container_id: TabId,
        container_title: &'a str,
        child_thread_count: usize,
        snap: scry_iced::PluginSnapshot<'a, ChanRoute, TabSession>,
        plugin_ctx: scry_iced::PluginViewContext<'a>,
    ) -> Element<'a, ChanIcedEvent> {
        let tab_state = snap.tab(container_id).unwrap_or(&plugin.default_state);
        let view_cache = view.view_caches.get_or_default(container_id);
        let is_refreshing = tab_state.manual_refresh_wave().is_active();
        let ui_font_size = plugin_ctx.ui_font_size;
        let font_scale = scry_core::post_font_scale(plugin_ctx.post_font_size);
        let op_comment_max_height = plugin.settings.effective_op_comment_max_height();
        let post_card_width_mode = plugin.settings.post_card_width_mode;
        let post_card_max_width = plugin.settings.effective_post_card_max_width();
        let gallery_layout_mode = plugin.settings.gallery_layout_mode;
        let show_flag_names = plugin.settings.show_flag_names;
        let is_private = plugin_ctx.is_private || snap.is_tab_private(container_id);
        let supports_posting = plugin.tab_supports_posting(snap.topology(), container_id);
        let repo = &plugin.repo;
        let media = snap.media;
        let p = plugin_ctx.palette;
        let image_scaling_mode = plugin_ctx.image_scaling_mode;
        let timestamp_display_mode = plugin_ctx.timestamp_display_mode;
        let smooth_wheel_scrolling = plugin_ctx.smooth_wheel_scrolling;
        let scale_factor = plugin_ctx.scale_factor;
        let modifiers = plugin_ctx.modifiers;
        let hint_mode = plugin_ctx.hint_mode;
        let quote_hover_preview = plugin_ctx.quote_hover_preview;
        let hover_channel = view.hover_channel.clone();
        let filters = plugin.compiled_filters.as_slice();
        let highlight_on = tab_state.in_page_search_highlight()
            || plugin_ctx.search.is_some_and(|s| s.highlight_enabled);
        let is_search_open = plugin_ctx.search.is_some();

        let responsive_layout = responsive(move |size| {
            let vp_w = size.width;
            let vp_h = size.height;

            let matches = if highlight_on || is_search_open {
                tab_state.matching_visible_post_indices("", filters)
            } else {
                Vec::new()
            };
            let highlight_matches = if highlight_on {
                Some(matches.as_slice())
            } else {
                None
            };

            let ctx = ViewContext {
                tab_id: container_id,
                tab_state,
                view_cache,
                repo,
                is_private,
                supports_posting,
                media,
                viewport_width: vp_w,
                viewport_height: vp_h,
                max_thumbnail_size: 200.0,
                highlight_matches,
                ui_font_size,
                font_scale,
                op_comment_max_height,
                post_card_width_mode,
                post_card_max_width,
                gallery_layout_mode,
                show_flag_names,
                palette: &p,
                filters,
                is_refreshing,
                image_scaling_mode,
                timestamp_display_mode,
                smooth_wheel_scrolling,
                scale_factor,
                modifiers,
                hint_mode,
                hover_channel: Some(&hover_channel),
                quote_hover_preview,
            };

            ContainerMergedView::view(container_title, child_thread_count, ctx)
        });

        scry_iced::PageLayout::view(
            Space::new().width(0).height(0).boxed(),
            responsive_layout.boxed(),
            &p,
        )
    }
}
