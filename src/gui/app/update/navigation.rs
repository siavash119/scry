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
use crate::model::tab::TabKind;

impl IcedApp {
    pub(crate) fn scroller_id_for_kind(tab_kind: &TabKind) -> Option<Id> {
        match tab_kind {
            TabKind::Thread { .. } => Some(Id::new(THREAD_SCROLLABLE_ID)),
            TabKind::Board { .. } => Some(Id::new(BOARD_SCROLLABLE_ID)),
            TabKind::Catalog { .. } => Some(Id::new(CATALOG_SCROLLABLE_ID)),
            TabKind::Container => Some(Id::new(CONTAINER_SCROLLABLE_ID)),
            TabKind::Archive { .. } => Some(Id::new(ARCHIVE_SCROLLABLE_ID)),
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
            TabKind::Thread { .. } => Some(if view_mode == ThreadViewMode::Gallery {
                gallery_post_card_id(item_no)
            } else {
                post_card_id(item_no)
            }),
            TabKind::Container => Some(if view_mode == ThreadViewMode::Gallery {
                container_gallery_post_card_id(item_no)
            } else {
                container_post_card_id(item_no)
            }),
            TabKind::Board { .. } => Some(if nested_path.is_some() {
                board_op_card_id(item_no)
            } else {
                thread_card_id(item_no)
            }),
            TabKind::Catalog { .. } => Some(catalog_thread_card_id(item_no)),
            TabKind::Archive { .. } => Some(archive_thread_card_id(item_no)),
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
            return Some(if matches!(tab_kind, TabKind::Board { .. }) {
                post_path_card_id(path)
            } else {
                post_body_path_card_id(path)
            });
        }
        match tab_kind {
            TabKind::Thread { .. } => Some(if view_mode == ThreadViewMode::Gallery {
                gallery_post_card_id(item_no)
            } else {
                post_body_card_id(item_no)
            }),
            TabKind::Container => Some(if view_mode == ThreadViewMode::Gallery {
                container_gallery_post_card_id(item_no)
            } else {
                container_post_body_card_id(item_no)
            }),
            TabKind::Board { .. } => Some(board_op_card_id(item_no)),
            TabKind::Catalog { .. } => Some(catalog_thread_card_id(item_no)),
            TabKind::Archive { .. } => Some(archive_thread_card_id(item_no)),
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
                    state.ensure_comment_content_at(0);
                    state.pending_scroll_realign = None;
                }
                NavTarget::SnapEnd => {
                    let state = self.tab_states.entry(active_id).or_default();
                    let idx = state.focused_idx;
                    state.ensure_comment_content_at(idx);
                    state.pending_scroll_realign = None;
                    if matches!(tab_kind, TabKind::Container) {
                        self.update_container_unread_counts(active_id);
                    } else if matches!(tab_kind, TabKind::Thread { .. }) {
                        self.update_thread_unread_count(active_id);
                    }
                }
                NavTarget::FocusCard {
                    item_no,
                    nested_path,
                    ..
                }
                | NavTarget::AlignCard {
                    item_no,
                    nested_path,
                    ..
                }
                | NavTarget::AlignPostBody {
                    item_no,
                    nested_path,
                    ..
                } => {
                    {
                        let state = self.tab_states.entry(active_id).or_default();
                        if matches!(tab_kind, TabKind::Catalog { .. }) {
                            state.ensure_comment_content_for_post_no(*item_no);
                        } else {
                            let idx = state.focused_idx;
                            state.ensure_comment_content_at(idx);
                            state.ensure_comment_content_for_post_no(*item_no);
                        }
                        if let Some(path) = nested_path
                            && !state.comment_contents.contains_key(path)
                            && let Some((post, _, _)) =
                                state.post_with_context_by_no(tab_kind, *item_no)
                            && let Some(clean) = post.clean_com()
                        {
                            let annotated = state.annotate_clean_com(clean);
                            state.comment_contents.insert(
                                path.clone(),
                                iced::widget::text_editor::Content::with_text(&annotated),
                            );
                        }
                        state.pending_scroll_realign = Some(nav.clone());
                    }
                    if matches!(tab_kind, TabKind::Container) {
                        self.update_container_unread_counts(active_id);
                    } else if matches!(tab_kind, TabKind::Thread { .. }) {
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
        if let NavTarget::FocusCard { item_no, .. } = &nav {
            if matches!(tab_kind, TabKind::Catalog { .. }) {
                state.ensure_comment_content_for_post_no(*item_no);
            } else {
                let idx = state.focused_idx;
                state.ensure_comment_content_at(idx);
            }
        }
        let view_mode = state.view_mode;
        self.scroll_to_nav_target(&tab_kind, view_mode, nav)
    }

    pub(crate) fn scroll_active_view(&mut self, delta: f32) -> Task<Message> {
        let Some(active_id) = self.tab_tree.active_tab_id else {
            return Task::none();
        };
        let Some(scroller_id) = self
            .tab_tree
            .get_active_tab()
            .and_then(|t| Self::scroller_id_for_kind(&t.kind))
        else {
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
            self.load_you_posts_for_tab(tab_id);
            let node_unread = self.tab_tree.nodes.get(&tab_id).map(|n| n.unread_count).unwrap_or(0);
            let node_unread_you = self.tab_tree.nodes.get(&tab_id).map(|n| n.unread_you_count).unwrap_or(0);
            let state = self.tab_states.entry(tab_id).or_default();
            if state.unread_count == 0 && node_unread > 0 {
                state.unread_count = node_unread;
                state.unread_you_count = node_unread_you;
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

        if let Some(existing_tab_id) = self.tab_tree.find_thread_tab(&clean_board, thread_no) {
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

        if let Some(existing_tab_id) = self.tab_tree.find_thread_tab(&clean_board, thread_no) {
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
        if let Some(existing_tab_id) = self.tab_tree.find_board_tab(&clean_board) {
            self.tab_tree.select_tab(existing_tab_id);
            self.trigger_tab_blink(existing_tab_id);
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
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.reset_refresh_timer();
                    state.is_auto_updating = false;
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
                    for child in self.tab_tree.collect_child_threads(tab_id) {
                        let child_state = self.tab_states.entry(child.tab_id).or_default();
                        child_state.reset_refresh_timer();
                        child_state.is_auto_updating = false;
                    }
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

    /// Triggers an immediate network refresh for all non-dead open `TabKind::Thread` tabs (`R` / `RefreshAllThreads`),
    /// resetting each refreshed thread's per-thread auto-update timer.
    pub(crate) fn refresh_all_threads(&mut self) -> Task<Message> {
        let storage_dir = self.settings.storage_directory.clone();
        let mut tasks = Vec::new();

        for (&tab_id, node) in &self.tab_tree.nodes {
            if node.is_dead {
                continue;
            }
            if let TabKind::Thread {
                board_code,
                thread_no,
                ..
            } = &node.kind
            {
                let state = self.tab_states.entry(tab_id).or_default();
                if state.is_dead() {
                    continue;
                }
                state.reset_refresh_timer();
                state.is_auto_updating = true;
                let b = board_code.clone();
                let t_no = *thread_no;
                let s_dir = storage_dir.clone();
                tasks.push(Task::perform(
                    async move {
                        let client = crate::model::api::ChanClient::new(
                            crate::model::api::ChanSite::four_chan(),
                        );
                        let res = client
                            .fetch_thread(&b, t_no, Some(&s_dir))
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
        }

        Task::batch(tasks)
    }

    /// Ensures that state.focused_idx is pointing to a visible post/thread rather than one filtered by user settings.
    pub(crate) fn ensure_focused_item_visible(&mut self, tab_id: crate::model::tab::TabId) {
        let Some(tab_kind) = self.tab_tree.nodes.get(&tab_id).map(|n| n.kind.clone()) else {
            return;
        };
        let state = self.tab_states.entry(tab_id).or_default();
        state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
    }
}
