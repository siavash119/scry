use bough_core::PluginTabStore;
use iced::widget::Id;
use iced::widget::operation::scrollable::{
    AbsoluteOffset, RelativeOffset, scroll_by, scroll_to, snap_to,
};
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::state::TabSession;
use crate::gui::app::tasks::{
    fetch_archive_threads, fetch_board, fetch_catalog, fetch_container, fetch_thread,
};
use crate::gui::app::{ChanOutcome, ChanPlugin, ChanTopology};
use crate::gui::components::archive_view::{ARCHIVE_SCROLLABLE_ID, archive_thread_card_id};
use crate::gui::components::board_view::{BOARD_SCROLLABLE_ID, board_op_card_id, thread_card_id};
use crate::gui::components::catalog_view::{CATALOG_SCROLLABLE_ID, catalog_thread_card_id};
use crate::gui::components::container_merged_view::{
    CONTAINER_SCROLLABLE_ID, container_gallery_post_card_id, container_post_body_card_id,
    container_post_card_id,
};
use crate::gui::components::thread_view::{
    THREAD_SCROLLABLE_ID, ThreadViewMode, gallery_post_card_id, post_body_card_id,
    post_body_path_card_id, post_card_id, post_path_card_id,
};
use bough_iced::find_bounds;
use crate::model::api::{CatalogExt, parse_catalog, parse_index_page};
use crate::model::session::NavTarget;
use crate::model::tab::{ChanRoute, TabId, TabKind};

