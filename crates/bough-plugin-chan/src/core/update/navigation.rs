use bough_core::{NavAction, PluginTabStore};
use bough_runtime::{
    PluginTask, ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, StreamScrollerKind,
};

use crate::core::geometry::clamp_focus_to_viewport_headless;
use crate::core::message::Message;
use crate::core::tasks::{
    fetch_archive_threads, fetch_board, fetch_catalog, fetch_container, fetch_thread,
    fetch_thread_auto_update, fetch_thread_from_post_url, fetch_thread_with_existing,
};
use crate::core::{ChanCore, ChanOutcome, ChanTopology, TabSession, ViewSyncHint};
use crate::model::api::{CatalogExt, parse_catalog, parse_index_page};
use crate::model::session::{NavTarget, ThreadViewMode};
use crate::model::tab::{ChanRoute, TabId, TabKind};

impl ChanCore {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn scroll_to_nav_target_for_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        target_tab_id: Option<TabId>,
        tab_kind: &TabKind,
        _view_mode: ThreadViewMode,
        nav: NavTarget,
    ) -> PluginTask<Message> {
        let Some(scroller) = Self::scroller_kind_for_tab_kind(tab_kind) else {
            return PluginTask::none();
        };
        let Some(active_id) = target_tab_id else {
            return PluginTask::none();
        };
        let is_private = self.is_tab_private(tabs, topo, active_id);
        match &nav {
            NavTarget::None => return PluginTask::none(),
            NavTarget::SnapStart => {
                let state = tabs.entry_or_default(active_id, is_private);
                state.scroll_y = 0.0;
                state.set_pending_scroll_realign_nav(None);
                state.suppress_next_scroll_focus_clamp = true;
                self.push_view_hint(ViewSyncHint::HydrateNavTarget {
                    tab_id: active_id,
                    is_private,
                    tab_kind: tab_kind.clone(),
                    nav: nav.clone(),
                });
            }
            NavTarget::SnapEnd => {
                {
                    let state = tabs.entry_or_default(active_id, is_private);
                    state.scroll_y = state.content_height.max(1_000_000.0);
                    state.set_pending_scroll_realign_nav(None);
                    state.suppress_next_scroll_focus_clamp = true;
                }
                self.push_view_hint(ViewSyncHint::HydrateNavTarget {
                    tab_id: active_id,
                    is_private,
                    tab_kind: tab_kind.clone(),
                    nav: nav.clone(),
                });
                if matches!(tab_kind, TabKind::Container) {
                    self.update_container_unread_counts(tabs, topo, out, active_id);
                } else if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                    self.update_thread_unread_count(tabs, topo, out, active_id);
                }
            }
            NavTarget::FocusCard { .. }
            | NavTarget::FocusPostBody { .. }
            | NavTarget::AlignCard { .. }
            | NavTarget::AlignPostBody { .. } => {
                {
                    let state = tabs.entry_or_default(active_id, is_private);
                    state.set_pending_scroll_realign_nav(Some(nav.clone()));
                    state.suppress_next_scroll_focus_clamp = true;
                }
                self.push_view_hint(ViewSyncHint::HydrateNavTarget {
                    tab_id: active_id,
                    is_private,
                    tab_kind: tab_kind.clone(),
                    nav: nav.clone(),
                });
                if matches!(tab_kind, TabKind::Container) {
                    self.update_container_unread_counts(tabs, topo, out, active_id);
                } else if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                    self.update_thread_unread_count(tabs, topo, out, active_id);
                }
            }
        }

        let op = match nav {
            NavTarget::None => return PluginTask::none(),
            NavTarget::SnapStart => ScrollOp::SnapTop,
            NavTarget::SnapEnd => ScrollOp::SnapBottom,
            NavTarget::FocusCard {
                item_no,
                nested_path,
                is_down,
            } => {
                let slot = if matches!(
                    tab_kind,
                    TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
                ) && _view_mode != ThreadViewMode::Gallery
                {
                    ScrollSlot::Body
                } else {
                    ScrollSlot::Card
                };
                ScrollOp::AlignItem {
                    item_key: item_no,
                    sub_path: nested_path,
                    slot,
                    mode: ScrollAlignMode::FocusStep { is_down },
                }
            }
            NavTarget::FocusPostBody {
                item_no,
                nested_path,
                is_down,
            } => ScrollOp::AlignItem {
                item_key: item_no,
                sub_path: nested_path,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::FocusStep { is_down },
            },
            NavTarget::AlignCard {
                item_no,
                nested_path,
                align_top,
            } => ScrollOp::AlignItem {
                item_key: item_no,
                sub_path: nested_path,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::AlignEdge { align_top },
            },
            NavTarget::AlignPostBody {
                item_no,
                nested_path,
                align_top,
            } => ScrollOp::AlignItem {
                item_key: item_no,
                sub_path: nested_path,
                slot: ScrollSlot::Body,
                mode: ScrollAlignMode::AlignEdge { align_top },
            },
        };
        out.scroll_intents.push(ScrollIntent {
            tab_id: active_id,
            scroller,
            op,
        });
        PluginTask::none()
    }

    pub(crate) fn scroll_to_nav_target(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_kind: &TabKind,
        view_mode: ThreadViewMode,
        nav: NavTarget,
    ) -> PluginTask<Message> {
        self.scroll_to_nav_target_for_tab(tabs, topo, out, topo.active_tab, tab_kind, view_mode, nav)
    }

    pub(crate) fn navigate_search_match(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        is_forward: bool,
    ) -> PluginTask<Message> {
        let Some(tab_kind) = Self::tab_kind(topo, tab_id) else {
            return PluginTask::none();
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
    ) -> PluginTask<Message> {
        let Some((active_id, tab_kind)) = Self::active_tab_kind(topo) else {
            return PluginTask::none();
        };
        let Some(scroller) = Self::scroller_kind_for_tab_kind(&tab_kind) else {
            return PluginTask::none();
        };

        let font_scale = self.settings.effective_post_font_scale();
        let width_mode = self.settings.post_card_width_mode;
        let max_card_width = self.settings.effective_post_card_max_width();
        let is_priv = self.is_tab_private(tabs, topo, active_id);
        if let Some(state) = tabs.get_mut(active_id) {
            state.scroll_y = (state.scroll_y + delta).max(0.0);
            clamp_focus_to_viewport_headless(
                state,
                &tab_kind,
                &self.compiled_filters,
                font_scale,
                width_mode,
                max_card_width,
            );
        }
        self.push_view_hint(ViewSyncHint::EnsureTab {
            tab_id: active_id,
            is_private: is_priv,
        });
        self.update_thread_unread_count(tabs, topo, out, active_id);
        self.update_container_unread_counts(tabs, topo, out, active_id);
        out.scroll_intents.push(ScrollIntent {
            tab_id: active_id,
            scroller,
            op: ScrollOp::ScrollBy(delta),
        });
        PluginTask::none()
    }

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
        }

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
                    t.warm_index();
                    self.client
                        .download_thread_media(Some(&self.archive), &child.board_code, &t);
                    cached_threads.push((child.board_code.clone(), child.thread_no, t));
                }
            }
        }

        if all_loaded_in_memory {
            let mut ram_maps = std::collections::HashMap::new();
            let mut all_boards_in_ram = true;
            for child in &current_child_threads {
                if child.is_private {
                    continue;
                }
                let cb = crate::model::archive_store::ArchiveStore::clean_board(&child.board_code);
                if let Some(bm) = self.public_board_you_posts.get(&cb) {
                    ram_maps.insert(cb, bm.clone());
                } else {
                    all_boards_in_ram = false;
                    break;
                }
            }
            if is_private || all_boards_in_ram {
                self.apply_prepared_multi_board_you_posts(
                    tabs,
                    topo,
                    out,
                    container_id,
                    (!is_private).then_some(ram_maps),
                );
            } else {
                self.load_you_posts_for_tab_kind(tabs, topo, out, container_id, &TabKind::Container);
            }
        }

        let state = tabs.entry_or_default(container_id, is_private);
        if !cached_threads.is_empty() {
            let posts = TabSession::build_merged_posts(cached_threads);
            state.set_merged_posts(posts);
            self.push_view_hint(ViewSyncHint::EnsureTab {
                tab_id: container_id,
                is_private,
            });
        } else {
            state.merged_session_mut().posts.clear();
        }
        all_loaded_in_memory
    }

    pub(crate) fn switch_to_tab_kind(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        tab_kind: &TabKind,
    ) -> PluginTask<Message> {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        if !is_private {
            self.archive.invalidate_negative_caches();
        }
        let store_opt = (!is_private).then(|| self.archive.clone());
        let tab_client = self.client.for_tab(is_private);
        if is_private {
            tabs.entry_or_default(tab_id, true).you_posts_loaded = true;
        }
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
                if tabs.get(tab_id).is_some_and(|s| s.board_data().is_some()) {
                    self.load_you_posts_for_tab_kind(tabs, topo, out, tab_id, tab_kind);
                    let scroll_y = tabs.entry_or_default(tab_id, is_private).scroll_y;
                    self.is_refreshing = false;
                    self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Board,
                        op: ScrollOp::ScrollToY(scroll_y),
                    });
                    return PluginTask::none();
                }
                if !is_private
                    && let Some(cached_text) = self
                        .archive
                        .load_cached_file(board_code, &format!("index_page_{}.json", page))
                    && let Ok(index) = parse_index_page(&cached_text)
                {
                    self.load_you_posts_for_tab_kind(tabs, topo, out, tab_id, tab_kind);
                    self.client
                        .download_index_thumbnails(Some(&self.archive), board_code, &index);
                    let scroll_y = {
                        let state = tabs.entry_or_default(tab_id, is_private);
                        state.set_board_data(Some(index));
                        state.scroll_y
                    };
                    self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                    self.is_refreshing = false;
                    self.ensure_focused_item_visible_for_kind(tabs, topo, tab_id, tab_kind);
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Board,
                        op: ScrollOp::ScrollToY(scroll_y),
                    });
                    return PluginTask::none();
                }
                self.is_refreshing = true;
                fetch_board(tab_client, store_opt, tab_id, board_code, *page)
            }
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => {
                let clean_key = (board_code.trim_matches('/').to_lowercase(), *thread_no);
                if self.pending_post_url_lookups.remove(&clean_key) {
                    self.is_refreshing = true;
                    return fetch_thread_from_post_url(
                        tab_client,
                        store_opt,
                        tab_id,
                        board_code,
                        *thread_no,
                    );
                }
                if let Some(existing_thread) =
                    tabs.entry_or_default(tab_id, is_private).thread_data().cloned()
                {
                    self.load_you_posts_for_tab_kind(tabs, topo, out, tab_id, tab_kind);
                    Self::sync_loaded_thread_tab_title(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        board_code,
                        *thread_no,
                        &existing_thread,
                    );
                    let state = tabs.entry_or_default(tab_id, is_private);
                    state.show_archive_subposts = self.settings.show_archive_subposts;
                    self.is_refreshing = false;
                    let pending_target = state.take_pending_target_post();
                    let found_idx = pending_target.and_then(|target_post| {
                        state
                            .thread_data()
                            .and_then(|t| t.find_post_with_index(target_post))
                            .map(|(idx, _)| (target_post, idx))
                    });
                    if let Some((target_post, idx)) = found_idx {
                        state.focused_idx = idx;
                        state.set_pending_scroll_realign_nav(Some(NavTarget::FocusPostBody {
                            item_no: target_post,
                            nested_path: None,
                            is_down: false,
                        }));
                        self.push_view_hint(ViewSyncHint::EnsurePostAt {
                            tab_id,
                            is_private,
                            idx,
                        });
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Thread,
                            op: ScrollOp::AlignItem {
                                item_key: target_post,
                                sub_path: None,
                                slot: ScrollSlot::Body,
                                mode: ScrollAlignMode::FocusStep { is_down: false },
                            },
                        });
                        return PluginTask::none();
                    }
                    let scroll_y = state.scroll_y;
                    self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Thread,
                        op: ScrollOp::ScrollToY(scroll_y),
                    });
                    return PluginTask::none();
                }
                tabs.entry_or_default(tab_id, is_private).show_archive_subposts =
                    self.settings.show_archive_subposts;
                if !is_private
                    && let Some(thread) = self.archive.load_thread(board_code, *thread_no)
                {
                    thread.warm_index();
                    let needs_catchup_check = !self.client.is_fixture()
                        && !(thread.is_dead() && thread.external_archive_synced);
                    if !needs_catchup_check {
                        self.load_you_posts_for_tab_kind(tabs, topo, out, tab_id, tab_kind);
                    } else if let Some(ram_you) = self
                        .public_board_you_posts
                        .get(&crate::model::archive_store::ArchiveStore::clean_board(board_code))
                        .cloned()
                    {
                        self.apply_prepared_single_board_you_posts(
                            tabs,
                            topo,
                            out,
                            tab_id,
                            board_code,
                            Some(ram_you),
                        );
                    }
                    if !thread.external_archive_synced {
                        self.client
                            .download_thread_media(Some(&self.archive), board_code, &thread);
                    }
                    Self::sync_loaded_thread_tab_title(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        board_code,
                        *thread_no,
                        &thread,
                    );
                    let (became_dead, target_idx, scroll_y) = {
                        let state = tabs.entry_or_default(tab_id, is_private);
                        state.show_archive_subposts = self.settings.show_archive_subposts;
                        if thread.is_dead() {
                            state.mark_dead();
                        }
                        state.set_thread_data(Some(thread));
                        let became_dead = state.is_dead();
                        let pending_target_post = state.take_pending_target_post();
                        let target_idx = pending_target_post.and_then(|target_post| {
                            state
                                .thread_data()
                                .and_then(|t| t.find_post_with_index(target_post))
                                .map(|(idx, _)| (target_post, idx))
                        });
                        if let Some((target_post, idx)) = target_idx {
                            state.focused_idx = idx;
                            state.set_pending_scroll_realign_nav(Some(NavTarget::FocusPostBody {
                                item_no: target_post,
                                nested_path: None,
                                is_down: false,
                            }));
                        }
                        (became_dead, target_idx, state.scroll_y)
                    };
                    self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                    self.is_refreshing = needs_catchup_check;
                    if became_dead {
                        self.sync_tab_unread_badges(tabs, topo, out, tab_id);
                    }
                    if let Some((target_post, idx)) = target_idx {
                        self.push_view_hint(ViewSyncHint::EnsurePostAt {
                            tab_id,
                            is_private,
                            idx,
                        });
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Thread,
                            op: ScrollOp::AlignItem {
                                item_key: target_post,
                                sub_path: None,
                                slot: ScrollSlot::Body,
                                mode: ScrollAlignMode::FocusStep { is_down: false },
                            },
                        });
                        if needs_catchup_check {
                            return fetch_thread(
                                tab_client,
                                store_opt,
                                tab_id,
                                board_code,
                                *thread_no,
                            );
                        }
                        return PluginTask::none();
                    }
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Thread,
                        op: ScrollOp::ScrollToY(scroll_y),
                    });
                    if needs_catchup_check {
                        return fetch_thread(
                            tab_client,
                            store_opt,
                            tab_id,
                            board_code,
                            *thread_no,
                        );
                    }
                    return PluginTask::none();
                }
                self.is_refreshing = true;
                fetch_thread(
                    tab_client,
                    store_opt,
                    tab_id,
                    board_code,
                    *thread_no,
                )
            }
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                if tabs.get(tab_id).is_some_and(|s| s.catalog_data().is_some()) {
                    self.load_you_posts_for_tab_kind(tabs, topo, out, tab_id, tab_kind);
                    self.is_refreshing = false;
                    let scroll_y = tabs.entry_or_default(tab_id, is_private).scroll_y;
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Catalog,
                        op: ScrollOp::ScrollToY(scroll_y),
                    });
                    return PluginTask::none();
                }
                if !is_private
                    && let Some(cached_text) =
                        self.archive.load_cached_file(board_code, "catalog.json")
                    && let Ok(catalog) = parse_catalog(&cached_text)
                {
                    self.load_you_posts_for_tab_kind(tabs, topo, out, tab_id, tab_kind);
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
                    self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                    self.is_refreshing = false;
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Catalog,
                        op: ScrollOp::ScrollToY(scroll_y),
                    });
                    return PluginTask::none();
                }
                self.is_refreshing = true;
                fetch_catalog(tab_client, store_opt, tab_id, board_code)
            }
            TabKind::Container => {
                let all_loaded_in_memory =
                    self.rebuild_container_merged_posts(tabs, topo, out, tab_id);
                if all_loaded_in_memory {
                    self.is_refreshing = false;
                    let scroll_y = tabs.get(tab_id).map(|s| s.scroll_y).unwrap_or(0.0);
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Container,
                        op: ScrollOp::ScrollToY(scroll_y),
                    });
                    return PluginTask::none();
                }
                self.is_refreshing = true;
                fetch_container(
                    tab_client,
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
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Archive,
                        op: ScrollOp::ScrollToY(scroll_y),
                    });
                    return PluginTask::none();
                }
                self.is_refreshing = true;
                fetch_archive_threads(self.archive.clone(), tab_id, board_code.clone())
            }
            _ => {
                self.is_refreshing = false;
                PluginTask::none()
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
    ) -> PluginTask<Message> {
        self.open_child_thread_tab_from(topo.active_tab, out, board_code, thread_no, title)
    }

    pub(crate) fn open_child_thread_tab_from(
        &self,
        parent_id: Option<TabId>,
        out: &mut ChanOutcome,
        board_code: String,
        thread_no: u64,
        title: String,
    ) -> PluginTask<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        out.nav_actions.push((
            parent_id,
            NavAction::FocusOrOpen {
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
        PluginTask::none()
    }

    pub(crate) fn open_child_thread_tab_in_background(
        &self,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        board_code: String,
        thread_no: u64,
        title: String,
    ) -> PluginTask<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let parent_id = topo.active_tab;
        out.nav_actions.push((
            parent_id,
            NavAction::FocusOrOpen {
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
        PluginTask::none()
    }

    pub(crate) fn open_cross_thread_tab(
        &mut self,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        board_code: String,
        thread_no: u64,
        post_no: Option<u64>,
    ) -> PluginTask<Message> {
        self.open_cross_thread_tab_from(topo, out, topo.active_tab, board_code, thread_no, post_no)
    }

    pub(crate) fn open_cross_thread_tab_from(
        &mut self,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        source_tab_id: Option<TabId>,
        board_code: String,
        thread_no: u64,
        post_no: Option<u64>,
    ) -> PluginTask<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let target_post = post_no.unwrap_or(thread_no);
        let sibling_parent_id = source_tab_id
            .or(topo.active_tab)
            .and_then(|id| topo.tab_parent(id));
        let src_is_private = source_tab_id
            .or(topo.active_tab)
            .is_some_and(|id| topo.is_tab_private(id));
        let title = (!src_is_private)
            .then(|| self.public_cross_threads.get(&(clean_board.clone(), thread_no)))
            .flatten()
            .map(|t| t.default_tab_title(&clean_board, thread_no))
            .unwrap_or_else(|| format!("/{}/ - #{}", clean_board, thread_no));
        self.pending_route_target_posts
            .insert((clean_board.clone(), thread_no), target_post);
        out.nav_actions.push((
            sibling_parent_id,
            NavAction::FocusOrOpen {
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
        PluginTask::none()
    }

    pub(crate) fn open_cross_board_tab(
        &self,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        board_code: String,
    ) -> PluginTask<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let sibling_parent_id = topo.active_tab.and_then(|id| topo.tab_parent(id));
        let title = format!("/{}/ - Board", clean_board);
        out.nav_actions.push((
            sibling_parent_id,
            NavAction::OpenNew {
                route: ChanRoute::Board {
                    board_code: clean_board,
                    page: 1,
                    site: self.settings.site.name.clone(),
                },
                title,
            },
        ));
        PluginTask::none()
    }

    pub(crate) fn manual_refresh_active_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
    ) -> PluginTask<Message> {
        let Some(tab_id) = topo.active_tab else {
            return PluginTask::none();
        };
        self.manual_refresh_tab(tabs, topo, out, tab_id)
    }

    pub(crate) fn manual_refresh_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
    ) -> PluginTask<Message> {
        if let Some(tab_kind) = Self::tab_kind(topo, tab_id) {
            let is_private = self.is_tab_private(tabs, topo, tab_id);
            let store_opt = (!is_private).then(|| self.archive.clone());
            let tab_client = self.client.for_tab(is_private);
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
                    if topo.active_tab == Some(tab_id) {
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Board,
                            op: ScrollOp::ScrollToY(0.0),
                        });
                    }
                    return fetch_board(tab_client, store_opt, tab_id, board_code, *page);
                }
                TabKind::View(ChanRoute::Thread {
                    board_code,
                    thread_no,
                    ..
                }) => {
                    self.is_refreshing = true;
                    let clean_key = (board_code.trim_matches('/').to_lowercase(), *thread_no);
                    if self.pending_post_url_lookups.remove(&clean_key) {
                        return fetch_thread_from_post_url(
                            tab_client,
                            store_opt,
                            tab_id,
                            board_code,
                            *thread_no,
                        );
                    }
                    let existing_in_ram = {
                        let state = tabs.entry_or_default(tab_id, is_private);
                        state.reset_refresh_timer();
                        state.set_is_auto_updating(false);
                        state.thread_data().cloned()
                    };
                    return fetch_thread_with_existing(
                        tab_client,
                        store_opt,
                        existing_in_ram,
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
                    if topo.active_tab == Some(tab_id) {
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Catalog,
                            op: ScrollOp::ScrollToY(0.0),
                        });
                    }
                    return fetch_catalog(tab_client, store_opt, tab_id, board_code);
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
                    return fetch_container(tab_client, store_opt, tab_id, children);
                }
                TabKind::View(ChanRoute::Archive { board_code }) => {
                    self.is_refreshing = true;
                    return fetch_archive_threads(self.archive.clone(), tab_id, board_code.clone());
                }
                _ => {}
            }
        }
        PluginTask::none()
    }

    pub(crate) fn refresh_matching_open_thread_tabs(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        exclude_tab: TabId,
        board_code: &str,
        thread_no: u64,
    ) -> (usize, PluginTask<Message>) {
        let target_board = board_code.trim_matches('/');
        if target_board.is_empty() || thread_no == 0 {
            return (0, PluginTask::none());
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
            let existing_in_ram = state.thread_data().cloned();
            let store_opt = (!is_private).then(|| self.archive.clone());
            tasks.push(fetch_thread_with_existing(
                self.client.for_tab(is_private),
                store_opt,
                existing_in_ram,
                other_tid,
                &b,
                tno,
            ));
        }
        let count = tasks.len();
        if count > 0 {
            self.is_refreshing = true;
        }
        (count, PluginTask::batch(tasks))
    }

    pub(crate) fn refresh_all_threads(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
    ) -> PluginTask<Message> {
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
            let existing_in_ram = state.thread_data().cloned();
            let client = self.client.for_tab(is_private);
            let store = (!is_private).then(|| self.archive.clone());
            tasks.push(fetch_thread_auto_update(
                client,
                store,
                existing_in_ram,
                tab_id,
                &board_code,
                thread_no,
                crate::model::api::RequestPriority::Interactive,
            ));
        }

        PluginTask::batch(tasks)
    }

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
