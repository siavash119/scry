use std::collections::HashMap;

use scry_core::{NavAction, PluginTabStore};
use scry_runtime::{PluginTask, ScrollIntent, ScrollOp, StreamScrollerKind};

use crate::core::geometry::clamp_focus_to_viewport_headless;
use crate::core::message::Message;
use crate::core::tasks::{
    fetch_archive_threads_filtered, fetch_board_remote, fetch_catalog_remote,
    fetch_container_remote, fetch_thread_from_post_url, load_board_initial, load_catalog_initial, load_container_initial,
    load_thread_initial,
};
use crate::core::{ChanCore, ChanOutcome, ChanTopology, SessionTransition, TabSession};
use crate::model::tab::{ChanRoute, TabId, TabKind};

impl ChanCore {
    pub(crate) fn apply_session_transition_for_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        target_tab_id: Option<TabId>,
        tab_kind: &TabKind,
        transition: SessionTransition,
    ) -> PluginTask<Message> {
        let Some(active_id) = target_tab_id else {
            return PluginTask::none();
        };
        if let Some(title) = transition.auto_title {
            out.title_updates.push((active_id, title));
        }
        let Some(op) = transition.scroll else {
            if let Some(badge) = transition.badge {
                let effective_dead = Self::is_tab_dead(topo, active_id)
                    || badge.alert_label.as_deref() == Some("404");
                let mut merged_badge = badge;
                if effective_dead {
                    merged_badge.alert_label = Some("404".to_string());
                }
                out.badge_updates.push((active_id, merged_badge));
            }
            return PluginTask::none();
        };
        if !matches!(op, ScrollOp::SnapTop) {
            if matches!(tab_kind, TabKind::Container) {
                self.update_container_unread_counts(tabs, topo, out, active_id);
            } else if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                self.update_thread_unread_count(tabs, topo, out, active_id);
            }
        }
        if let Some(scroller) = Self::scroller_kind_for_tab_kind(tab_kind) {
            out.scroll_intents.push(ScrollIntent {
                tab_id: active_id,
                scroller,
                op,
            });
        }
        PluginTask::none()
    }

    pub(crate) fn apply_session_transition(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_kind: &TabKind,
        transition: SessionTransition,
    ) -> PluginTask<Message> {
        self.apply_session_transition_for_tab(
            tabs,
            topo,
            out,
            topo.active_tab,
            tab_kind,
            transition,
        )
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
        let transition = tabs
            .entry_or_default(tab_id, is_private)
            .step_search_match(&tab_kind, &self.compiled_filters, is_forward);
        self.apply_session_transition_for_tab(tabs, topo, out, Some(tab_id), &tab_kind, transition)
    }

    pub(crate) fn scroll_active_view_command(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        cmd: scry_core::StreamCommand,
    ) -> PluginTask<Message> {
        let Some((active_id, tab_kind)) = Self::active_tab_kind(topo) else {
            return PluginTask::none();
        };
        let Some(scroller) = Self::scroller_kind_for_tab_kind(&tab_kind) else {
            return PluginTask::none();
        };

        let is_priv = self.is_tab_private(tabs, topo, active_id);
        let font_scale = self.settings.effective_post_font_scale();
        let width_mode = self.settings.post_card_width_mode;
        let max_card_width = self.settings.effective_post_card_max_width();
        let state = tabs.entry_or_default(active_id, is_priv);
        let Some(delta) = state.execute_scroll_command(cmd) else {
            return PluginTask::none();
        };
        clamp_focus_to_viewport_headless(
            state,
            &tab_kind,
            &self.compiled_filters,
            font_scale,
            width_mode,
            max_card_width,
        );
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
            if current_child_ids.is_empty() {
                state.set_merged_container_thread_ids(Vec::new());
                state.set_merged_posts(Vec::new());
                state.set_you_posts_loaded(true);
                return true;
            }
            if !state.merged_posts().is_empty()
                && state.merged_container_thread_ids() == current_child_ids.as_slice()
            {
                return true;
            }
        }

        let mut cached_threads = Vec::with_capacity(current_child_threads.len());
        let mut all_loaded_in_memory = true;
        for child in &current_child_threads {
            let child_priv = is_private || self.is_tab_private(tabs, topo, child.tab_id);
            let child_sid = if child.site.trim().is_empty() {
                self.settings.site_registry.default_site.clone()
            } else {
                self.settings
                    .site_registry
                    .site_for_route_str(&child.site)
                    .id
                    .clone()
            };
            let thread_opt = tabs
                .get(child.tab_id)
                .and_then(|s| s.thread_data().cloned())
                .or_else(|| {
                    (!child_priv)
                        .then(|| {
                            self.repo
                                .get_public_cross_thread_for_site(
                                    &child_sid,
                                    &child.board_code,
                                    child.thread_no,
                                )
                                .map(|arc_t| (*arc_t).clone())
                        })
                        .flatten()
                });
            if let Some(mut t) = thread_opt {
                t.stamp_context(&child_sid, &child.board_code, child.thread_no);
                cached_threads.push((child_sid, child.board_code.clone(), child.thread_no, t));
            } else {
                all_loaded_in_memory = false;
            }
        }

        if !all_loaded_in_memory {
            tabs.entry_or_default(container_id, is_private)
                .clear_merged_container_thread_ids();
            return false;
        }

        let you_task = self.request_you_posts_for_tab_kind(
            tabs,
            topo,
            out,
            container_id,
            &TabKind::Container,
        );
        out.push_task(you_task);

        let state = tabs.entry_or_default(container_id, is_private);
        state.set_merged_container_thread_ids(current_child_ids);
        let posts = TabSession::build_merged_posts_with_sites(cached_threads);
        state.set_merged_posts(posts);
        true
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
            self.repo.maintenance().invalidate_negative_caches();
        }
        let site_id = match tab_kind {
            TabKind::View(r) => self.route_site_id(r),
            _ => self.tab_site_id(topo, Some(tab_id)),
        };
        let scoped_repo = self.repo.scoped_for_site(&site_id, is_private);
        if is_private {
            tabs.entry_or_default(tab_id, true)
                .set_you_posts_loaded(true);
        }
        let node_unread = Self::tab_unread_count(topo, tab_id);
        let node_unread_you = Self::tab_unread_you_count(topo, tab_id);
        tabs.entry_or_default(tab_id, is_private)
            .seed_unread_from_badge(node_unread, node_unread_you);

        match tab_kind {
            TabKind::View(ChanRoute::Board {
                board_code, page, ..
            }) => {
                if tabs.get(tab_id).is_some_and(|s| s.board_data().is_some()) {
                    let you_task =
                        self.request_you_posts_for_tab_kind(tabs, topo, out, tab_id, tab_kind);
                    let scroll_y = tabs.entry_or_default(tab_id, is_private).scroll_y();
                    self.is_refreshing = false;
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Board,
                        op: ScrollOp::ScrollToY(scroll_y),
                    });
                    return you_task;
                }
                self.is_refreshing = true;
                load_board_initial(
                    scoped_repo,
                    tab_id,
                    board_code,
                    *page,
                    self.settings.effective_auto_refresh_stale_boards_mins(),
                )
            }
            TabKind::View(
                route @ ChanRoute::Thread {
                    board_code,
                    thread_no,
                    ..
                },
            ) => {
                let site_id = self.route_site_id(route);
                let clean_key = (
                    site_id,
                    board_code.trim_matches('/').to_lowercase(),
                    *thread_no,
                );
                if self.pending_post_url_lookups.remove(&clean_key) {
                    self.is_refreshing = true;
                    return fetch_thread_from_post_url(scoped_repo, tab_id, board_code, *thread_no);
                }
                if let Some(existing_thread) =
                    tabs.entry_or_default(tab_id, is_private).thread_data().cloned()
                {
                    let you_task =
                        self.request_you_posts_for_tab_kind(tabs, topo, out, tab_id, tab_kind);
                    self.sync_loaded_thread_tab_title(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        board_code,
                        *thread_no,
                        &existing_thread,
                    );
                    let state = tabs.entry_or_default(tab_id, is_private);
                    state.set_show_archive_subposts(self.settings.show_archive_subposts);
                    self.is_refreshing = false;
                    let pending_target = state.take_pending_target_post();
                    let found_idx = pending_target.and_then(|target_post| {
                        state
                            .thread_data()
                            .and_then(|t| t.find_post_with_index(target_post))
                            .map(|(idx, _)| (target_post, idx))
                    });
                    if let Some((target_post, idx)) = found_idx {
                        state.focus_item(idx);
                        let tr = state.focus_and_align_post_body(tab_kind, target_post, None, false);
                        if let Some(op) = tr.scroll {
                            out.scroll_intents.push(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Thread,
                                op,
                            });
                        }
                        return you_task;
                    }
                    let op = if state.take_pending_snap_bottom_on_activate() {
                        ScrollOp::SnapBottom
                    } else {
                        ScrollOp::ScrollToY(state.scroll_y())
                    };
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Thread,
                        op,
                    });
                    return you_task;
                }
                tabs.entry_or_default(tab_id, is_private)
                    .set_show_archive_subposts(self.settings.show_archive_subposts);
                self.is_refreshing = true;
                load_thread_initial(scoped_repo, tab_id, board_code, *thread_no)
            }
            TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                if tabs.get(tab_id).is_some_and(|s| s.catalog_data().is_some()) {
                    let you_task =
                        self.request_you_posts_for_tab_kind(tabs, topo, out, tab_id, tab_kind);
                    self.is_refreshing = false;
                    let scroll_y = tabs.entry_or_default(tab_id, is_private).scroll_y();
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Catalog,
                        op: ScrollOp::ScrollToY(scroll_y),
                    });
                    return you_task;
                }
                self.is_refreshing = true;
                load_catalog_initial(
                    scoped_repo,
                    tab_id,
                    board_code,
                    self.settings.effective_auto_refresh_stale_boards_mins(),
                )
            }
            TabKind::Container => {
                let all_loaded_in_memory =
                    self.rebuild_container_merged_posts(tabs, topo, out, tab_id);
                if all_loaded_in_memory {
                    self.is_refreshing = false;
                    let scroll_y = tabs.get(tab_id).map(|s| s.scroll_y()).unwrap_or(0.0);
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Container,
                        op: ScrollOp::ScrollToY(scroll_y),
                    });
                    return PluginTask::none();
                }
                self.is_refreshing = true;
                let children = Self::collect_child_threads(topo, tab_id);
                let mut in_ram = HashMap::new();
                for child in &children {
                    if let Some(t) = tabs
                        .get(child.tab_id)
                        .and_then(|s| s.thread_data().cloned())
                    {
                        in_ram.insert(child.tab_id, t);
                    }
                }
                load_container_initial(scoped_repo, tab_id, children, in_ram)
            }
            TabKind::View(ChanRoute::Archive { board_code, site }) => {
                let state = tabs.entry_or_default(tab_id, is_private);
                if state.archive_threads().is_some() {
                    self.is_refreshing = false;
                    let scroll_y = state.scroll_y();
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Archive,
                        op: ScrollOp::ScrollToY(scroll_y),
                    });
                    return PluginTask::none();
                }
                self.is_refreshing = true;
                fetch_archive_threads_filtered(
                    self.repo.maintenance(),
                    tab_id,
                    site.clone(),
                    board_code.clone(),
                )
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
        let site_id = self.tab_site_id(topo, topo.active_tab);
        self.open_child_thread_tab_from_site(
            topo.active_tab,
            site_id,
            out,
            board_code,
            thread_no,
            title,
        )
    }

    #[allow(dead_code)]
    pub(crate) fn open_child_thread_tab_from(
        &self,
        parent_id: Option<TabId>,
        out: &mut ChanOutcome,
        board_code: String,
        thread_no: u64,
        title: String,
    ) -> PluginTask<Message> {
        self.open_child_thread_tab_from_site(
            parent_id,
            self.settings.site_registry.default_site.clone(),
            out,
            board_code,
            thread_no,
            title,
        )
    }

    pub(crate) fn open_child_thread_tab_from_site(
        &self,
        parent_id: Option<TabId>,
        site_id: crate::model::api::SiteId,
        out: &mut ChanOutcome,
        board_code: String,
        thread_no: u64,
        title: String,
    ) -> PluginTask<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let formatted_title = self.format_site_tab_title(&site_id, &title);
        out.nav_actions.push((
            parent_id,
            NavAction::FocusOrOpen {
                route: ChanRoute::Thread {
                    board_code: clean_board,
                    thread_no,
                    title: title.clone(),
                    site: site_id.as_str().to_string(),
                },
                title: formatted_title,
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
        let parent_id = topo.active_tab;
        let site_id = self.tab_site_id(topo, parent_id);
        self.open_child_thread_tab_in_background_from_site(
            parent_id,
            site_id,
            out,
            board_code,
            thread_no,
            title,
        )
    }

    pub(crate) fn open_child_thread_tab_in_background_from_site(
        &self,
        parent_id: Option<TabId>,
        site_id: crate::model::api::SiteId,
        out: &mut ChanOutcome,
        board_code: String,
        thread_no: u64,
        title: String,
    ) -> PluginTask<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let formatted_title = self.format_site_tab_title(&site_id, &title);
        out.nav_actions.push((
            parent_id,
            NavAction::FocusOrOpen {
                route: ChanRoute::Thread {
                    board_code: clean_board,
                    thread_no,
                    title: title.clone(),
                    site: site_id.as_str().to_string(),
                },
                title: formatted_title,
                focus: false,
            },
        ));
        PluginTask::none()
    }

    pub(crate) fn open_private_child_thread_tab(
        &self,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        board_code: String,
        thread_no: u64,
        title: String,
        focus: bool,
    ) -> PluginTask<Message> {
        let parent_id = topo.active_tab;
        let site_id = self.tab_site_id(topo, parent_id);
        self.open_private_child_thread_tab_from_site(
            parent_id,
            site_id,
            out,
            board_code,
            thread_no,
            title,
            focus,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open_private_child_thread_tab_from_site(
        &self,
        parent_id: Option<TabId>,
        site_id: crate::model::api::SiteId,
        out: &mut ChanOutcome,
        board_code: String,
        thread_no: u64,
        title: String,
        focus: bool,
    ) -> PluginTask<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let formatted_title = self.format_site_tab_title(&site_id, &title);
        out.private_nav_actions.push((
            parent_id,
            NavAction::FocusOrOpen {
                route: ChanRoute::Thread {
                    board_code: clean_board,
                    thread_no,
                    title: title.clone(),
                    site: site_id.as_str().to_string(),
                },
                title: formatted_title,
                focus,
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open_cross_thread_tab_for_site(
        &mut self,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        source_tab_id: Option<TabId>,
        explicit_site: Option<crate::model::api::SiteId>,
        board_code: String,
        thread_no: u64,
        post_no: Option<u64>,
    ) -> PluginTask<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let target_post = post_no.unwrap_or(thread_no);
        let effective_src = source_tab_id.or(topo.active_tab);
        let site_id = explicit_site.unwrap_or_else(|| self.tab_site_id(topo, effective_src));
        let sibling_parent_id = effective_src.and_then(|id| topo.tab_parent(id));
        let src_is_private = effective_src.is_some_and(|id| topo.is_tab_private(id));
        let base_title = (!src_is_private)
            .then(|| {
                self.repo
                    .get_public_cross_thread_for_site(&site_id, &clean_board, thread_no)
            })
            .flatten()
            .map(|t| t.default_tab_title(&clean_board, thread_no))
            .unwrap_or_else(|| format!("/{}/ - #{}", clean_board, thread_no));
        let formatted_title = self.format_site_tab_title(&site_id, &base_title);
        self.pending_route_target_posts.insert(
            (site_id.clone(), clean_board.clone(), thread_no),
            target_post,
        );
        out.nav_actions.push((
            sibling_parent_id,
            NavAction::FocusOrOpen {
                route: ChanRoute::Thread {
                    board_code: clean_board,
                    thread_no,
                    title: base_title,
                    site: site_id.as_str().to_string(),
                },
                title: formatted_title,
                focus: true,
            },
        ));
        PluginTask::none()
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
        self.open_cross_thread_tab_for_site(
            topo,
            out,
            source_tab_id,
            None,
            board_code,
            thread_no,
            post_no,
        )
    }

    pub(crate) fn open_cross_board_tab_for_site(
        &self,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        explicit_site: Option<crate::model::api::SiteId>,
        board_code: String,
    ) -> PluginTask<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let site_id = explicit_site.unwrap_or_else(|| self.tab_site_id(topo, topo.active_tab));
        let sibling_parent_id = topo.active_tab.and_then(|id| topo.tab_parent(id));
        let title =
            self.format_site_tab_title(&site_id, &format!("/{}/ - Board", clean_board));
        out.nav_actions.push((
            sibling_parent_id,
            NavAction::OpenNew {
                route: ChanRoute::Board {
                    board_code: clean_board,
                    page: 1,
                    site: site_id.as_str().to_string(),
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
            let scoped_repo = self.scoped_repo_for_tab(tabs, topo, tab_id);
            match &tab_kind {
                TabKind::View(ChanRoute::Board {
                    board_code, page, ..
                }) => {
                    self.is_refreshing = true;
                    if let Some(state) = tabs.get_mut(tab_id) {
                        state.reset_scroll_and_focus();
                    }
                    self.ensure_focused_item_visible_for_kind(tabs, topo, tab_id, &tab_kind);
                    if topo.active_tab == Some(tab_id) {
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Board,
                            op: ScrollOp::ScrollToY(0.0),
                        });
                    }
                    return fetch_board_remote(scoped_repo, tab_id, board_code, *page);
                }
                TabKind::View(
                    route @ ChanRoute::Thread {
                        board_code,
                        thread_no,
                        ..
                    },
                ) => {
                    self.is_refreshing = true;
                    let site_id = self.route_site_id(route);
                    let clean_key = (
                        site_id,
                        board_code.trim_matches('/').to_lowercase(),
                        *thread_no,
                    );
                    if self.pending_post_url_lookups.remove(&clean_key) {
                        return fetch_thread_from_post_url(
                            scoped_repo,
                            tab_id,
                            board_code,
                            *thread_no,
                        );
                    }
                    let (existing_in_ram, explicitly_unarchived) = {
                        let state = tabs.entry_or_default(tab_id, is_private);
                        state.reset_refresh_timer();
                        state.set_is_auto_updating(false);
                        (state.thread_data().cloned(), state.explicitly_unarchived())
                    };
                    return crate::core::tasks::fetch_thread_with_existing_and_opt_out(
                        scoped_repo,
                        existing_in_ram,
                        tab_id,
                        board_code,
                        *thread_no,
                        explicitly_unarchived,
                    );
                }
                TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                    self.is_refreshing = true;
                    if let Some(state) = tabs.get_mut(tab_id) {
                        state.reset_scroll_and_focus();
                    }
                    self.ensure_focused_item_visible_for_kind(tabs, topo, tab_id, &tab_kind);
                    if topo.active_tab == Some(tab_id) {
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Catalog,
                            op: ScrollOp::ScrollToY(0.0),
                        });
                    }
                    return fetch_catalog_remote(scoped_repo, tab_id, board_code);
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
                    return fetch_container_remote(scoped_repo, tab_id, children);
                }
                TabKind::View(ChanRoute::Archive { board_code, site }) => {
                    self.is_refreshing = true;
                    return fetch_archive_threads_filtered(
                        self.repo.maintenance(),
                        tab_id,
                        site.clone(),
                        board_code.clone(),
                    );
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
            let other_repo = self.scoped_repo_for_tab(tabs, topo, other_tid);
            let state = tabs.entry_or_default(other_tid, is_private);
            if state.is_dead() {
                continue;
            }
            state.reset_refresh_timer();
            state.set_is_auto_updating(false);
            let existing_in_ram = state.thread_data().cloned();
            let explicitly_unarchived = state.explicitly_unarchived();
            tasks.push(crate::core::tasks::fetch_thread_with_existing_and_opt_out(
                other_repo,
                existing_in_ram,
                other_tid,
                &b,
                tno,
                explicitly_unarchived,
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
            let tab_repo = self.scoped_repo_for_tab(tabs, topo, tab_id);
            let state = tabs.entry_or_default(tab_id, is_private);
            if state.is_dead() {
                continue;
            }
            state.reset_refresh_timer();
            state.set_is_auto_updating(true);
            let existing_in_ram = state.thread_data().cloned();
            let explicitly_unarchived = state.explicitly_unarchived();
            tasks.push(crate::core::tasks::fetch_thread_auto_update_with_opt_out(
                tab_repo,
                existing_in_ram,
                tab_id,
                &board_code,
                thread_no,
                crate::model::api::RequestPriority::Interactive,
                explicitly_unarchived,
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
