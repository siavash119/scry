use iced::widget::operation::scrollable::{scroll_by, scroll_to, snap_to, AbsoluteOffset, RelativeOffset};
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::tasks::{fetch_archive_threads, fetch_board, fetch_catalog, fetch_container, fetch_thread};
use crate::gui::app::IcedApp;
use crate::gui::components::archive_view::{archive_thread_card_id, ARCHIVE_SCROLLABLE_ID};
use crate::gui::components::board_view::{board_op_card_id, thread_card_id, BOARD_SCROLLABLE_ID};
use crate::gui::components::catalog_view::{catalog_thread_card_id, CATALOG_SCROLLABLE_ID};
use crate::gui::components::container_merged_view::{
    container_gallery_post_card_id, container_post_body_card_id, container_post_card_id,
    CONTAINER_SCROLLABLE_ID,
};
use crate::gui::components::thread_view::{
    gallery_post_card_id, post_body_card_id, post_body_path_card_id, post_card_id,
    post_path_card_id, ThreadViewMode, THREAD_SCROLLABLE_ID,
};
use crate::gui::operation::find_bounds;
use crate::model::api::{parse_catalog, parse_index_page, CatalogExt};
use crate::model::archive_store::ArchiveStore;
use crate::model::session::NavTarget;
use crate::model::tab::{ChanRoute, ChanTabKindExt, ChanTabNodeExt, ChanTabTreeExt, TabKind};

impl IcedApp {
    pub(crate) fn scroller_id_for_kind(tab_kind: &TabKind) -> Option<Id> {
        match tab_kind {
            TabKind::View(ChanRoute::Thread { .. }) => Some(Id::new(THREAD_SCROLLABLE_ID)),
            TabKind::View(ChanRoute::Board { .. }) => Some(Id::new(BOARD_SCROLLABLE_ID)),
            TabKind::View(ChanRoute::Catalog { .. }) => Some(Id::new(CATALOG_SCROLLABLE_ID)),
            TabKind::Container => Some(Id::new(CONTAINER_SCROLLABLE_ID)),
            TabKind::View(ChanRoute::Archive { .. }) => Some(Id::new(ARCHIVE_SCROLLABLE_ID)),
            _ => None,
        }
    }

    pub(crate) fn card_id_for_kind(
        tab_kind: &TabKind,
        view_mode: ThreadViewMode,
        item_no: u64,
        nested_path: Option<&[u64]>,
    ) -> Option<Id> {
        if let Some(path) = nested_path
            && path.len() > 1
        {
            return Some(post_path_card_id(path));
        }
        match tab_kind {
            TabKind::View(ChanRoute::Thread { .. }) => Some(if view_mode == ThreadViewMode::Gallery {
                gallery_post_card_id(item_no)
            } else {
                post_card_id(item_no)
            }),
            TabKind::Container => Some(if view_mode == ThreadViewMode::Gallery {
                container_gallery_post_card_id(item_no)
            } else {
                container_post_card_id(item_no)
            }),
            TabKind::View(ChanRoute::Board { .. }) => Some(if nested_path.is_some() {
                board_op_card_id(item_no)
            } else {
                thread_card_id(item_no)
            }),
            TabKind::View(ChanRoute::Catalog { .. }) => Some(catalog_thread_card_id(item_no)),
            TabKind::View(ChanRoute::Archive { .. }) => Some(archive_thread_card_id(item_no)),
            _ => None,
        }
    }

