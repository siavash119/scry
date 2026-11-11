use iced::Widget;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use iced::widget::{responsive, text, Container};
use iced::{Element, Length};
use crate::gui::app::{Message, TabViewState};
use crate::gui::components::board_view::BoardView;
use crate::gui::components::container_merged_view::ContainerMergedView;
use crate::gui::components::thread_view::ThreadView;
use crate::gui::gif::GifAnimation;
use crate::gui::theme::AppPalette;
use crate::model::tab::{TabKind, TabTree};

pub struct ContentArea;

impl ContentArea {
    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(
        tab_tree: &'a TabTree,
        tab_state: &'a TabViewState,
        is_refreshing: bool,
        auto_update_threads: bool,
        font_scale: f32,
        storage_dir: &'a Path,
        gif_cache: &'a HashMap<PathBuf, GifAnimation>,
        elapsed: Duration,
        is_search_open: bool,
        palette: &'a AppPalette,
        filters: &'a [crate::model::filter::FilterRule],
    ) -> Element<'a, Message> {
        let p = *palette;

        let responsive_layout = responsive(move |size| {
            let vp_w = size.width;
            let vp_h = size.height;

            let board_code = match tab_tree.get_active_tab() {
                Some(tab) => match &tab.kind {
                    TabKind::Board { board_code, .. } | TabKind::Thread { board_code, .. } => board_code.as_str(),
                    TabKind::Archive { board_code } => board_code.as_deref().unwrap_or(""),
                    _ => "",
                },
                None => "",
            };
            let matches = tab_state.matching_visible_post_indices(board_code, filters);
            let highlight_matches = if tab_state.in_page_search_highlight {
                Some(matches.as_slice())
            } else {
                None
            };

            let content: Element<'a, Message> = match tab_tree.get_active_tab() {
                Some(tab) => match &tab.kind {
                    TabKind::Board { board_code, page, .. } => {
                        BoardView::view(
                            board_code,
                            *page as usize,
                            tab_state.board_data.as_ref(),
                            &tab_state.search_filter,
                            is_refreshing,
                            storage_dir,
                            tab_state.focused_idx,
                            highlight_matches,
                            font_scale,
                            palette,
                            &tab_state.expanded_media,
                            gif_cache,
                            elapsed,
                            vp_h,
                            vp_w,
                            &tab_state.comment_contents,
                            filters,
                        )
                        .map(Message::Board)
                        .boxed()
                    }
                    TabKind::Thread { board_code, thread_no, .. } => {
                        let effective_unread = tab_state.unread_count.max(tab.unread_count);
                        let is_dead = tab.is_dead || tab_state.is_dead();
                        ThreadView::view(
                            board_code,
                            *thread_no,
                            tab_state.thread_data.as_ref(),
                            tab_state.view_mode,
                            &tab_state.search_filter,
                            is_refreshing,
                            auto_update_threads && !is_dead,
                            effective_unread,
                            &tab_state.expanded_media,
                            &tab_state.nested_quotes,
                            &tab_state.comment_contents,
                            storage_dir,
                            tab_state.focused_idx,
                            gif_cache,
                            elapsed,
                            vp_h,
                            vp_w,
                            highlight_matches,
                            font_scale,
                            palette,
                            is_dead,
                            filters,
                            tab_state.focused_nested_path.as_deref(),
                        )
                        .map(Message::Thread)
                        .boxed()
                    }
                    TabKind::Container => {
                        let child_thread_count = tab_tree.collect_child_threads(tab.id).len();
                        ContainerMergedView::view(
                            &tab.title,
                            child_thread_count,
                            &tab_state.merged_posts,
                            tab_state.view_mode,
                            &tab_state.search_filter,
                            is_refreshing,
                            tab_state.focused_idx,
                            storage_dir,
                            &tab_state.nested_quotes,
                            &tab_state.expanded_media,
                            &tab_state.comment_contents,
                            gif_cache,
                            elapsed,
                            vp_h,
                            vp_w,
                            highlight_matches,
                            font_scale,
                            palette,
                            filters,
                            tab_state.focused_nested_path.as_deref(),
                        )
                        .map(Message::Container)
                        .boxed()
                    }
                    TabKind::Catalog { board_code, .. } => {
                        let visible_threads = tab_state.visible_catalog_threads(board_code, filters);
                        crate::gui::components::catalog_view::CatalogView::view(
                            board_code,
                            visible_threads,
                            storage_dir,
                            &tab_state.search_filter,
                            tab_state.catalog_sort,
                            is_refreshing,
                            tab_state.focused_idx,
                            highlight_matches,
                            font_scale,
                            palette,
                        )
                        .map(Message::Catalog)
                        .boxed()
                    }
                    TabKind::Archive { board_code } => {
                        crate::gui::components::archive_view::ArchiveView::view(
                            board_code.as_deref(),
                            tab_state.archive_threads.as_deref(),
                            &tab_state.archive_boards,
                            &tab_state.search_filter,
                            tab_state.archive_full_media_only,
                            tab_state.archive_board_picker_open,
                            tab_state.archive_board_picker_idx,
                            tab_state.is_scanning,
                            tab_state.scan_status_message.as_deref(),
                            storage_dir,
                            tab_state.focused_idx,
                            highlight_matches,
                            font_scale,
                            palette,
                            &tab_state.expanded_media,
                            &tab_state.comment_contents,
                            gif_cache,
                            elapsed,
                            vp_w,
                            vp_h,
                        )
                        .map(Message::Archive)
                        .boxed()
                    }
                    TabKind::Blank => text("Blank Tab").color(p.text_muted).boxed(),
                    TabKind::Custom { url, title } => {
                        text(format!("Custom View: {} ({})", title, url)).color(p.text_primary).boxed()
                    }
                },
                None => text("No tab selected").color(p.text_muted).boxed(),
            };

            let search_element: Element<'a, Message> = if is_search_open {
                let current_match_idx = matches.iter().position(|&idx| idx == tab_state.focused_idx);
                crate::gui::components::search_bar::SearchBar::view(
                    &tab_state.in_page_search_query,
                    matches.len(),
                    current_match_idx,
                    tab_state.in_page_search_highlight,
                    palette,
                )
                .map(Message::SearchBar)
                .boxed()
            } else {
                iced::widget::Space::new().width(0).height(0).boxed()
            };

            iced::widget::column![
                content,
                search_element,
            ]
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
