use iced::widget::operation::scrollable::{scroll_by, scroll_to, AbsoluteOffset};
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::tasks::{fetch_archive_threads, fetch_board, fetch_catalog, fetch_container, fetch_thread};
use crate::gui::app::IcedApp;
use crate::gui::components::archive_view::ARCHIVE_SCROLLABLE_ID;
use crate::gui::components::board_view::{thread_card_id, BOARD_SCROLLABLE_ID};
use crate::gui::components::catalog_view::{catalog_thread_card_id, CATALOG_SCROLLABLE_ID};
use crate::gui::components::container_merged_view::{container_post_card_id, CONTAINER_SCROLLABLE_ID};
use crate::gui::components::thread_view::{post_card_id, THREAD_SCROLLABLE_ID};
use crate::gui::operation::find_bounds;
use crate::model::api::{parse_catalog, parse_index_page, CatalogExt};
use crate::model::archive_store::ArchiveStore;
use crate::model::tab::TabKind;

impl IcedApp {
    pub(crate) fn navigate_search_match(&mut self, is_forward: bool) -> Task<Message> {
        let active_id = match self.tab_tree.active_tab_id {
            Some(id) => id,
            None => return Task::none(),
        };
        let board_code = match self.tab_tree.get_active_tab() {
            Some(tab) => match &tab.kind {
                TabKind::Board { board_code, .. }
                | TabKind::Thread { board_code, .. }
                | TabKind::Catalog { board_code, .. } => board_code.as_str(),
                _ => "",
            },
            None => "",
        };
        let state = self.tab_states.entry(active_id).or_default();
        let matches = state.matching_visible_post_indices(board_code, &self.compiled_filters);
        if matches.is_empty() {
            return Task::none();
        }

        let curr_focused = state.focused_idx;
        let target_idx = if is_forward {
            matches.iter().copied().find(|&i| i > curr_focused).unwrap_or(matches[0])
        } else {
            matches.iter().copied().rfind(|&i| i < curr_focused).unwrap_or(*matches.last().unwrap())
        };

        state.focused_idx = target_idx;

        if let Some(tab) = self.tab_tree.get_active_tab() {
            match &tab.kind {
                TabKind::Thread { .. } => {
                    if let Some(thread) = &state.thread_data
                        && let Some(p) = thread.posts.get(target_idx) {
                            let target_id = post_card_id(p.no);
                            return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                                Message::PostBoundsResolved {
                                    placement,
                                    is_nav_down: is_forward,
                                    scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                }
                            });
                        }
                }
                TabKind::Container => {
                    if let Some(item) = state.merged_posts.get(target_idx) {
                        let target_id = container_post_card_id(item.post.no);
                        return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                            Message::PostBoundsResolved {
                                placement,
                                is_nav_down: is_forward,
                                scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                            }
                        });
                    }
                }
                TabKind::Board { .. } => {
                    if let Some(index) = &state.board_data
                        && let Some(thread) = index.threads.get(target_idx)
                            && let Some(op) = thread.op() {
                                let target_id = thread_card_id(op.no);
                                return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                                    Message::PostBoundsResolved {
                                        placement,
                                        is_nav_down: is_forward,
                                        scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                    }
                                });
                            }
                }
                TabKind::Archive { .. } => {
                    if let Some(archives) = &state.archive_threads
                        && let Some(r) = archives.get(target_idx) {
                            let target_id = crate::gui::components::archive_view::archive_thread_card_id(r.thread_no);
                            return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                                Message::PostBoundsResolved {
                                    placement,
                                    is_nav_down: is_forward,
                                    scroller_id: Id::new(ARCHIVE_SCROLLABLE_ID),
                                }
                            });
                        }
                }
                TabKind::Catalog { board_code, .. } => {
                    let visible = state.visible_catalog_threads(board_code, &self.compiled_filters);
                    if let Some(thread) = visible.get(target_idx) {
                        let target_id = catalog_thread_card_id(thread.no);
                        return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                            Message::PostBoundsResolved {
                                placement,
                                is_nav_down: is_forward,
                                scroller_id: Id::new(CATALOG_SCROLLABLE_ID),
                            }
                        });
                    }
                }
                _ => {}
            }
        }
        Task::none()
    }

    pub(crate) fn scroll_active_view(&mut self, delta: f32) -> Task<Message> {
        let active_id = match self.tab_tree.active_tab_id {
            Some(id) => id,
            None => return Task::none(),
        };
        let scroller_id = if let Some(tab) = self.tab_tree.get_active_tab() {
            match &tab.kind {
                TabKind::Thread { .. } => Id::new(THREAD_SCROLLABLE_ID),
                TabKind::Board { .. } => Id::new(BOARD_SCROLLABLE_ID),
                TabKind::Catalog { .. } => Id::new(CATALOG_SCROLLABLE_ID),
                TabKind::Container => Id::new(CONTAINER_SCROLLABLE_ID),
                TabKind::Archive { .. } => Id::new(ARCHIVE_SCROLLABLE_ID),
                _ => return Task::none(),
            }
        } else {
            return Task::none();
        };

        if let Some(state) = self.tab_states.get_mut(&active_id) {
            state.scroll_y = (state.scroll_y + delta).max(0.0);
        }
        self.update_thread_unread_count(active_id);
        self.update_container_unread_counts(active_id);
        scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant)
    }

    /// Switches the active view to display the currently selected tab's content.
    /// Perfectly preserves all scroll, focus, view mode, search queries, and expanded media without reloading.
    pub(crate) fn switch_to_active_tab(&mut self) -> Task<Message> {
        let storage_dir = self.settings.storage_directory.clone();
        if let Some((tab_id, tab_kind)) = self.tab_tree.get_active_tab().map(|t| (t.id, t.kind.clone())) {
            let node_unread = self.tab_tree.nodes.get(&tab_id).map(|n| n.unread_count).unwrap_or(0);
            let state = self.tab_states.entry(tab_id).or_default();
            if state.unread_count == 0 && node_unread > 0 {
                state.unread_count = node_unread;
            }

            match &tab_kind {
                TabKind::Board { board_code, page, .. } => {
                    if state.board_data.is_some() {
                        self.is_refreshing = false;
                        let scroll_y = state.scroll_y;
                        return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: scroll_y }, iced::widget::operation::Animation::Instant);
                    }
                    let store = ArchiveStore::new(&storage_dir);
                    if let Some(cached_text) = store.load_cached_file(board_code, &format!("index_page_{}.json", page))
                        && let Ok(index) = parse_index_page(&cached_text) {
                            state.board_data = Some(index);
                            state.ensure_comment_contents();
                            let scroll_y = state.scroll_y;
                            self.is_refreshing = false;
                            self.ensure_focused_item_visible(tab_id);
                            return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: scroll_y }, iced::widget::operation::Animation::Instant);
                        }
                    self.is_refreshing = true;
                    return fetch_board(tab_id, board_code, *page, storage_dir);
                }
                TabKind::Thread { board_code, thread_no, .. } => {
                    if let Some(thread) = &state.thread_data {
                        self.is_refreshing = false;
                        if let Some(target_post) = state.pending_target_post.take()
                            && let Some(idx) = thread.posts.iter().position(|p| p.no == target_post) {
                                state.focused_idx = idx;
                                state.ensure_comment_content_at(idx);
                                let target_id = post_card_id(target_post);
                                return iced::advanced::widget::operate(find_bounds(target_id))
                                    .map(|placement| Message::PostBoundsResolved {
                                        placement,
                                        is_nav_down: false,
                                        scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                    });
                            }
                        let scroll_y = state.scroll_y;
                        return scroll_to(Id::new(THREAD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: scroll_y }, iced::widget::operation::Animation::Instant);
                    }
                    let store = ArchiveStore::new(&storage_dir);
                    if let Some(thread) = store.load_thread(board_code, *thread_no) {
                            if thread.is_dead() {
                                state.is_dead = true;
                                if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                    node.is_dead = true;
                                }
                            }
                            state.thread_data = Some(thread);
                            state.ensure_comment_contents();
                            self.is_refreshing = false;

                            if let Some(target_post) = state.pending_target_post.take()
                                && let Some(thread) = &state.thread_data
                                && let Some(idx) = thread.posts.iter().position(|p| p.no == target_post) {
                                    state.focused_idx = idx;
                                    state.ensure_comment_content_at(idx);
                                    let target_id = post_card_id(target_post);
                                    return iced::advanced::widget::operate(find_bounds(target_id))
                                        .map(|placement| Message::PostBoundsResolved {
                                            placement,
                                            is_nav_down: false,
                                            scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                        });
                                }

                            let scroll_y = state.scroll_y;
                            return scroll_to(Id::new(THREAD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: scroll_y }, iced::widget::operation::Animation::Instant);
                        }
                    self.is_refreshing = true;
                    return fetch_thread(tab_id, board_code, *thread_no, storage_dir);
                }
                TabKind::Catalog { board_code, .. } => {
                    if state.catalog_data.is_some() {
                        self.is_refreshing = false;
                        let scroll_y = state.scroll_y;
                        return scroll_to(Id::new(CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: scroll_y }, iced::widget::operation::Animation::Instant);
                    }
                    let store = ArchiveStore::new(&storage_dir);
                    if let Some(cached_text) = store.load_cached_file(board_code, "catalog.json")
                        && let Ok(catalog) = parse_catalog(&cached_text) {
                            state.catalog_data = Some(catalog.all_threads().into_iter().cloned().collect());
                            let scroll_y = state.scroll_y;
                            self.is_refreshing = false;
                            return scroll_to(Id::new(CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: scroll_y }, iced::widget::operation::Animation::Instant);
                        }
                    self.is_refreshing = true;
                    return fetch_catalog(tab_id, board_code, storage_dir);
                }
                TabKind::Container => {
                    let current_child_threads = self.tab_tree.collect_child_threads(tab_id);
                    let current_child_ids: Vec<u64> = current_child_threads.iter().map(|t| t.tab_id).collect();

                    if !state.merged_posts.is_empty() && state.merged_container_thread_ids == current_child_ids {
                        self.is_refreshing = false;
                        let scroll_y = state.scroll_y;
                        return scroll_to(Id::new(CONTAINER_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: scroll_y }, iced::widget::operation::Animation::Instant);
                    }
                    state.merged_container_thread_ids = current_child_ids;
                    self.is_refreshing = true;
                    return fetch_container(tab_id, &self.tab_tree, tab_id, storage_dir);
                }
                TabKind::Archive { board_code } => {
                    if state.archive_threads.is_some() {
                        self.is_refreshing = false;
                        let scroll_y = state.scroll_y;
                        return scroll_to(
                            Id::new(ARCHIVE_SCROLLABLE_ID),
                            AbsoluteOffset { x: 0.0, y: scroll_y },
                            iced::widget::operation::Animation::Instant,
                        );
                    }
                    self.is_refreshing = true;
                    return fetch_archive_threads(tab_id, board_code.clone(), storage_dir);
                }
                _ => {
                    self.is_refreshing = false;
                }
            }
        }
        Task::none()
    }

    pub(crate) fn open_child_thread_tab(&mut self, board_code: String, thread_no: u64, title: String) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let clean_title = title.replace("\r\n", " ").replace(['\n', '\r'], " ");
        let normalized_title = clean_title.split_whitespace().collect::<Vec<_>>().join(" ");

        let existing = self.tab_tree.nodes.iter().find_map(|(tid, node)| match &node.kind {
            TabKind::Thread { board_code: b, thread_no: t, .. } if b == &clean_board && *t == thread_no => Some(*tid),
            _ => None,
        });

        if let Some(existing_tab_id) = existing {
            self.tab_tree.select_tab(existing_tab_id);
            return self.switch_to_active_tab();
        }

        let parent_id = self.tab_tree.active_tab_id;
        let tab_id = self.tab_tree.add_tab(
            parent_id,
            normalized_title,
            TabKind::thread(clean_board.clone(), thread_no, "".to_string(), "4chan".to_string()),
        );

        self.tab_states.entry(tab_id).or_default().scroll_y = 0.0;
        self.tab_tree.select_tab(tab_id);
        self.switch_to_active_tab()
    }

    pub(crate) fn open_cross_thread_tab(&mut self, board_code: String, thread_no: u64, post_no: Option<u64>) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let target_post = post_no.unwrap_or(thread_no);

        // Check if thread tab already exists
        let existing = self.tab_tree.nodes.iter().find_map(|(tid, node)| match &node.kind {
            TabKind::Thread { board_code: b, thread_no: t, .. } if b == &clean_board && *t == thread_no => Some(*tid),
            _ => None,
        });

        if let Some(existing_tab_id) = existing {
            self.tab_tree.select_tab(existing_tab_id);
            let state = self.tab_states.entry(existing_tab_id).or_default();
            if let Some(thread) = &state.thread_data {
                if let Some(idx) = thread.posts.iter().position(|p| p.no == target_post) {
                    state.focused_idx = idx;
                    let target_id = post_card_id(target_post);
                    return iced::advanced::widget::operate(find_bounds(target_id))
                        .map(|placement| Message::PostBoundsResolved {
                            placement,
                            is_nav_down: false,
                            scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                        });
                }
            } else {
                state.pending_target_post = Some(target_post);
            }
            return self.switch_to_active_tab();
        }

        // Open thread view of other thread as SIBLING tab in tree (same parent as current tab)
        let sibling_parent_id = self.tab_tree.get_active_tab().and_then(|t| t.parent_id);
        let title = format!("/{}/ - #{}", clean_board, thread_no);
        let tab_id = self.tab_tree.add_tab(
            sibling_parent_id,
            title,
            TabKind::thread(clean_board.clone(), thread_no, "".to_string(), "4chan".to_string()),
        );

        let state = self.tab_states.entry(tab_id).or_default();
        state.pending_target_post = Some(target_post);

        self.tab_tree.select_tab(tab_id);
        self.is_refreshing = true;
        fetch_thread(tab_id, &clean_board, thread_no, self.settings.storage_directory.clone())
    }

    pub(crate) fn open_cross_board_tab(&mut self, board_code: String) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let existing = self.tab_tree.nodes.iter().find_map(|(tid, node)| match &node.kind {
            TabKind::Board { board_code: b, .. } if b == &clean_board => Some(*tid),
            _ => None,
        });

        if let Some(existing_tab_id) = existing {
            self.tab_tree.select_tab(existing_tab_id);
            return self.switch_to_active_tab();
        }

        let sibling_parent_id = self.tab_tree.get_active_tab().and_then(|t| t.parent_id);
        let tab_id = self.tab_tree.add_tab(
            sibling_parent_id,
            format!("/{}/ - Board", clean_board),
            TabKind::board(clean_board.clone(), "4chan".to_string()),
        );
        self.tab_tree.select_tab(tab_id);
        self.is_refreshing = true;
        fetch_board(tab_id, &clean_board, 1, self.settings.storage_directory.clone())
    }

    /// Triggers an explicit manual refresh from the network for the active tab.
    pub(crate) fn manual_refresh_active_tab(&mut self) -> Task<Message> {
        let storage_dir = self.settings.storage_directory.clone();
        if let Some((tab_id, tab_kind)) = self.tab_tree.get_active_tab().map(|t| (t.id, t.kind.clone())) {
            match &tab_kind {
                TabKind::Board { board_code, page, .. } => {
                    self.is_refreshing = true;
                    if let Some(state) = self.tab_states.get_mut(&tab_id) {
                        state.scroll_y = 0.0;
                        state.focused_idx = 0;
                    }
                    self.ensure_focused_item_visible(tab_id);
                    let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                    let fetch_task = fetch_board(tab_id, board_code, *page, storage_dir);
                    return Task::batch(vec![scroll_task, fetch_task]);
                }
                TabKind::Thread { board_code, thread_no, .. } => {
                    self.is_refreshing = true;
                    return fetch_thread(tab_id, board_code, *thread_no, storage_dir);
                }
                TabKind::Catalog { board_code, .. } => {
                    self.is_refreshing = true;
                    if let Some(state) = self.tab_states.get_mut(&tab_id) {
                        state.scroll_y = 0.0;
                        state.focused_idx = 0;
                    }
                    self.ensure_focused_item_visible(tab_id);
                    let scroll_task = scroll_to(Id::new(CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                    let fetch_task = fetch_catalog(tab_id, board_code, storage_dir);
                    return Task::batch(vec![scroll_task, fetch_task]);
                }
                TabKind::Container => {
                    self.is_refreshing = true;
                    return fetch_container(tab_id, &self.tab_tree, tab_id, storage_dir);
                }
                TabKind::Archive { board_code } => {
                    self.is_refreshing = true;
                    return fetch_archive_threads(tab_id, board_code.clone(), storage_dir);
                }
                _ => {}
            }
        }
        Task::none()
    }

    /// Ensures that state.focused_idx is pointing to a visible post/thread rather than one filtered by user settings.
    pub(crate) fn ensure_focused_item_visible(&mut self, tab_id: crate::model::tab::TabId) {
        let node = match self.tab_tree.nodes.get(&tab_id) {
            Some(n) => n,
            None => return,
        };
        let filters = &self.compiled_filters;
        let state = self.tab_states.entry(tab_id).or_default();

        match &node.kind {
            TabKind::Board { board_code, .. } => {
                if let Some(index) = &state.board_data
                    && !index.threads.is_empty() {
                        let is_current_visible = index.threads.get(state.focused_idx)
                            .map(|t| crate::gui::app::state::is_thread_visible(t, board_code, &state.search_filter, filters))
                            .unwrap_or(false);

                        if !is_current_visible {
                            let first_vis = (0..index.threads.len())
                                .find(|&i| crate::gui::app::state::is_thread_visible(&index.threads[i], board_code, &state.search_filter, filters))
                                .unwrap_or(0);
                            state.focused_idx = first_vis;
                        }
                    }
            }
            TabKind::Thread { board_code, .. } => {
                if let Some(thread) = &state.thread_data
                    && !thread.posts.is_empty() {
                        let is_current_visible = thread.posts.get(state.focused_idx)
                            .map(|p| crate::gui::app::state::is_post_visible(p, board_code, state.view_mode, &state.search_filter, filters))
                            .unwrap_or(false);

                        if !is_current_visible {
                            let first_vis = (0..thread.posts.len())
                                .find(|&i| crate::gui::app::state::is_post_visible(&thread.posts[i], board_code, state.view_mode, &state.search_filter, filters))
                                .unwrap_or(0);
                            state.focused_idx = first_vis;
                        }
                    }
            }
            TabKind::Container
                if !state.merged_posts.is_empty() => {
                    let is_current_visible = state.merged_posts.get(state.focused_idx)
                        .map(|item| crate::gui::app::state::is_post_visible(&item.post, &item.board_code, state.view_mode, &state.search_filter, filters))
                        .unwrap_or(false);

                    if !is_current_visible {
                        let first_vis = (0..state.merged_posts.len())
                            .find(|&i| {
                                let item = &state.merged_posts[i];
                                crate::gui::app::state::is_post_visible(&item.post, &item.board_code, state.view_mode, &state.search_filter, filters)
                            })
                            .unwrap_or(0);
                        state.focused_idx = first_vis;
                    }
                }
            TabKind::Catalog { board_code, .. } => {
                let count = state.visible_catalog_threads(board_code, filters).len();
                if count > 0 && state.focused_idx >= count {
                    state.focused_idx = count - 1;
                }
            }
            _ => {}
        }
    }
}
