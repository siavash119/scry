use iced::Widget;
use iced::widget::{responsive, text, Container};
use iced::{Element, Length};
use crate::gui::app::{IcedApp, Message, TabSession};
use crate::gui::components::board_view::BoardView;
use crate::gui::components::container_merged_view::ContainerMergedView;
use crate::gui::components::thread_view::ThreadView;
use crate::gui::components::ViewContext;
use crate::model::tab::{ChanRoute, ChanTabNodeExt, ChanTabTreeExt, TabId, TabKind, TabTree};

pub struct ContentArea;

impl ContentArea {
    pub fn view<'a>(
        app: &'a IcedApp,
        tab_state: &'a TabSession,
    ) -> Element<'a, Message> {
        Self::view_for_tree(app, &app.tab_tree, app.is_search_open, tab_state)
    }

    pub fn view_plugin_route<'a>(
        app: &'a IcedApp,
        tab_id: TabId,
        route: &ChanRoute,
        plugin_ctx: bough_iced::PluginViewContext<'a>,
    ) -> Element<'a, Message> {
        let tab_state = app.tab_states.get(&tab_id).unwrap_or(&app.default_state);
        let is_refreshing = app.is_refreshing;
        let auto_update_threads = app.settings.auto_update_threads;
        let auto_update_interval_secs = app.settings.effective_auto_update_interval_secs();
        let font_scale = app.settings.post_font_scale;
        let op_comment_max_height = app.settings.effective_op_comment_max_height();
        let post_card_width_mode = app.settings.post_card_width_mode;
        let post_card_max_width = app.settings.effective_post_card_max_width();
        let storage_dir: &'a std::path::Path = if plugin_ctx.is_private {
            std::path::Path::new(crate::model::archive_store::PRIVATE_MEDIA_ROOT)
        } else {
            app.settings.storage_directory.as_path()
        };
        let gif_cache = &app.gif_cache;
        let elapsed = app.animation_start.elapsed();
        let p = plugin_ctx.palette;
        let filters = app.compiled_filters.as_slice();
        let route_cloned = route.clone();
        let highlight_on = tab_state.in_page_search_highlight
            || plugin_ctx.search.is_some_and(|s| s.highlight_enabled);
        let is_search_open = plugin_ctx.search.is_some();
        let node_unread = app
            .tab_tree
            .nodes
            .get(&tab_id)
            .map(|n| n.unread_count())
            .unwrap_or(0);
        let node_dead = app
            .tab_tree
            .nodes
            .get(&tab_id)
            .is_some_and(|n| n.is_dead());
        let archive_board: Option<&'a str> = match app.tab_tree.nodes.get(&tab_id).map(|n| &n.kind) {
            Some(TabKind::View(ChanRoute::Archive { board_code })) => board_code.as_deref(),
            _ => None,
        };
        let node_board_code: &'a str = match app.tab_tree.nodes.get(&tab_id).map(|n| &n.kind) {
            Some(TabKind::View(
                ChanRoute::Board { board_code, .. }
                | ChanRoute::Thread { board_code, .. }
                | ChanRoute::Catalog { board_code, .. },
            )) => board_code.as_str(),
            _ => "",
        };

        let responsive_layout = responsive(move |size| {
            let vp_w = size.width;
            let vp_h = size.height;

            let board_code = match &route_cloned {
                ChanRoute::Board { board_code, .. } | ChanRoute::Thread { board_code, .. } => {
                    board_code.as_str()
                }
                ChanRoute::Archive { board_code } => board_code.as_deref().unwrap_or(""),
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
                tab_state,
                storage_dir,
                gif_cache,
                elapsed,
                viewport_width: vp_w,
                viewport_height: vp_h,
                max_thumbnail_size: 200.0,
                highlight_matches,
                font_scale,
                op_comment_max_height,
                post_card_width_mode,
                post_card_max_width,
                palette: &p,
                filters,
                is_refreshing,
            };

            match &route_cloned {
                ChanRoute::Board {
                    page, ..
                } => BoardView::view(node_board_code, *page as usize, ctx)
                    .map(Message::Board)
                    .boxed(),
                ChanRoute::Thread {
                    thread_no,
                    ..
                } => {
                    let effective_unread = tab_state.unread_count.max(node_unread);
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
                    .map(Message::PostStream)
                    .boxed()
                }
                ChanRoute::Catalog { board_code, .. } => {
                    let visible_threads = tab_state.visible_catalog_threads(board_code, filters);
                    crate::gui::components::catalog_view::CatalogView::view(
                        board_code,
                        visible_threads,
                        ctx,
                    )
                    .map(Message::Catalog)
                    .boxed()
                }
                ChanRoute::Archive { .. } => {
                    crate::gui::components::archive_view::ArchiveView::view(
                        archive_board,
                        ctx,
                    )
                    .map(Message::Archive)
                    .boxed()
                }
                ChanRoute::Custom { url, title } => text(format!("Custom View: {} ({})", title, url))
                    .color(p.text_primary)
                    .boxed(),
            }
        });

        Container::new(responsive_layout)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_base.into()),
                text_color: Some(p.text_primary),
                ..Default::default()
            })
            .boxed()
    }

    pub fn view_plugin_container<'a>(
        app: &'a IcedApp,
        container_id: TabId,
        container_title: &'a str,
        child_thread_count: usize,
        plugin_ctx: bough_iced::PluginViewContext<'a>,
    ) -> Element<'a, Message> {
        let tab_state = app
            .tab_states
            .get(&container_id)
            .unwrap_or(&app.default_state);
        let is_refreshing = app.is_refreshing;
        let font_scale = app.settings.post_font_scale;
        let op_comment_max_height = app.settings.effective_op_comment_max_height();
        let post_card_width_mode = app.settings.post_card_width_mode;
        let post_card_max_width = app.settings.effective_post_card_max_width();
        let storage_dir: &'a std::path::Path = if plugin_ctx.is_private {
            std::path::Path::new(crate::model::archive_store::PRIVATE_MEDIA_ROOT)
        } else {
            app.settings.storage_directory.as_path()
        };
        let gif_cache = &app.gif_cache;
        let elapsed = app.animation_start.elapsed();
        let p = plugin_ctx.palette;
        let filters = app.compiled_filters.as_slice();
        let highlight_on = tab_state.in_page_search_highlight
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
                tab_state,
                storage_dir,
                gif_cache,
                elapsed,
                viewport_width: vp_w,
                viewport_height: vp_h,
                max_thumbnail_size: 200.0,
                highlight_matches,
                font_scale,
                op_comment_max_height,
                post_card_width_mode,
                post_card_max_width,
                palette: &p,
                filters,
                is_refreshing,
            };

            ContainerMergedView::view(container_title, child_thread_count, ctx)
                .map(Message::PostStream)
                .boxed()
        });

        Container::new(responsive_layout)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_base.into()),
                text_color: Some(p.text_primary),
                ..Default::default()
            })
            .boxed()
    }

    pub fn view_for_tree<'a>(
        app: &'a IcedApp,
        tab_tree: &'a TabTree,
        is_search_open: bool,
        tab_state: &'a TabSession,
    ) -> Element<'a, Message> {
        let is_refreshing = app.is_refreshing;
        let auto_update_threads = app.settings.auto_update_threads;
        let auto_update_interval_secs = app.settings.effective_auto_update_interval_secs();
        let font_scale = app.settings.post_font_scale;
        let op_comment_max_height = app.settings.effective_op_comment_max_height();
        let post_card_width_mode = app.settings.post_card_width_mode;
        let post_card_max_width = app.settings.effective_post_card_max_width();
        let is_private_tab = tab_tree.is_private_window
            || tab_tree.get_active_tab().is_some_and(|t| t.is_private);
        let storage_dir: &'a std::path::Path = if is_private_tab {
            std::path::Path::new(crate::model::archive_store::PRIVATE_MEDIA_ROOT)
        } else {
            app.settings.storage_directory.as_path()
        };
        let gif_cache = &app.gif_cache;
        let elapsed = app.animation_start.elapsed();
        let palette = &app.active_palette;
        let filters = app.compiled_filters.as_slice();
        let p = *palette;

        let responsive_layout = responsive(move |size| {
            let vp_w = size.width;
            let vp_h = size.height;

            let board_code = match tab_tree.get_active_tab() {
                Some(tab) => match &tab.kind {
                    TabKind::View(ChanRoute::Board { board_code, .. }) | TabKind::View(ChanRoute::Thread { board_code, .. }) => {
                        board_code.as_str()
                    }
                    TabKind::View(ChanRoute::Archive { board_code }) => board_code.as_deref().unwrap_or(""),
                    _ => "",
                },
                None => "",
            };
            let matches = if tab_state.in_page_search_highlight || is_search_open {
                tab_state.matching_visible_post_indices(board_code, filters)
            } else {
                Vec::new()
            };
            let highlight_matches = if tab_state.in_page_search_highlight {
                Some(matches.as_slice())
            } else {
                None
            };

            let ctx = ViewContext {
                tab_state,
                storage_dir,
                gif_cache,
                elapsed,
                viewport_width: vp_w,
                viewport_height: vp_h,
                max_thumbnail_size: 200.0,
                highlight_matches,
                font_scale,
                op_comment_max_height,
                post_card_width_mode,
                post_card_max_width,
                palette,
                filters,
                is_refreshing,
            };

            let content: Element<'a, Message> = match tab_tree.get_active_tab() {
                Some(tab) => match &tab.kind {
                    TabKind::View(ChanRoute::Board {
                        board_code, page, ..
                    }) => BoardView::view(board_code, *page as usize, ctx)
                        .map(Message::Board)
                        .boxed(),
                    TabKind::View(ChanRoute::Thread {
                        board_code,
                        thread_no,
                        ..
                    }) => {
                        let effective_unread = tab_state.unread_count.max(tab.unread_count());
                        let is_dead = tab.is_dead() || tab_state.is_dead();
                        let auto_update = tab_state.is_auto_update_enabled(auto_update_threads) && !is_dead;
                        let auto_update_secs = if auto_update {
                            tab_state.remaining_auto_update_secs(
                                auto_update_interval_secs,
                                std::time::Instant::now(),
                            )
                        } else {
                            auto_update_interval_secs
                        };
                        ThreadView::view(
                            board_code,
                            *thread_no,
                            auto_update,
                            auto_update_secs,
                            effective_unread,
                            is_dead,
                            ctx,
                        )
                        .map(Message::PostStream)
                        .boxed()
                    }
                    TabKind::Container => {
                        let child_thread_count = tab_tree.collect_child_threads(tab.id).len();
                        ContainerMergedView::view(&tab.title, child_thread_count, ctx)
                            .map(Message::PostStream)
                            .boxed()
                    }
                    TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                        let visible_threads =
                            tab_state.visible_catalog_threads(board_code, filters);
                        crate::gui::components::catalog_view::CatalogView::view(
                            board_code,
                            visible_threads,
                            ctx,
                        )
                        .map(Message::Catalog)
                        .boxed()
                    }
                    TabKind::View(ChanRoute::Archive { board_code }) => {
                        crate::gui::components::archive_view::ArchiveView::view(
                            board_code.as_deref(),
                            ctx,
                        )
                        .map(Message::Archive)
                        .boxed()
                    }
                    TabKind::Blank => bough_iced::view_blank_tab(
                        is_private_tab,
                        "Enter a /board/ or thread URL in the sidebar to begin.",
                        &p,
                    )
                    .map(|msg| match msg {
                        bough_iced::DefaultViewMessage::FocusUrlBar => {
                            Message::CommandTriggered(crate::model::command::AppCommand::FocusUrlInput)
                        }
                        bough_iced::DefaultViewMessage::OpenNewChildTab => {
                            Message::CommandTriggered(crate::model::command::AppCommand::NewTab)
                        }
                        bough_iced::DefaultViewMessage::FocusChild(id) => {
                            Message::Sidebar(crate::gui::components::sidebar::SidebarMessage::TabSelected(id))
                        }
                        bough_iced::DefaultViewMessage::CloseChild(id) => {
                            Message::Sidebar(crate::gui::components::sidebar::SidebarMessage::CloseTab(id))
                        }
                        _ => Message::AnimationTick,
                    })
                    .boxed(),
                    TabKind::View(ChanRoute::Custom { url, title }) => {
                        text(format!("Custom View: {} ({})", title, url))
                            .color(p.text_primary)
                            .boxed()
                    }
                },
                None => text("No tab selected").color(p.text_muted).boxed(),
            };

            let search_element: Element<'a, Message> = if is_search_open {
                let current_match_idx =
                    matches.iter().position(|&idx| idx == tab_state.focused_idx);
                crate::gui::components::quick_reply::capture_focused_keyboard(
                    crate::gui::components::search_bar::SearchBar::view(
                        &tab_state.in_page_search_query,
                        matches.len(),
                        current_match_idx,
                        tab_state.in_page_search_highlight,
                        palette,
                    )
                    .map(Message::SearchBar)
                    .boxed(),
                )
            } else {
                iced::widget::Space::new().width(0).height(0).boxed()
            };

            iced::widget::column![content, search_element]
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed()
        });

        Container::new(responsive_layout)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| iced::widget::container::Style {
                background: Some(p.bg_base.into()),
                text_color: Some(p.text_primary),
                ..Default::default()
            })
            .boxed()
    }
}