    pub(crate) fn card_body_id_for_kind(
        tab_kind: &TabKind,
        view_mode: ThreadViewMode,
        item_no: u64,
        nested_path: Option<&[u64]>,
    ) -> Option<Id> {
        if let Some(path) = nested_path
            && path.len() > 1
        {
            return Some(if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
                post_path_card_id(path)
            } else {
                post_body_path_card_id(path)
            });
        }
        match tab_kind {
            TabKind::View(ChanRoute::Thread { .. }) => Some(if view_mode == ThreadViewMode::Gallery {
                gallery_post_card_id(item_no)
            } else {
                post_body_card_id(item_no)
            }),
            TabKind::Container => Some(if view_mode == ThreadViewMode::Gallery {
                container_gallery_post_card_id(item_no)
            } else {
                container_post_body_card_id(item_no)
            }),
            TabKind::View(ChanRoute::Board { .. }) => Some(board_op_card_id(item_no)),
            TabKind::View(ChanRoute::Catalog { .. }) => Some(catalog_thread_card_id(item_no)),
            TabKind::View(ChanRoute::Archive { .. }) => Some(archive_thread_card_id(item_no)),
            _ => None,
        }
    }

    pub(crate) fn scroll_to_nav_target(
        &mut self,
        tab_kind: &TabKind,
        view_mode: ThreadViewMode,
        nav: NavTarget,
    ) -> Task<Message> {
        let Some(scroller_id) = Self::scroller_id_for_kind(tab_kind) else {
            return Task::none();
        };
        if let Some(active_id) = self.tab_tree.active_tab_id {
            match &nav {
                NavTarget::None => {}
                NavTarget::SnapStart => {
                    let state = self.tab_states.entry(active_id).or_default();
                    state.hydrate_nav_target(tab_kind, &nav);
                    state.scroll_y = 0.0;
                    state.pending_scroll_realign = None;
                    state.suppress_next_scroll_focus_clamp = true;
                }
                NavTarget::SnapEnd => {
                    let state = self.tab_states.entry(active_id).or_default();
                    state.scroll_y = state.content_height.max(1_000_000.0);
                    state.hydrate_nav_target(tab_kind, &nav);
                    state.pending_scroll_realign = None;
                    state.suppress_next_scroll_focus_clamp = true;
                    if matches!(tab_kind, TabKind::Container) {
                        self.update_container_unread_counts(active_id);
                    } else if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                        self.update_thread_unread_count(active_id);
                    }
                }
                NavTarget::FocusCard { .. }
                | NavTarget::AlignCard { .. }
                | NavTarget::AlignPostBody { .. } => {
                    {
                        let state = self.tab_states.entry(active_id).or_default();
                        state.hydrate_nav_target(tab_kind, &nav);
                        state.pending_scroll_realign = Some(nav.clone());
                        state.suppress_next_scroll_focus_clamp = true;
                    }
                    if matches!(tab_kind, TabKind::Container) {
                        self.update_container_unread_counts(active_id);
                    } else if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                        self.update_thread_unread_count(active_id);
                    }
                }
            }
        }
        match nav {
            NavTarget::None => Task::none(),
            NavTarget::SnapStart => scroll_to(
                scroller_id,
                AbsoluteOffset { x: 0.0, y: 0.0 },
                iced::widget::operation::Animation::Instant,
            ),
            NavTarget::SnapEnd => snap_to(
                scroller_id,
                RelativeOffset::END,
                iced::widget::operation::Animation::Instant,
            ),
            NavTarget::FocusCard {
                item_no,
                nested_path,
                is_down,
            } => {
                let Some(target_id) = Self::card_id_for_kind(
                    tab_kind,
                    view_mode,
                    item_no,
                    nested_path.as_deref(),
                ) else {
                    return Task::none();
                };
                iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                    Message::PostBoundsResolved {
                        placement,
                        is_nav_down: is_down,
                        scroller_id: scroller_id.clone(),
                    }
                })
            }
            NavTarget::AlignCard {
                item_no,
                nested_path,
                align_top,
            } => {
                let Some(target_id) = Self::card_id_for_kind(
                    tab_kind,
                    view_mode,
                    item_no,
                    nested_path.as_deref(),
                ) else {
                    return Task::none();
                };
                iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                    if align_top {
                        Message::ScrollSelectedToTopResolved {
                            placement,
                            scroller_id: scroller_id.clone(),
                        }
                    } else {
                        Message::ScrollSelectedToBottomResolved {
                            placement,
                            scroller_id: scroller_id.clone(),
                        }
                    }
                })
            }
            NavTarget::AlignPostBody {
                item_no,
                nested_path,
                align_top,
            } => {
                let Some(target_id) = Self::card_body_id_for_kind(
                    tab_kind,
                    view_mode,
                    item_no,
                    nested_path.as_deref(),
                ) else {
                    return Task::none();
                };
                iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                    if align_top {
                        Message::ScrollSelectedToTopResolved {
                            placement,
                            scroller_id: scroller_id.clone(),
                        }
                    } else {
                        Message::ScrollSelectedToBottomResolved {
                            placement,
                            scroller_id: scroller_id.clone(),
                        }
                    }
                })
            }
        }
    }

    pub(crate) fn navigate_search_match(&mut self, is_forward: bool) -> Task<Message> {
        let Some(active_id) = self.tab_tree.active_tab_id else {
            return Task::none();
        };
        let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone()) else {
            return Task::none();
        };
        let state = self.tab_states.entry(active_id).or_default();
        let nav = state.step_search_match(&tab_kind, &self.compiled_filters, is_forward);
        let view_mode = state.view_mode;
        self.scroll_to_nav_target(&tab_kind, view_mode, nav)
    }

    pub(crate) fn scroll_active_view(&mut self, delta: f32) -> Task<Message> {
        let Some(active_id) = self.tab_tree.active_tab_id else {
            return Task::none();
        };
        let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone()) else {
            return Task::none();
        };
        let Some(scroller_id) = Self::scroller_id_for_kind(&tab_kind) else {
            return Task::none();
        };

        let font_scale = self.settings.post_font_scale;
        if let Some(state) = self.tab_states.get_mut(&active_id) {
            state.scroll_y = (state.scroll_y + delta).max(0.0);
            state.clamp_focus_to_viewport(&tab_kind, &self.compiled_filters, font_scale);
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
            let is_private = self.is_tab_private(tab_id);
            let fetch_dir = self.fetch_storage_dir_for_tab(tab_id);
            self.load_you_posts_for_tab(tab_id);
            let node_unread = self.tab_tree.nodes.get(&tab_id).map(|n| n.unread_count()).unwrap_or(0);
            let node_unread_you = self.tab_tree.nodes.get(&tab_id).map(|n| n.unread_you_count()).unwrap_or(0);
            let state = self.tab_states.entry(tab_id).or_default();
            if state.unread_count == 0 && node_unread > 0 {
                state.unread_count = node_unread;
                state.unread_you_count = node_unread_you;
            }

            match &tab_kind {
                TabKind::View(ChanRoute::Board { board_code, page, .. }) => {
                    if state.board_data.is_some() {
                        self.is_refreshing = false;
                        let scroll_y = state.scroll_y;
                        return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: scroll_y }, iced::widget::operation::Animation::Instant);
                    }
                    if !is_private {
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
                    }
                    self.is_refreshing = true;
                    return fetch_board(tab_id, board_code, *page, fetch_dir);
                }
                TabKind::View(ChanRoute::Thread { board_code, thread_no, .. }) => {
                    if let Some(thread) = &state.thread_data {
                        self.is_refreshing = false;
                        if let Some(target_post) = state.pending_target_post.take()
                            && let Some(idx) = thread.posts.iter().position(|p| p.no == target_post) {
                                state.focused_idx = idx;
                                state.ensure_comment_content_at(idx);
                                state.pending_scroll_realign = Some(NavTarget::FocusCard {
                                    item_no: target_post,
                                    nested_path: None,
                                    is_down: false,
                                });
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
                    if !is_private {
                        let store = ArchiveStore::new(&storage_dir);
                        if let Some(thread) = store.load_thread(board_code, *thread_no) {
                                if thread.is_dead() {
                                    state.is_dead = true;
                                    if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                        node.set_dead(true);
                                    }
                                }
                                state.thread_data = Some(thread);
                                state.ensure_comment_contents();
                                self.is_refreshing = false;
                                let became_dead = state.is_dead();
                                let pending_target_post = state.pending_target_post.take();
                                let target_idx = pending_target_post.and_then(|target_post| {
                                    state
                                        .thread_data
                                        .as_ref()
                                        .and_then(|t| t.posts.iter().position(|p| p.no == target_post))
                                        .map(|idx| (target_post, idx))
                                });
                                if let Some((target_post, idx)) = target_idx {
                                    state.focused_idx = idx;
                                    state.ensure_comment_content_at(idx);
                                    state.pending_scroll_realign = Some(NavTarget::FocusCard {
                                        item_no: target_post,
                                        nested_path: None,
                                        is_down: false,
                                    });
                                    if became_dead {
                                        self.sync_tab_unread_badges(tab_id);
                                    }
                                    let target_id = post_card_id(target_post);
                                    return iced::advanced::widget::operate(find_bounds(target_id))
                                        .map(|placement| Message::PostBoundsResolved {
                                            placement,
                                                is_nav_down: false,
                                                scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                            });
                                    }

                                let scroll_y = state.scroll_y;
                                if became_dead {
                                    self.sync_tab_unread_badges(tab_id);
                                }
                                return scroll_to(Id::new(THREAD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: scroll_y }, iced::widget::operation::Animation::Instant);
                            }
                    }
                    self.is_refreshing = true;
                    return fetch_thread(tab_id, board_code, *thread_no, fetch_dir);
                }
                TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                    if state.catalog_data.is_some() {
                        self.is_refreshing = false;
                        let scroll_y = state.scroll_y;
                        return scroll_to(Id::new(CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: scroll_y }, iced::widget::operation::Animation::Instant);
                    }
                    if !is_private {
                        let store = ArchiveStore::new(&storage_dir);
                        if let Some(cached_text) = store.load_cached_file(board_code, "catalog.json")
                            && let Ok(catalog) = parse_catalog(&cached_text) {
                                state.catalog_data = Some(catalog.all_threads().into_iter().cloned().collect());
                                let scroll_y = state.scroll_y;
                                self.is_refreshing = false;
                                return scroll_to(Id::new(CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: scroll_y }, iced::widget::operation::Animation::Instant);
                            }
                    }
                    self.is_refreshing = true;
                    return fetch_catalog(tab_id, board_code, fetch_dir);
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
                    state.you_posts_loaded = false;
                    self.load_you_posts_for_tab(tab_id);

                    let store = ArchiveStore::new(&storage_dir);
                    let mut cached_threads = Vec::with_capacity(current_child_threads.len());
                    let mut all_loaded_in_memory = !current_child_threads.is_empty();
                    for child in &current_child_threads {
                        if let Some(t) = self
                            .tab_states
                            .get(&child.tab_id)
                            .and_then(|s| s.thread_data.clone())
                        {
                            cached_threads.push((child.board_code.clone(), child.thread_no, t));
                        } else {
                            all_loaded_in_memory = false;
                            if !is_private
                                && !child.is_private
                                && let Some(t) = store.load_thread(&child.board_code, child.thread_no)
                            {
                                cached_threads.push((child.board_code.clone(), child.thread_no, t));
                            }
                        }
                    }

                    if !cached_threads.is_empty() {
                        let state = self.tab_states.entry(tab_id).or_default();
                        state.merged_posts =
                            crate::model::session::TabSession::<()>::build_merged_posts(cached_threads);
                        state.ensure_comment_contents();
                        if all_loaded_in_memory {
                            self.is_refreshing = false;
                            let scroll_y = state.scroll_y;
                            return scroll_to(
                                Id::new(CONTAINER_SCROLLABLE_ID),
                                AbsoluteOffset { x: 0.0, y: scroll_y },
                                iced::widget::operation::Animation::Instant,
                            );
                        }
                    }

                    self.is_refreshing = true;
                    return fetch_container(tab_id, &self.tab_tree, tab_id, fetch_dir);
                }
                TabKind::View(ChanRoute::Archive { board_code }) => {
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
        let parent_id = self.tab_tree.active_tab_id;
        if self.plugin_ctx.is_some() {
            let clean_board = board_code.trim_matches('/').to_lowercase();
            self.pending_outcome.nav_actions.push((
                parent_id,
                bough_core::NavAction::FocusOrOpen {
                    route: ChanRoute::Thread {
                        board_code: clean_board,
                        thread_no,
                        title: title.clone(),
                        site: "4chan".to_string(),
                    },
                    title,
                    focus: true,
                },
            ));
            return Task::none();
        }
        let (tab_id, was_existing) = self.tab_tree.open_or_select_thread(
            parent_id,
            &board_code,
            thread_no,
            title,
            "4chan",
            true,
        );
        if !was_existing {
            self.tab_states.entry(tab_id).or_default().scroll_y = 0.0;
        }
        self.switch_to_active_tab()
    }

    pub(crate) fn open_cross_thread_tab(&mut self, board_code: String, thread_no: u64, post_no: Option<u64>) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let target_post = post_no.unwrap_or(thread_no);
        let sibling_parent_id = self.tab_tree.get_active_tab().and_then(|t| t.parent_id);
        let title = format!("/{}/ - #{}", clean_board, thread_no);
        if self.plugin_ctx.is_some() {
            self.pending_route_target_posts
                .insert((clean_board.clone(), thread_no), target_post);
            self.pending_outcome.nav_actions.push((
                sibling_parent_id,
                bough_core::NavAction::FocusOrOpen {
                    route: ChanRoute::Thread {
                        board_code: clean_board,
                        thread_no,
                        title: title.clone(),
                        site: "4chan".to_string(),
                    },
                    title,
                    focus: true,
                },
            ));
            return Task::none();
        }
        let (tab_id, was_existing) = self.tab_tree.open_or_select_thread(
            sibling_parent_id,
            &clean_board,
            thread_no,
            title,
            "4chan",
            true,
        );

        if was_existing {
            let state = self.tab_states.entry(tab_id).or_default();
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

        let fetch_dir = self.fetch_storage_dir_for_tab(tab_id);
        let state = self.tab_states.entry(tab_id).or_default();
        state.pending_target_post = Some(target_post);
        self.is_refreshing = true;
        fetch_thread(tab_id, &clean_board, thread_no, fetch_dir)
    }

    pub(crate) fn open_cross_board_tab(&mut self, board_code: String) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let sibling_parent_id = self.tab_tree.get_active_tab().and_then(|t| t.parent_id);
        if self.plugin_ctx.is_some() {
            let title = format!("/{}/ - Board", clean_board);
            self.pending_outcome.nav_actions.push((
                sibling_parent_id,
                bough_core::NavAction::OpenNew {
                    route: ChanRoute::Board {
                        board_code: clean_board,
                        page: 1,
                        site: "4chan".to_string(),
                    },
                    title,
                },
            ));
            return Task::none();
        }
        let tab_id = self.tab_tree.open_or_replace_blank(
            sibling_parent_id,
            format!("/{}/ - Board", clean_board),
            TabKind::board(clean_board.clone(), "4chan".to_string()),
        );
        self.tab_states_reset_for_replaced_tab(tab_id);
        self.is_refreshing = true;
        let fetch_dir = self.fetch_storage_dir_for_tab(tab_id);
        fetch_board(tab_id, &clean_board, 1, fetch_dir)
    }

    /// Triggers an explicit manual refresh from the network for the active tab.
    pub(crate) fn manual_refresh_active_tab(&mut self) -> Task<Message> {
        let storage_dir = self.settings.storage_directory.clone();
        if let Some((tab_id, tab_kind)) = self.tab_tree.get_active_tab().map(|t| (t.id, t.kind.clone())) {
            let fetch_dir = self.fetch_storage_dir_for_tab(tab_id);
            match &tab_kind {
                TabKind::View(ChanRoute::Board { board_code, page, .. }) => {
                    self.is_refreshing = true;
                    if let Some(state) = self.tab_states.get_mut(&tab_id) {
                        state.scroll_y = 0.0;
                        state.focused_idx = 0;
                    }
                    self.ensure_focused_item_visible(tab_id);
                    let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                    let fetch_task = fetch_board(tab_id, board_code, *page, fetch_dir);
                    return Task::batch(vec![scroll_task, fetch_task]);
                }
                TabKind::View(ChanRoute::Thread { board_code, thread_no, .. }) => {
                    self.is_refreshing = true;
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.reset_refresh_timer();
                    state.is_auto_updating = false;
                    return fetch_thread(tab_id, board_code, *thread_no, fetch_dir);
                }
                TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                    self.is_refreshing = true;
                    if let Some(state) = self.tab_states.get_mut(&tab_id) {
                        state.scroll_y = 0.0;
                        state.focused_idx = 0;
                    }
                    self.ensure_focused_item_visible(tab_id);
                    let scroll_task = scroll_to(Id::new(CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                    let fetch_task = fetch_catalog(tab_id, board_code, fetch_dir);
                    return Task::batch(vec![scroll_task, fetch_task]);
                }
                TabKind::Container => {
                    self.is_refreshing = true;
                    for child in self.tab_tree.collect_child_threads(tab_id) {
                        let child_state = self.tab_states.entry(child.tab_id).or_default();
                        child_state.reset_refresh_timer();
                        child_state.is_auto_updating = false;
                    }
                    return fetch_container(tab_id, &self.tab_tree, tab_id, fetch_dir);
                }
                TabKind::View(ChanRoute::Archive { board_code }) => {
                    self.is_refreshing = true;
                    return fetch_archive_threads(tab_id, board_code.clone(), storage_dir);
                }
                _ => {}
            }
        }
        Task::none()
    }

    /// Triggers an immediate network refresh for all non-dead open `TabKind::Thread` tabs (`R` / `RefreshAllThreads`),
    /// resetting each refreshed thread's per-thread auto-update timer.
    pub(crate) fn refresh_all_threads(&mut self) -> Task<Message> {
        let storage_dir = self.settings.storage_directory.clone();
        let mut tasks = Vec::new();

        let thread_targets: Vec<(crate::model::tab::TabId, String, u64)> = self
            .tab_tree
            .nodes
            .iter()
            .chain(
                self.app_windows
                    .values()
                    .flat_map(|w| w.tab_tree.nodes.iter()),
            )
            .filter_map(|(&tab_id, node)| {
                if node.is_dead() {
                    return None;
                }
                if let TabKind::View(ChanRoute::Thread {
                    board_code,
                    thread_no,
                    ..
                }) = &node.kind
                {
                    Some((tab_id, board_code.clone(), *thread_no))
                } else {
                    None
                }
            })
            .collect();

        for (tab_id, board_code, thread_no) in thread_targets {
            let is_private = self.is_tab_private(tab_id);
            let state = self.tab_states.entry(tab_id).or_default();
            if state.is_dead() {
                continue;
            }
            state.reset_refresh_timer();
            state.is_auto_updating = true;
            let b = board_code;
            let t_no = thread_no;
            let s_dir = if is_private {
                None
            } else {
                Some(storage_dir.clone())
            };
            tasks.push(Task::perform(
                async move {
                    let client = crate::model::api::ChanClient::new(
                        crate::model::api::ChanSite::four_chan(),
                    );
                    let res = client
                        .fetch_thread(&b, t_no, s_dir.as_deref())
                        .await
                        .map_err(|e| e.to_string());
                    (tab_id, b, t_no, res)
                },
                |(tab_id, board_code, thread_no, result)| Message::ThreadAutoUpdated {
                    tab_id,
                    board_code,
                    thread_no,
                    result,
                },
            ));
        }

        Task::batch(tasks)
    }

    /// Ensures that state.focused_idx is pointing to a visible post/thread rather than one filtered by user settings.
    pub(crate) fn ensure_focused_item_visible(&mut self, tab_id: crate::model::tab::TabId) {
        let Some(tab_kind) = self.find_node_any_window(tab_id).map(|n| n.kind.clone()) else {
            return;
        };
        let state = self.tab_states.entry(tab_id).or_default();
        state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
    }

    /// Steps backward one entry in the active tab's per-tab [`RouteHistory`].
    pub(crate) fn navigate_tab_back(&mut self) -> Task<Message> {
        if self.plugin_ctx.is_some() {
            self.pending_outcome
                .shell_commands
                .push(bough_core::ShellCommand::NavigateBack);
            return Task::none();
        }
        let Some(active_id) = self.tab_tree.active_tab_id else {
            return Task::none();
        };
        if self.tab_tree.go_back(active_id).is_some() {
            self.tab_states_reset_for_replaced_tab(active_id);
            self.sync_and_save_session();
            return self.switch_to_active_tab();
        }
        Task::none()
    }

    /// Steps forward one entry in the active tab's per-tab [`RouteHistory`].
    pub(crate) fn navigate_tab_forward(&mut self) -> Task<Message> {
        if self.plugin_ctx.is_some() {
            self.pending_outcome
                .shell_commands
                .push(bough_core::ShellCommand::NavigateForward);
            return Task::none();
        }
        let Some(active_id) = self.tab_tree.active_tab_id else {
            return Task::none();
        };
        if self.tab_tree.go_forward(active_id).is_some() {
            self.tab_states_reset_for_replaced_tab(active_id);
            self.sync_and_save_session();
            return self.switch_to_active_tab();
        }
        Task::none()
    }
}