impl ChanPlugin {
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
            return Some(
                if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
                    post_path_card_id(path)
                } else {
                    post_body_path_card_id(path)
                },
            );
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn scroll_to_nav_target_for_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        target_tab_id: Option<TabId>,
        tab_kind: &TabKind,
        view_mode: ThreadViewMode,
        nav: NavTarget,
    ) -> Task<Message> {
        let Some(scroller_id) = Self::scroller_id_for_kind(tab_kind) else {
            return Task::none();
        };
        if let Some(active_id) = target_tab_id {
            let is_private = self.is_tab_private(tabs, topo, active_id);
            match &nav {
                NavTarget::None => {}
                NavTarget::SnapStart => {
                    let state = tabs.entry_or_default(active_id, is_private);
                    self.view_caches
                        .entry_mut(active_id, is_private)
                        .hydrate_nav_target(state, tab_kind, &nav);
                    state.scroll_y = 0.0;
                    state.set_pending_scroll_realign_nav(None);
                    state.suppress_next_scroll_focus_clamp = true;
                }
                NavTarget::SnapEnd => {
                    {
                        let state = tabs.entry_or_default(active_id, is_private);
                        state.scroll_y = state.content_height.max(1_000_000.0);
                        self.view_caches
                            .entry_mut(active_id, is_private)
                            .hydrate_nav_target(state, tab_kind, &nav);
                        state.set_pending_scroll_realign_nav(None);
                        state.suppress_next_scroll_focus_clamp = true;
                    }
                    if matches!(tab_kind, TabKind::Container) {
                        self.update_container_unread_counts(tabs, topo, out, active_id);
                    } else if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                        self.update_thread_unread_count(tabs, topo, out, active_id);
                    }
                }
                NavTarget::FocusCard { .. }
                | NavTarget::AlignCard { .. }
                | NavTarget::AlignPostBody { .. } => {
                    {
                        let state = tabs.entry_or_default(active_id, is_private);
                        self.view_caches
                            .entry_mut(active_id, is_private)
                            .hydrate_nav_target(state, tab_kind, &nav);
                        state.set_pending_scroll_realign_nav(Some(nav.clone()));
                        state.suppress_next_scroll_focus_clamp = true;
                    }
                    if matches!(tab_kind, TabKind::Container) {
                        self.update_container_unread_counts(tabs, topo, out, active_id);
                    } else if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                        self.update_thread_unread_count(tabs, topo, out, active_id);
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
                let Some(target_id) =
                    Self::card_id_for_kind(tab_kind, view_mode, item_no, nested_path.as_deref())
                else {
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
                let Some(target_id) =
                    Self::card_id_for_kind(tab_kind, view_mode, item_no, nested_path.as_deref())
                else {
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

    pub(crate) fn scroll_to_nav_target(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_kind: &TabKind,
        view_mode: ThreadViewMode,
        nav: NavTarget,
    ) -> Task<Message> {
        self.scroll_to_nav_target_for_tab(tabs, topo, out, topo.active_tab, tab_kind, view_mode, nav)
    }

    pub(crate) fn navigate_search_match(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        is_forward: bool,
    ) -> Task<Message> {
        let Some(tab_kind) = Self::tab_kind(topo, tab_id) else {
            return Task::none();
        };
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let (nav, view_mode) = {
            let state = tabs.entry_or_default(tab_id, is_private);
            let nav = state.step_search_match(&tab_kind, &self.compiled_filters, is_forward);
            (nav, state.view_mode)
        };
        self.scroll_to_nav_target_for_tab(tabs, topo, out, Some(tab_id), &tab_kind, view_mode, nav)
    }

    pub(crate) fn scroll_active_view(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        delta: f32,
    ) -> Task<Message> {
        let Some((active_id, tab_kind)) = Self::active_tab_kind(topo) else {
            return Task::none();
        };
        let Some(scroller_id) = Self::scroller_id_for_kind(&tab_kind) else {
            return Task::none();
        };

        let font_scale = self.settings.post_font_scale;
        let width_mode = self.settings.post_card_width_mode;
        let max_card_width = self.settings.effective_post_card_max_width();
        let is_priv = self.is_tab_private(tabs, topo, active_id);
        if let Some(state) = tabs.get_mut(active_id) {
            state.scroll_y = (state.scroll_y + delta).max(0.0);
            self.view_caches
                .entry_mut(active_id, is_priv)
                .clamp_focus_to_viewport_with_card_width(
                    state,
                    &tab_kind,
                    &self.compiled_filters,
                    font_scale,
                    width_mode,
                    max_card_width,
                );
        }
        self.update_thread_unread_count(tabs, topo, out, active_id);
        self.update_container_unread_counts(tabs, topo, out, active_id);
        scroll_by(
            scroller_id,
            AbsoluteOffset { x: 0.0, y: delta },
            iced::widget::operation::Animation::Instant,
        )
    }

    /// Rebuilds the merged container post stream for `container_id` from in-memory child thread
    /// sessions and cached `ArchiveStore` threads. Returns `true` if all child threads were already
    /// loaded in memory.
    pub(crate) fn rebuild_container_merged_posts(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        container_id: TabId,
    ) -> bool {
        let is_private = self.is_tab_private(tabs, topo, container_id);
        let current_child_threads = Self::collect_child_threads(topo, container_id);
        let current_child_ids: Vec<u64> = current_child_threads.iter().map(|t| t.tab_id).collect();

        {
            let state = tabs.entry_or_default(container_id, is_private);
            if !state.merged_posts().is_empty()
                && state.merged_container_thread_ids() == current_child_ids.as_slice()
            {
                return true;
            }
            state.merged_session_mut().thread_ids = current_child_ids;
            state.you_posts_loaded = false;
        }
        self.load_you_posts_for_tab_kind(tabs, topo, out, container_id, &TabKind::Container);

        let mut cached_threads = Vec::with_capacity(current_child_threads.len());
        let mut all_loaded_in_memory = !current_child_threads.is_empty();
        for child in &current_child_threads {
            if let Some(t) = tabs
                .get(child.tab_id)
                .and_then(|s| s.thread_data().cloned())
            {
                cached_threads.push((child.board_code.clone(), child.thread_no, t));
            } else {
                all_loaded_in_memory = false;
                if !is_private
                    && !child.is_private
                    && let Some(t) = self.archive.load_thread(&child.board_code, child.thread_no)
                {
                    self.client
                        .download_thread_media(Some(&self.archive), &child.board_code, &t);
                    cached_threads.push((child.board_code.clone(), child.thread_no, t));
                }
            }
        }

        let state = tabs.entry_or_default(container_id, is_private);
        if !cached_threads.is_empty() {
            let posts = crate::model::session::TabSession::build_merged_posts(cached_threads);
            state.set_merged_posts(posts);
        } else {
            state.merged_session_mut().posts.clear();
        }
        all_loaded_in_memory
    }

    /// Switches the view to display `tab_id` with explicit `tab_kind` (used both on activation
    /// and after same-turn in-place route transitions before `BrowserShell` commits `route_updates`).
    pub(crate) fn switch_to_tab_kind(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        tab_kind: &TabKind,
    ) -> Task<Message> {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        if !is_private {
            self.archive.invalidate_negative_caches();
        }
        let store_opt = (!is_private).then(|| self.archive.clone());
        self.load_you_posts_for_tab_kind(tabs, topo, out, tab_id, tab_kind);
        let node_unread = Self::tab_unread_count(topo, tab_id);
        let node_unread_you = Self::tab_unread_you_count(topo, tab_id);
        {
            let state = tabs.entry_or_default(tab_id, is_private);
            if state.unread_count == 0 && node_unread > 0 {
                state.unread_count = node_unread;
                state.unread_you_count = node_unread_you;
            }
        }

        match tab_kind {
            TabKind::View(ChanRoute::Board {
                board_code, page, ..
            }) => {
                {
                    let state = tabs.entry_or_default(tab_id, is_private);
                    if state.board_data().is_some() {
                        self.is_refreshing = false;
                        let scroll_y = state.scroll_y;
                        return scroll_to(
                            Id::new(BOARD_SCROLLABLE_ID),
                            AbsoluteOffset { x: 0.0, y: scroll_y },
                            iced::widget::operation::Animation::Instant,
                        );
                    }
                }
                if !is_private
                    && let Some(cached_text) = self
                        .archive
                        .load_cached_file(board_code, &format!("index_page_{}.json", page))
                    && let Ok(index) = parse_index_page(&cached_text)
                {
                    self.client
                        .download_index_thumbnails(Some(&self.archive), board_code, &index);
                    let scroll_y = {
                        let state = tabs.entry_or_default(tab_id, is_private);
                        state.set_board_data(Some(index));
                        self.view_caches
                            .entry_mut(tab_id, is_private)
                            .ensure_comment_contents(state);
                        state.scroll_y
                    };
                    self.is_refreshing = false;
                    self.ensure_focused_item_visible_for_kind(tabs, topo, tab_id, tab_kind);
                    return scroll_to(
                        Id::new(BOARD_SCROLLABLE_ID),
                        AbsoluteOffset { x: 0.0, y: scroll_y },
                        iced::widget::operation::Animation::Instant,
                    );
                }
                self.is_refreshing = true;
                fetch_board(self.client.clone(), store_opt, tab_id, board_code, *page)
            }
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => {
                {
                    let state = tabs.entry_or_default(tab_id, is_private);
                    if state.thread_data().is_some() {
                        self.is_refreshing = false;
                        let pending_target = state.take_pending_target_post();
                        let found_idx = pending_target.and_then(|target_post| {
                            state
                                .thread_data()
                                .and_then(|t| t.posts.iter().position(|p| p.no == target_post))
                                .map(|idx| (target_post, idx))
                        });
                        if let Some((target_post, idx)) = found_idx {
                            state.focused_idx = idx;
                            self.view_caches
                                .entry_mut(tab_id, is_private)
                                .ensure_comment_content_at(state, idx);
                            state.set_pending_scroll_realign_nav(Some(NavTarget::FocusCard {
                                item_no: target_post,
                                nested_path: None,
                                is_down: false,
                            }));
                            let target_id = post_card_id(target_post);
                            return iced::advanced::widget::operate(find_bounds(target_id)).map(
                                |placement| Message::PostBoundsResolved {
                                    placement,
                                    is_nav_down: false,
                                    scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                },
                            );
                        }
                        let scroll_y = state.scroll_y;
                        return scroll_to(
                            Id::new(THREAD_SCROLLABLE_ID),
                            AbsoluteOffset { x: 0.0, y: scroll_y },
                            iced::widget::operation::Animation::Instant,
                        );
                    }
                }
                if !is_private
                    && let Some(thread) = self.archive.load_thread(board_code, *thread_no)
                {
                    self.client
                        .download_thread_media(Some(&self.archive), board_code, &thread);
                    let (became_dead, target_idx, scroll_y) = {
                        let state = tabs.entry_or_default(tab_id, is_private);
                        if thread.is_dead() {
                            state.mark_dead();
                        }
                        state.set_thread_data(Some(thread));
                        let vcache = self.view_caches.entry_mut(tab_id, is_private);
                        vcache.ensure_comment_contents(state);
                        let became_dead = state.is_dead();
                        let pending_target_post = state.take_pending_target_post();
                        let target_idx = pending_target_post.and_then(|target_post| {
                            state
                                .thread_data()
                                .and_then(|t| t.posts.iter().position(|p| p.no == target_post))
                                .map(|idx| (target_post, idx))
                        });
                        if let Some((target_post, idx)) = target_idx {
                            state.focused_idx = idx;
                            vcache.ensure_comment_content_at(state, idx);
                            state.set_pending_scroll_realign_nav(Some(NavTarget::FocusCard {
                                item_no: target_post,
                                nested_path: None,
                                is_down: false,
                            }));
                        }
                        (became_dead, target_idx, state.scroll_y)
                    };
                    self.is_refreshing = false;
                    if became_dead {
                        self.sync_tab_unread_badges(tabs, topo, out, tab_id);
                    }
                    if let Some((target_post, _)) = target_idx {
                        let target_id = post_card_id(target_post);
                        return iced::advanced::widget::operate(find_bounds(target_id)).map(
                            |placement| Message::PostBoundsResolved {
                                placement,
                                is_nav_down: false,
                                scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                            },
                        );
                    }
                    return scroll_to(
                        Id::new(THREAD_SCROLLABLE_ID),
                        AbsoluteOffset { x: 0.0, y: scroll_y },
                        iced::widget::operation::Animation::Instant,
                    );
                }
                self.is_refreshing = true;
                fetch_thread(
                    self.client.clone(),
                    store_opt,
                    tab_id,
                    board_code,
                    *thread_no,
                )
            }
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                {
                    let state = tabs.entry_or_default(tab_id, is_private);
                    if state.catalog_data().is_some() {
                        self.is_refreshing = false;
                        let scroll_y = state.scroll_y;
                        return scroll_to(
                            Id::new(CATALOG_SCROLLABLE_ID),
                            AbsoluteOffset { x: 0.0, y: scroll_y },
                            iced::widget::operation::Animation::Instant,
                        );
                    }
                }
                if !is_private
                    && let Some(cached_text) =
                        self.archive.load_cached_file(board_code, "catalog.json")
                    && let Ok(catalog) = parse_catalog(&cached_text)
                {
                    self.client.download_catalog_thumbnails(
                        Some(&self.archive),
                        board_code,
                        &catalog,
                    );
                    let scroll_y = {
                        let state = tabs.entry_or_default(tab_id, is_private);
                        state.set_catalog_data(Some(
                            catalog.all_threads().into_iter().cloned().collect(),
                        ));
                        state.scroll_y
                    };
                    self.is_refreshing = false;
                    return scroll_to(
                        Id::new(CATALOG_SCROLLABLE_ID),
                        AbsoluteOffset { x: 0.0, y: scroll_y },
                        iced::widget::operation::Animation::Instant,
                    );
                }
                self.is_refreshing = true;
                fetch_catalog(self.client.clone(), store_opt, tab_id, board_code)
            }
            TabKind::Container => {
                let all_loaded_in_memory =
                    self.rebuild_container_merged_posts(tabs, topo, out, tab_id);
                if all_loaded_in_memory {
                    self.is_refreshing = false;
                    let scroll_y = tabs.get(tab_id).map(|s| s.scroll_y).unwrap_or(0.0);
                    return scroll_to(
                        Id::new(CONTAINER_SCROLLABLE_ID),
                        AbsoluteOffset { x: 0.0, y: scroll_y },
                        iced::widget::operation::Animation::Instant,
                    );
                }
                self.is_refreshing = true;
                fetch_container(
                    self.client.clone(),
                    store_opt,
                    tab_id,
                    Self::collect_child_threads(topo, tab_id),
                )
            }
            TabKind::View(ChanRoute::Archive { board_code }) => {
                let state = tabs.entry_or_default(tab_id, is_private);
                if state.archive_threads().is_some() {
                    self.is_refreshing = false;
                    let scroll_y = state.scroll_y;
                    return scroll_to(
                        Id::new(ARCHIVE_SCROLLABLE_ID),
                        AbsoluteOffset { x: 0.0, y: scroll_y },
                        iced::widget::operation::Animation::Instant,
                    );
                }
                self.is_refreshing = true;
                fetch_archive_threads(self.archive.clone(), tab_id, board_code.clone())
            }
            _ => {
                self.is_refreshing = false;
                Task::none()
            }
        }
    }

    pub(crate) fn open_child_thread_tab(
        &self,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        board_code: String,
        thread_no: u64,
        title: String,
    ) -> Task<Message> {
        self.open_child_thread_tab_from(topo.active_tab, out, board_code, thread_no, title)
    }

    pub(crate) fn open_child_thread_tab_from(
        &self,
        parent_id: Option<TabId>,
        out: &mut ChanOutcome,
        board_code: String,
        thread_no: u64,
        title: String,
    ) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        out.nav_actions.push((
            parent_id,
            bough_core::NavAction::FocusOrOpen {
                route: ChanRoute::Thread {
                    board_code: clean_board,
                    thread_no,
                    title: title.clone(),
                    site: self.settings.site.name.clone(),
                },
                title,
                focus: true,
            },
        ));
        Task::none()
    }

    pub(crate) fn open_child_thread_tab_in_background(
        &self,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        board_code: String,
        thread_no: u64,
        title: String,
    ) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let parent_id = topo.active_tab;
        out.nav_actions.push((
            parent_id,
            bough_core::NavAction::FocusOrOpen {
                route: ChanRoute::Thread {
                    board_code: clean_board,
                    thread_no,
                    title: title.clone(),
                    site: self.settings.site.name.clone(),
                },
                title,
                focus: false,
            },
        ));
        Task::none()
    }

    pub(crate) fn open_cross_thread_tab(
        &mut self,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        board_code: String,
        thread_no: u64,
        post_no: Option<u64>,
    ) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let target_post = post_no.unwrap_or(thread_no);
        let sibling_parent_id = topo.active_tab.and_then(|id| topo.tab_parent(id));
        let title = format!("/{}/ - #{}", clean_board, thread_no);
        self.pending_route_target_posts
            .insert((clean_board.clone(), thread_no), target_post);
        out.nav_actions.push((
            sibling_parent_id,
            bough_core::NavAction::FocusOrOpen {
                route: ChanRoute::Thread {
                    board_code: clean_board,
                    thread_no,
                    title: title.clone(),
                    site: self.settings.site.name.clone(),
                },
                title,
                focus: true,
            },
        ));
        Task::none()
    }

    pub(crate) fn open_cross_board_tab(
        &self,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        board_code: String,
    ) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let sibling_parent_id = topo.active_tab.and_then(|id| topo.tab_parent(id));
        let title = format!("/{}/ - Board", clean_board);
        out.nav_actions.push((
            sibling_parent_id,
            bough_core::NavAction::OpenNew {
                route: ChanRoute::Board {
                    board_code: clean_board,
                    page: 1,
                    site: self.settings.site.name.clone(),
                },
                title,
            },
        ));
        Task::none()
    }

    /// Triggers an explicit manual refresh from the network for the active tab.
    pub(crate) fn manual_refresh_active_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
    ) -> Task<Message> {
        let Some(tab_id) = topo.active_tab else {
            return Task::none();
        };
        self.manual_refresh_tab(tabs, topo, tab_id)
    }

    /// Triggers an explicit refresh from the network for `tab_id` regardless of whether it is focused.
    pub(crate) fn manual_refresh_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> Task<Message> {
        if let Some(tab_kind) = Self::tab_kind(topo, tab_id) {
            let is_private = self.is_tab_private(tabs, topo, tab_id);
            let store_opt = (!is_private).then(|| self.archive.clone());
            match &tab_kind {
                TabKind::View(ChanRoute::Board {
                    board_code, page, ..
                }) => {
                    self.is_refreshing = true;
                    if let Some(state) = tabs.get_mut(tab_id) {
                        state.scroll_y = 0.0;
                        state.focused_idx = 0;
                    }
                    self.ensure_focused_item_visible_for_kind(tabs, topo, tab_id, &tab_kind);
                    let scroll_task = if topo.active_tab == Some(tab_id) {
                        scroll_to(
                            Id::new(BOARD_SCROLLABLE_ID),
                            AbsoluteOffset { x: 0.0, y: 0.0 },
                            iced::widget::operation::Animation::Instant,
                        )
                    } else {
                        Task::none()
                    };
                    let fetch_task =
                        fetch_board(self.client.clone(), store_opt, tab_id, board_code, *page);
                    return Task::batch(vec![scroll_task, fetch_task]);
                }
                TabKind::View(ChanRoute::Thread {
                    board_code,
                    thread_no,
                    ..
                }) => {
                    self.is_refreshing = true;
                    let state = tabs.entry_or_default(tab_id, is_private);
                    state.reset_refresh_timer();
                    state.set_is_auto_updating(false);
                    return fetch_thread(
                        self.client.clone(),
                        store_opt,
                        tab_id,
                        board_code,
                        *thread_no,
                    );
                }
                TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                    self.is_refreshing = true;
                    if let Some(state) = tabs.get_mut(tab_id) {
                        state.scroll_y = 0.0;
                        state.focused_idx = 0;
                    }
                    self.ensure_focused_item_visible_for_kind(tabs, topo, tab_id, &tab_kind);
                    let scroll_task = if topo.active_tab == Some(tab_id) {
                        scroll_to(
                            Id::new(CATALOG_SCROLLABLE_ID),
                            AbsoluteOffset { x: 0.0, y: 0.0 },
                            iced::widget::operation::Animation::Instant,
                        )
                    } else {
                        Task::none()
                    };
                    let fetch_task =
                        fetch_catalog(self.client.clone(), store_opt, tab_id, board_code);
                    return Task::batch(vec![scroll_task, fetch_task]);
                }
                TabKind::Container => {
                    self.is_refreshing = true;
                    let children = Self::collect_child_threads(topo, tab_id);
                    for child in &children {
                        let child_priv = self.is_tab_private(tabs, topo, child.tab_id);
                        let child_state = tabs.entry_or_default(child.tab_id, child_priv);
                        child_state.reset_refresh_timer();
                        child_state.set_is_auto_updating(false);
                    }
                    return fetch_container(self.client.clone(), store_opt, tab_id, children);
                }
                TabKind::View(ChanRoute::Archive { board_code }) => {
                    self.is_refreshing = true;
                    return fetch_archive_threads(self.archive.clone(), tab_id, board_code.clone());
                }
                _ => {}
            }
        }
        Task::none()
    }

    /// Refreshes any live open `ChanRoute::Thread` tabs matching `(board_code, thread_no)` other than `exclude_tab`,
    /// returning `(refreshed_count, task)`.
    pub(crate) fn refresh_matching_open_thread_tabs(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        exclude_tab: TabId,
        board_code: &str,
        thread_no: u64,
    ) -> (usize, Task<Message>) {
        let target_board = board_code.trim_matches('/');
        if target_board.is_empty() || thread_no == 0 {
            return (0, Task::none());
        }
        let matching_tabs: Vec<(TabId, String, u64, bool)> = topo
            .open_tabs()
            .into_iter()
            .filter_map(|t| {
                if t.tab_id == exclude_tab || t.badge.alert_label.as_deref() == Some("404") {
                    return None;
                }
                if let ChanRoute::Thread {
                    board_code: b,
                    thread_no: tno,
                    ..
                } = t.route
                    && *tno == thread_no
                    && b.trim_matches('/').eq_ignore_ascii_case(target_board)
                {
                    Some((t.tab_id, b.clone(), *tno, t.is_private))
                } else {
                    None
                }
            })
            .collect();

        let mut tasks = Vec::new();
        for (other_tid, b, tno, tab_is_priv) in matching_tabs {
            let is_private = tab_is_priv || self.is_tab_private(tabs, topo, other_tid);
            let state = tabs.entry_or_default(other_tid, is_private);
            if state.is_dead() {
                continue;
            }
            state.reset_refresh_timer();
            state.set_is_auto_updating(false);
            let store_opt = (!is_private).then(|| self.archive.clone());
            tasks.push(fetch_thread(
                self.client.clone(),
                store_opt,
                other_tid,
                &b,
                tno,
            ));
        }
        let count = tasks.len();
        if count > 0 {
            self.is_refreshing = true;
        }
        (count, Task::batch(tasks))
    }

    /// Triggers an immediate network refresh for all non-dead open `ChanRoute::Thread` tabs (`R` / `RefreshAllThreads`),
    /// resetting each refreshed thread's per-thread auto-update timer.
    pub(crate) fn refresh_all_threads(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
    ) -> Task<Message> {
        let mut tasks = Vec::new();

        let thread_targets: Vec<(TabId, String, u64, bool)> = topo
            .open_tabs()
            .into_iter()
            .filter_map(|t| {
                if t.badge.alert_label.as_deref() == Some("404") {
                    return None;
                }
                if let ChanRoute::Thread {
                    board_code,
                    thread_no,
                    ..
                } = t.route
                {
                    Some((t.tab_id, board_code.clone(), *thread_no, t.is_private))
                } else {
                    None
                }
            })
            .collect();

        for (tab_id, board_code, thread_no, tab_is_priv) in thread_targets {
            let is_private = tab_is_priv || self.is_tab_private(tabs, topo, tab_id);
            let state = tabs.entry_or_default(tab_id, is_private);
            if state.is_dead() {
                continue;
            }
            state.reset_refresh_timer();
            state.set_is_auto_updating(true);
            let b = board_code;
            let t_no = thread_no;
            let client = self.client.clone();
            let store = (!is_private).then(|| self.archive.clone());
            tasks.push(Task::perform(
                async move {
                    let res = client
                        .fetch_thread(&b, t_no, store.as_ref())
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

    /// Ensures that `state.focused_idx` points to a visible post/thread rather than one filtered by user settings.
    pub(crate) fn ensure_focused_item_visible(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) {
        if let Some(tab_kind) = Self::tab_kind(topo, tab_id) {
            self.ensure_focused_item_visible_for_kind(tabs, topo, tab_id, &tab_kind);
        }
    }

    pub(crate) fn ensure_focused_item_visible_for_kind(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        tab_kind: &TabKind,
    ) {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let state = tabs.entry_or_default(tab_id, is_private);
        state.ensure_focused_visible(tab_kind, &self.compiled_filters);
    }
}
