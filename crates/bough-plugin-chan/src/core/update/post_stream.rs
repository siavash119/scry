use std::time::Duration;

use bough_core::{MediaKey, NavAction, PluginTabStore, TabBadge};
use bough_runtime::{
    CrossUrlMode, CrossUrlRequest, GifAnimation, MediaStore, PluginTask, ScrollAlignMode,
    ScrollIntent, ScrollOp, ScrollSlot, StreamScrollerKind,
};

use crate::core::geometry::clamp_focus_to_viewport_headless;
use crate::core::message::{Message, PostStreamMessage, QuickReplyMessage};
use crate::core::screenshot::ChanScreenshotJob;
use crate::core::tasks::{download_thread_post_original, open_resolved_chan_media_in_player};
use crate::core::{ChanCore, ChanOutcome, ChanTopology, TabSession, ViewSyncHint};
use crate::model::api::Thread;
use crate::model::api::post::QuoteTarget;
use crate::model::command::AppCommand;
use crate::model::session::{NavTarget, ScreenshotScope};
use crate::model::tab::{ChanRoute, TabId, TabKind};

pub(crate) fn build_chan_badge(unread: usize, unread_you: usize, is_dead: bool) -> TabBadge {
    let effective_you = if unread > 0 { unread_you } else { 0 };
    TabBadge {
        primary_count: unread,
        highlight_count: effective_you,
        highlight_label: (effective_you > 0).then(|| "(You)".to_string()),
        alert_label: is_dead.then(|| "404".to_string()),
    }
}

impl ChanCore {
    pub(crate) fn is_placeholder_thread_tab_title(
        current_title: &str,
        board_code: &str,
        thread_no: u64,
    ) -> bool {
        let trimmed = current_title.trim();
        if trimmed.is_empty() {
            return true;
        }
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let p1 = format!("/{clean_board}/ - #{thread_no}");
        let p2 = format!("/{clean_board}/ - Thread #{thread_no}");
        let p3 = format!("/{clean_board}/thread/{thread_no}");
        let p4 = format!("/{clean_board}/{thread_no}");
        trimmed.eq_ignore_ascii_case(&p1)
            || trimmed.eq_ignore_ascii_case(&p2)
            || trimmed.eq_ignore_ascii_case(&p3)
            || trimmed.eq_ignore_ascii_case(&p4)
    }

    pub(crate) fn sync_loaded_thread_tab_title(
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        board_code: &str,
        thread_no: u64,
        thread: &Thread,
    ) {
        let Some(cur) = topo.tab_title(tab_id) else {
            return;
        };
        let matches_last_auto = tabs
            .get(tab_id)
            .and_then(|s| s.last_auto_thread_title())
            .is_some_and(|auto| auto == cur);
        if !matches_last_auto
            && !Self::is_placeholder_thread_tab_title(cur, board_code, thread_no)
        {
            return;
        }
        let is_private = topo.is_tab_private(tab_id) || tabs.is_tab_private(tab_id);
        let next_title = thread.default_tab_title(board_code, thread_no);
        tabs.entry_or_default(tab_id, is_private)
            .set_last_auto_thread_title(Some(next_title.clone()));
        if next_title != cur {
            out.title_updates.push((tab_id, next_title));
        }
    }

    pub(crate) fn sync_tab_unread_badges(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
    ) {
        let Some(state) = tabs.get(tab_id) else {
            return;
        };
        let effective_dead = Self::is_tab_dead(topo, tab_id) || state.is_dead();
        let badge = build_chan_badge(state.unread_count, state.unread_you_count, effective_dead);
        out.badge_updates.push((tab_id, badge));
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_prepared_thread_fetch_result(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        expected_board: &str,
        expected_route_thread_no: u64,
        actual_thread_no: u64,
        result: Result<
            crate::core::message::PreparedThreadData,
            crate::core::message::PreparedThreadError,
        >,
        is_auto_update: bool,
    ) -> PluginTask<Message> {
        let route_matches = match Self::tab_kind(topo, tab_id) {
            Some(TabKind::View(ChanRoute::Thread {
                board_code: ref cur_b,
                thread_no: cur_t,
                ..
            })) => {
                crate::model::archive_store::ArchiveStore::clean_board(cur_b)
                    == crate::model::archive_store::ArchiveStore::clean_board(expected_board)
                    && cur_t == expected_route_thread_no
            }
            None => {
                if !is_auto_update {
                    self.is_refreshing = false;
                }
                false
            }
            _ => false,
        };
        if !route_matches {
            return PluginTask::none();
        }

        if !is_auto_update {
            self.is_refreshing = false;
        }
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        match result {
            Ok(prepared) => {
                let remote_thread = tabs
                    .get(tab_id)
                    .map(|s| s.merge_in_flight_ghost_posts(prepared.thread.clone()))
                    .unwrap_or(prepared.thread);
                if !is_private {
                    let arc_t = std::sync::Arc::new(remote_thread.clone());
                    self.index_public_thread(expected_board, actual_thread_no, &arc_t);
                }
                self.apply_prepared_single_board_you_posts(
                    tabs,
                    topo,
                    out,
                    tab_id,
                    expected_board,
                    prepared.board_you_posts,
                );
                let is_active = topo.active_tab == Some(tab_id);
                let node_unread = Self::tab_unread_count(topo, tab_id);

                let (target_post, is_initial_load, loaded_for_title) = {
                    let state = tabs.entry_or_default(tab_id, is_private);
                    state.cf_challenge = None;
                    state.show_archive_subposts = self.settings.show_archive_subposts;
                    let (_is_dead, _unread, target_post, is_initial_load) =
                        state.apply_loaded_thread(remote_thread, is_active, node_unread);
                    (target_post, is_initial_load, state.thread_data().cloned())
                };
                self.settings_state.sync_cookies(&self.cookie_store);
                if let Some(loaded_thread) = loaded_for_title.as_ref() {
                    Self::sync_loaded_thread_tab_title(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        expected_board,
                        actual_thread_no,
                        loaded_thread,
                    );
                }
                self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });

                let mut affected_containers = Vec::new();
                for (cid, state) in tabs.iter_live_mut() {
                    if state.merged_container_thread_ids().contains(&tab_id) {
                        state.clear_merged_container_thread_ids();
                        affected_containers.push(cid);
                    }
                }
                if let Some(active_cid) = topo
                    .active_tab
                    .filter(|cid| affected_containers.contains(cid))
                {
                    let _ = self.rebuild_container_merged_posts(tabs, topo, out, active_cid);
                }

                self.sync_tab_unread_badges(tabs, topo, out, tab_id);

                if !is_auto_update
                    && let Some(item_no) = target_post
                {
                    if let Some(state) = tabs.get_mut(tab_id) {
                        state.set_pending_scroll_realign_nav(Some(NavTarget::FocusPostBody {
                            item_no,
                            nested_path: None,
                            is_down: false,
                        }));
                    }
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Thread,
                        op: ScrollOp::AlignItem {
                            item_key: item_no,
                            sub_path: None,
                            slot: ScrollSlot::Body,
                            mode: ScrollAlignMode::FocusStep { is_down: false },
                        },
                    });
                    return PluginTask::none();
                }

                self.ensure_focused_item_visible(tabs, topo, tab_id);

                if !is_auto_update && is_initial_load {
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Thread,
                        op: ScrollOp::ScrollToY(0.0),
                    });
                }
            }
            Err(prepared_err) => {
                if let crate::model::api::ChanTaskError::CloudflareChallenge {
                    domain,
                    url,
                    message,
                } = prepared_err.error
                {
                    let state = tabs.entry_or_default(tab_id, is_private);
                    state.set_is_auto_updating(false);
                    state.reset_refresh_timer();
                    state.cf_challenge = Some(crate::model::session::CloudflareChallengeBanner {
                        domain,
                        url,
                        message,
                    });
                    self.settings_state.sync_cookies(&self.cookie_store);
                    self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                    self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
                    return PluginTask::none();
                }

                let is_404 = prepared_err.error.is_not_found();
                let mut cached_for_title = None;
                let mut fallback_you = None;
                {
                    let state = tabs.entry_or_default(tab_id, is_private);
                    state.set_is_auto_updating(false);
                    state.reset_refresh_timer();
                    if is_404 {
                        state.mark_dead();
                        if !is_private
                            && state.thread_data().is_none()
                            && let Some(cached_prep) = prepared_err.fallback_cached
                        {
                            self.client.download_thread_media(
                                Some(&self.archive),
                                expected_board,
                                &cached_prep.thread,
                            );
                            cached_for_title = Some(cached_prep.thread.clone());
                            fallback_you = cached_prep.board_you_posts;
                            state.set_thread_data(Some(cached_prep.thread));
                            self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                        }
                    }
                }
                if fallback_you.is_some() {
                    self.apply_prepared_single_board_you_posts(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        expected_board,
                        fallback_you,
                    );
                }
                if let Some(cached_thread) = cached_for_title {
                    Self::sync_loaded_thread_tab_title(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        expected_board,
                        actual_thread_no,
                        &cached_thread,
                    );
                }
                if is_404 {
                    self.sync_tab_unread_badges(tabs, topo, out, tab_id);
                }
            }
        }
        PluginTask::none()
    }

    pub(crate) fn apply_thread_fetch_result(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        result: Result<Thread, crate::model::api::ChanTaskError>,
        is_auto_update: bool,
    ) -> PluginTask<Message> {
        if !is_auto_update {
            self.is_refreshing = false;
        }
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        match result {
            Ok(remote_thread) => {
                if let Some(TabKind::View(ChanRoute::Thread {
                    board_code,
                    thread_no,
                    ..
                })) = Self::tab_kind(topo, tab_id)
                {
                    if !is_private {
                        let arc_t = std::sync::Arc::new(remote_thread.clone());
                        self.index_public_thread(&board_code, thread_no, &arc_t);
                    }
                    if let Some(store) = self.archive_for_tab(tabs, topo, tab_id) {
                        for post in &remote_thread.posts {
                            if post.has_file() {
                                let _ = store.resolve_thread_thumbnail(&board_code, thread_no, post);
                            }
                        }
                    }
                }
                self.load_you_posts_for_tab(tabs, topo, out, tab_id);
                let is_active = topo.active_tab == Some(tab_id);
                let node_unread = Self::tab_unread_count(topo, tab_id);

                let (target_post, is_initial_load, loaded_for_title) = {
                    let state = tabs.entry_or_default(tab_id, is_private);
                    state.cf_challenge = None;
                    state.show_archive_subposts = self.settings.show_archive_subposts;
                    let (_is_dead, _unread, target_post, is_initial_load) =
                        state.apply_loaded_thread(remote_thread, is_active, node_unread);
                    (target_post, is_initial_load, state.thread_data().cloned())
                };
                self.settings_state.sync_cookies(&self.cookie_store);
                if let (
                    Some(TabKind::View(ChanRoute::Thread {
                        board_code,
                        thread_no,
                        ..
                    })),
                    Some(loaded_thread),
                ) = (Self::tab_kind(topo, tab_id), loaded_for_title.as_ref())
                {
                    Self::sync_loaded_thread_tab_title(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        &board_code,
                        thread_no,
                        loaded_thread,
                    );
                }
                self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });

                let mut affected_containers = Vec::new();
                for (cid, state) in tabs.iter_live_mut() {
                    if state.merged_container_thread_ids().contains(&tab_id) {
                        state.clear_merged_container_thread_ids();
                        affected_containers.push(cid);
                    }
                }
                if let Some(active_cid) = topo
                    .active_tab
                    .filter(|cid| affected_containers.contains(cid))
                {
                    let _ = self.rebuild_container_merged_posts(tabs, topo, out, active_cid);
                }

                self.sync_tab_unread_badges(tabs, topo, out, tab_id);

                if !is_auto_update
                    && let Some(item_no) = target_post
                {
                    if let Some(state) = tabs.get_mut(tab_id) {
                        state.set_pending_scroll_realign_nav(Some(NavTarget::FocusPostBody {
                            item_no,
                            nested_path: None,
                            is_down: false,
                        }));
                    }
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Thread,
                        op: ScrollOp::AlignItem {
                            item_key: item_no,
                            sub_path: None,
                            slot: ScrollSlot::Body,
                            mode: ScrollAlignMode::FocusStep { is_down: false },
                        },
                    });
                    return PluginTask::none();
                }

                self.ensure_focused_item_visible(tabs, topo, tab_id);

                if !is_auto_update && is_initial_load {
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Thread,
                        op: ScrollOp::ScrollToY(0.0),
                    });
                }
            }
            Err(task_err) => {
                if let crate::model::api::ChanTaskError::CloudflareChallenge {
                    domain,
                    url,
                    message,
                } = task_err
                {
                    let state = tabs.entry_or_default(tab_id, is_private);
                    state.set_is_auto_updating(false);
                    state.reset_refresh_timer();
                    state.cf_challenge = Some(crate::model::session::CloudflareChallengeBanner {
                        domain,
                        url,
                        message,
                    });
                    self.settings_state.sync_cookies(&self.cookie_store);
                    self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                    self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
                    return PluginTask::none();
                }

                let fallback_kind = Self::tab_kind(topo, tab_id);
                let (became_404, cached_for_title) = {
                    let state = tabs.entry_or_default(tab_id, is_private);
                    state.set_is_auto_updating(false);
                    state.reset_refresh_timer();
                    if task_err.is_not_found() {
                        state.mark_dead();
                        let mut loaded_cached = None;
                        if !is_private
                            && state.thread_data().is_none()
                            && let Some(TabKind::View(ChanRoute::Thread {
                                board_code,
                                thread_no,
                                ..
                            })) = fallback_kind.as_ref()
                            && let Some(cached_thread) =
                                self.archive.load_thread(board_code, *thread_no)
                        {
                            self.client.download_thread_media(
                                Some(&self.archive),
                                board_code,
                                &cached_thread,
                            );
                            loaded_cached =
                                Some((board_code.clone(), *thread_no, cached_thread.clone()));
                            state.set_thread_data(Some(cached_thread));
                            self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                        }
                        (true, loaded_cached)
                    } else {
                        (false, None)
                    }
                };
                if let Some((b_code, t_no, cached_thread)) = cached_for_title {
                    Self::sync_loaded_thread_tab_title(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        &b_code,
                        t_no,
                        &cached_thread,
                    );
                }
                if became_404 {
                    self.sync_tab_unread_badges(tabs, topo, out, tab_id);
                }
            }
        }
        PluginTask::none()
    }

    pub fn update_thread_unread_count(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
    ) {
        let node_unread = Self::tab_unread_count(topo, tab_id);
        if let Some(state) = tabs.get_mut(tab_id) {
            if state.unread_count == 0 && node_unread > 0 {
                state.unread_count = node_unread;
            }
            let _ = state.update_unread_count();
        } else {
            return;
        }
        self.sync_tab_unread_badges(tabs, topo, out, tab_id);
    }

    pub fn update_container_unread_counts(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        container_id: TabId,
    ) {
        let child_threads = Self::collect_child_threads(topo, container_id);
        let any_child_unread = child_threads.iter().any(|child_info| {
            let child_id = child_info.tab_id;
            let node_unread = Self::tab_unread_count(topo, child_id) > 0
                || Self::tab_unread_you_count(topo, child_id) > 0;
            let state_unread = tabs
                .get(child_id)
                .is_some_and(|s| s.unread_count > 0 || s.unread_you_count > 0);
            node_unread || state_unread
        });
        if !any_child_unread {
            return;
        }

        let Some(progress) = tabs
            .get(container_id)
            .and_then(|s| s.compute_container_unread_progress())
        else {
            return;
        };

        for child_info in child_threads {
            let key = (child_info.board_code.clone(), child_info.thread_no);
            let child_id = child_info.tab_id;
            let child_node_unread = Self::tab_unread_count(topo, child_id);
            let child_node_you = Self::tab_unread_you_count(topo, child_id);
            let child_is_dead = Self::is_tab_dead(topo, child_id)
                || tabs.get(child_id).is_some_and(|s| s.is_dead());
            let container_remaining = progress
                .remaining_in_container
                .get(&key)
                .copied()
                .unwrap_or(0);
            let max_seen_post_no = progress.max_seen_per_thread.get(&key).copied();

            if let Some(child_state) = tabs.get_mut(child_id) {
                let new_unread = child_state.reconcile_child_unread(
                    child_node_unread,
                    max_seen_post_no,
                    container_remaining,
                    progress.is_at_bottom,
                );
                let new_you = child_state.unread_you_count;
                out.badge_updates
                    .push((child_id, build_chan_badge(new_unread, new_you, child_is_dead)));
            } else if max_seen_post_no.is_some() {
                let capped = child_node_unread.min(container_remaining);
                let new_you = if capped == 0 { 0 } else { child_node_you };
                out.badge_updates
                    .push((child_id, build_chan_badge(capped, new_you, child_is_dead)));
            } else if progress.is_at_bottom {
                out.badge_updates
                    .push((child_id, build_chan_badge(0, 0, child_is_dead)));
            }
        }
    }

    pub(crate) fn handle_post_stream_message(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        media: &mut MediaStore,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        msg: PostStreamMessage,
    ) -> PluginTask<Message> {
        let active_id = topo.active_tab;
        let active_kind = active_id.and_then(|id| Self::tab_kind(topo, id));
        let is_container = matches!(active_kind, Some(TabKind::Container));

        match msg {
            PostStreamMessage::ViewModeChanged(mode) => {
                if let Some(id) = active_id {
                    let board_code = match &active_kind {
                        Some(TabKind::View(ChanRoute::Thread { board_code, .. })) => {
                            board_code.as_str()
                        }
                        _ => "",
                    };
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.apply_view_mode(mode, board_code, &self.compiled_filters);
                }
                PluginTask::none()
            }
            PostStreamMessage::FilterChanged(q) => {
                if let Some(id) = active_id {
                    let board_code = match &active_kind {
                        Some(TabKind::View(ChanRoute::Thread { board_code, .. })) => {
                            board_code.as_str()
                        }
                        _ => "",
                    };
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.apply_search_filter(q, board_code, &self.compiled_filters);
                }
                PluginTask::none()
            }
            PostStreamMessage::PostFocused(idx) => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    {
                        let state = tabs.entry_or_default(id, is_private);
                        state.focused_idx = idx;
                        state.set_focused_nested_path(None);
                    }
                    self.push_view_hint(ViewSyncHint::EnsurePostAt {
                        tab_id: id,
                        is_private,
                        idx,
                    });
                    if is_container {
                        self.update_container_unread_counts(tabs, topo, out, id);
                    } else {
                        self.update_thread_unread_count(tabs, topo, out, id);
                    }
                }
                PluginTask::none()
            }
            PostStreamMessage::NestedPostFocused(path) => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    if let Some(&post_no) = path.last() {
                        self.push_view_hint(ViewSyncHint::EnsureNestedPath {
                            tab_id: id,
                            is_private,
                            path: path.clone(),
                            post_no,
                        });
                    }
                    let state = tabs.entry_or_default(id, is_private);
                    state.set_focused_nested_path(Some(path));
                }
                PluginTask::none()
            }
            PostStreamMessage::Scrolled(vp) => {
                if let Some(id) = active_id {
                    let font_scale = self.settings.effective_post_font_scale();
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let (realign_nav, view_mode, changed) = {
                        let state = tabs.entry_or_default(id, is_private);
                        let new_y = vp.scroll_y;
                        let new_content_h = if vp.content_height > 0.0 {
                            vp.content_height
                        } else {
                            state.content_height
                        };
                        let y_unchanged = (state.scroll_y - new_y).abs() < 0.5;
                        let within_deadband = state.stream.is_within_scroll_deadband(
                            new_y,
                            vp.viewport_width,
                            vp.viewport_height,
                            new_content_h,
                        );
                        let suppress_clamp =
                            std::mem::take(&mut state.suppress_next_scroll_focus_clamp)
                                || vp.suppress_focus_clamp;
                        state.scroll_y = new_y;
                        state.viewport_y = vp.viewport_y;
                        state.viewport_height = vp.viewport_height;
                        state.viewport_width = vp.viewport_width;
                        state.content_height = new_content_h;
                        if within_deadband && state.pending_scroll_realign.is_none() {
                            (None, state.view_mode, false)
                        } else {
                            let nav = state
                                .take_pending_scroll_realign_nav()
                                .filter(|_| !suppress_clamp);
                            if !suppress_clamp
                                && !y_unchanged
                                && nav.is_none()
                                && state.pending_scroll_realign.is_none()
                            {
                                if let Some(resolved_idx) = vp.clamped_focused_idx {
                                    if resolved_idx != state.focused_idx {
                                        state.focused_idx = resolved_idx;
                                        state.set_focused_nested_path(None);
                                    }
                                } else if let Some(ref kind) = active_kind {
                                    clamp_focus_to_viewport_headless(
                                        state,
                                        kind,
                                        &self.compiled_filters,
                                        font_scale,
                                        self.settings.post_card_width_mode,
                                        self.settings.effective_post_card_max_width(),
                                    );
                                }
                            }
                            (nav, state.view_mode, true)
                        }
                    };
                    if !changed {
                        return PluginTask::none();
                    }
                    self.push_view_hint(ViewSyncHint::EnsureTab {
                        tab_id: id,
                        is_private,
                    });
                    if is_container {
                        self.update_container_unread_counts(tabs, topo, out, id);
                    } else {
                        self.update_thread_unread_count(tabs, topo, out, id);
                    }
                    if let (Some(kind), Some(nav)) = (active_kind, realign_nav) {
                        return self.scroll_to_nav_target(tabs, topo, out, &kind, view_mode, nav);
                    }
                }
                PluginTask::none()
            }
            PostStreamMessage::JumpToNewPosts => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(AppCommand::JumpToNewPosts),
            ),
            PostStreamMessage::JumpToNextYouReply => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(AppCommand::NavigateNextYouReply),
            ),
            PostStreamMessage::Refresh => self.manual_refresh_active_tab(tabs, topo, out),
            PostStreamMessage::ToggleAutoUpdate => {
                if let Some(id) = active_id
                    && matches!(active_kind, Some(TabKind::View(ChanRoute::Thread { .. })))
                {
                    let global_default = self.settings.auto_update_threads;
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.toggle_auto_update(global_default);
                } else {
                    self.settings.auto_update_threads = !self.settings.auto_update_threads;
                    out.save_settings = true;
                }
                PluginTask::none()
            }
            PostStreamMessage::BackToBoard => {
                if let Some(TabKind::View(ChanRoute::Thread { board_code, .. })) = active_kind {
                    let clean_board = board_code.trim_matches('/').to_lowercase();
                    out.nav_actions.push((
                        None,
                        NavAction::FocusOrOpen {
                            route: ChanRoute::Board {
                                board_code: clean_board.clone(),
                                page: 1,
                                site: self.settings.site.name.clone(),
                            },
                            title: format!("/{}/ - Board", clean_board),
                            focus: true,
                        },
                    ));
                }
                PluginTask::none()
            }
            PostStreamMessage::ToggleExpandMedia(path) => {
                if let (Some(id), Some(kind)) = (active_id, active_kind) {
                    return self.toggle_media_at_path(tabs, topo, id, &kind, path, false);
                }
                PluginTask::none()
            }
            PostStreamMessage::ToggleZoomMedia(path) => {
                if let (Some(id), Some(kind)) = (active_id, active_kind) {
                    return self.toggle_media_zoom_at_path(tabs, topo, id, &kind, path, false);
                }
                PluginTask::none()
            }
            PostStreamMessage::RequestLoadGif(key) => {
                if media.get_gif(&key).is_none() {
                    let priv_bytes = self.client.get_private_media(&key);
                    return PluginTask::perform(
                        async move {
                            let anim = match &key {
                                MediaKey::Ephemeral(_) => match priv_bytes {
                                    Some(bytes) => GifAnimation::from_bytes(&bytes),
                                    None => Err("Missing private GIF bytes".to_string()),
                                },
                                MediaKey::Disk(path) => GifAnimation::load_from_file(path),
                            };
                            (key, anim)
                        },
                        |(key, animation)| Message::GifLoaded { key, animation },
                    );
                }
                PluginTask::none()
            }
            PostStreamMessage::PlayVideo(url) => {
                let _ = self.media_player.play(&url, self.is_sandboxed());
                PluginTask::none()
            }
            PostStreamMessage::StopVideo => PluginTask::none(),
            PostStreamMessage::OpenMediaExternal(post_no) => {
                if let (Some(id), Some(kind)) = (active_id, active_kind) {
                    let is_sandboxed = self.is_sandboxed();
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let post_ctx = tabs
                        .entry_or_default(id, is_private)
                        .post_with_context_by_no(&kind, post_no)
                        .filter(|(p, _, _)| p.has_file());
                    if let Some((post, thread_no, board_code)) = post_ctx {
                        let store = self.archive_for_tab(tabs, topo, id);
                        if let Some(target) =
                            self.client
                                .resolve_thread_media(store, &board_code, thread_no, &post)
                        {
                            let _ = open_resolved_chan_media_in_player(
                                &self.client,
                                &target,
                                is_sandboxed,
                            );
                        } else {
                            let client = self.client.for_tab(is_private);
                            let open_client = client.clone();
                            let store_cloned = store
                                .filter(|s| {
                                    self.settings.auto_archive
                                        || s.find_thread_dir(&board_code, thread_no).is_some()
                                })
                                .cloned();
                            let op_time = self.op_time_for_tab(tabs, id, post.time);
                            return PluginTask::perform(
                                download_thread_post_original(
                                    client,
                                    store_cloned,
                                    board_code,
                                    thread_no,
                                    op_time,
                                    post,
                                ),
                                move |(p_no, result)| {
                                    if let Ok(key) = &result {
                                        let _ = open_resolved_chan_media_in_player(
                                            &open_client,
                                            key,
                                            is_sandboxed,
                                        );
                                    }
                                    Message::OriginalMediaDownloaded {
                                        tab_id: id,
                                        post_no: p_no,
                                        result,
                                    }
                                },
                            );
                        }
                    }
                }
                PluginTask::none()
            }
            PostStreamMessage::SelectPostAndSwitchView { post_no, mode } => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.view_mode = mode;
                    if state.jump_to_local_post(post_no).is_some() {
                        state.set_pending_scroll_target(post_no);
                    }
                }
                PluginTask::none()
            }
            PostStreamMessage::CloseOverlay => {
                if let Some(id) = active_id
                    && let Some(state) = tabs.get_mut(id)
                {
                    state.stream.clear_expanded_media();
                }
                PluginTask::none()
            }
            PostStreamMessage::BacklinkClicked(_) => PluginTask::none(),
            PostStreamMessage::OpenThread {
                board_code,
                thread_no,
                post_no,
            } => self.open_cross_thread_tab(topo, out, board_code, thread_no, Some(post_no)),
            PostStreamMessage::QuoteLeftClicked { path, target } => {
                let Some(id) = active_id else {
                    return PluginTask::none();
                };
                let kind = active_kind.unwrap_or(TabKind::Blank);
                let is_private = self.is_tab_private(tabs, topo, id);

                // Direct unnest of an already-nested child key (e.g. clicking "✕" on local or cross-thread card)
                if let QuoteTarget::Local(quoted_no) = target
                    && (crate::model::api::post::is_cross_thread_child_key(quoted_no)
                        || tabs
                            .get(id)
                            .is_some_and(|s| s.nested_quotes.contains(&(path.clone(), quoted_no))))
                {
                    let state = tabs.entry_or_default(id, is_private);
                    state.toggle_quote_at_path(path, quoted_no);
                    self.push_view_hint(ViewSyncHint::EnsureTab {
                        tab_id: id,
                        is_private,
                    });
                    self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(id));
                    return PluginTask::none();
                }

                let resolved = self.resolve_quote_for_tab_path(tabs, id, &kind, &path, &target);
                match resolved {
                    crate::model::api::post::ResolvedQuote::Local(quoted_no) => {
                        let state = tabs.entry_or_default(id, is_private);
                        state.toggle_quote_at_path(path, quoted_no);
                        self.push_view_hint(ViewSyncHint::EnsureTab {
                            tab_id: id,
                            is_private,
                        });
                        PluginTask::none()
                    }
                    crate::model::api::post::ResolvedQuote::CrossThread {
                        board_code,
                        thread_no,
                        post_key,
                    } => {
                        let child_key = crate::model::api::post::encode_cross_thread_child_key(
                            &board_code,
                            post_key,
                        );
                        let newly_expanded = tabs
                            .entry_or_default(id, is_private)
                            .toggle_quote_at_path(path, child_key);
                        self.push_view_hint(ViewSyncHint::EnsureTab {
                            tab_id: id,
                            is_private,
                        });
                        self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(id));
                        if newly_expanded {
                            self.request_cross_quote_resolution(
                                tabs,
                                topo,
                                id,
                                board_code,
                                thread_no,
                                post_key,
                                crate::model::api::RequestPriority::Interactive,
                            )
                        } else {
                            PluginTask::none()
                        }
                    }
                    crate::model::api::post::ResolvedQuote::CrossBoard(board_code) => {
                        self.open_cross_board_tab(topo, out, board_code)
                    }
                    crate::model::api::post::ResolvedQuote::Url(url) => {
                        out.cross_url_actions.push(CrossUrlRequest {
                            source_tab: active_id,
                            url,
                            mode: CrossUrlMode::OpenChild,
                        });
                        PluginTask::none()
                    }
                }
            }
            PostStreamMessage::QuoteRightClicked { target } => self.handle_post_stream_message(
                tabs,
                media,
                topo,
                out,
                PostStreamMessage::QuoteRightClickedAt {
                    path: Vec::new(),
                    target,
                },
            ),
            PostStreamMessage::QuoteRightClickedAt { path, target } => {
                let Some(id) = active_id else {
                    return PluginTask::none();
                };
                let kind = active_kind.unwrap_or(TabKind::Blank);
                let is_private = self.is_tab_private(tabs, topo, id);
                let resolved = self.resolve_quote_for_tab_path(tabs, id, &kind, &path, &target);
                match resolved {
                    crate::model::api::post::ResolvedQuote::Local(quoted_no) => {
                        let nav_opt = {
                            let state = tabs.entry_or_default(id, is_private);
                            state.jump_to_local_post(quoted_no).map(|_| {
                                (
                                    NavTarget::FocusCard {
                                        item_no: quoted_no,
                                        nested_path: None,
                                        is_down: false,
                                    },
                                    state.view_mode,
                                )
                            })
                        };
                        if let Some((nav, view_mode)) = nav_opt {
                            return self.scroll_to_nav_target(tabs, topo, out, &kind, view_mode, nav);
                        }
                        PluginTask::none()
                    }
                    crate::model::api::post::ResolvedQuote::CrossThread {
                        board_code,
                        thread_no,
                        post_key,
                    } => {
                        let clean_board = crate::model::archive_store::ArchiveStore::clean_board(&board_code);
                        let raw_no = crate::model::api::post::decode_archive_subpost_key(post_key)
                            .map(|(n, _)| n)
                            .unwrap_or(post_key);
                        let known_t = thread_no
                            .filter(|&t| t > 0)
                            .or_else(|| {
                                tabs.get(id).and_then(|s| {
                                    s.cross_threads.iter().find_map(|((b, t), th)| {
                                        (b == &clean_board && th.find_post(post_key).is_some())
                                            .then_some(*t)
                                    })
                                })
                            })
                            .or_else(|| {
                                (!is_private)
                                    .then(|| {
                                        self.public_post_to_thread
                                            .get(&(clean_board.clone(), raw_no))
                                            .copied()
                                            .or_else(|| {
                                                topo.open_tabs().into_iter().find_map(|open| {
                                                    if open.is_private {
                                                        return None;
                                                    }
                                                    if let crate::model::tab::ChanRoute::Thread {
                                                        board_code: ref b,
                                                        thread_no: open_t,
                                                        ..
                                                    } = *open.route
                                                        && b.eq_ignore_ascii_case(&clean_board)
                                                        && tabs
                                                            .get(open.tab_id)
                                                            .and_then(|s| s.thread_data())
                                                            .is_some_and(|td| {
                                                                td.find_post(post_key).is_some()
                                                            })
                                                    {
                                                        Some(open_t)
                                                    } else {
                                                        None
                                                    }
                                                })
                                            })
                                    })
                                    .flatten()
                            });
                        if let Some(t_no) = known_t {
                            self.open_cross_thread_tab(topo, out, clean_board, t_no, Some(post_key))
                        } else {
                            crate::core::tasks::resolve_cross_thread_right_click(
                                self.client.for_tab(is_private),
                                (!is_private).then(|| self.archive.clone()),
                                id,
                                clean_board,
                                post_key,
                            )
                        }
                    }
                    crate::model::api::post::ResolvedQuote::CrossBoard(board_code) => {
                        self.open_cross_board_tab(topo, out, board_code)
                    }
                    crate::model::api::post::ResolvedQuote::Url(url) => {
                        out.cross_url_actions.push(CrossUrlRequest {
                            source_tab: active_id,
                            url,
                            mode: CrossUrlMode::OpenChild,
                        });
                        PluginTask::none()
                    }
                }
            }
            PostStreamMessage::ToggleQuickReply => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(AppCommand::ToggleQuickReply),
            ),
            PostStreamMessage::QuotePost(post_no) => self.handle_quick_reply_message(
                tabs,
                topo,
                out,
                QuickReplyMessage::QuotePost(post_no),
            ),
            PostStreamMessage::QuotePostInThread {
                board_code,
                thread_no,
                post_no,
            } => self.handle_quick_reply_message(
                tabs,
                topo,
                out,
                QuickReplyMessage::QuotePostWithContext {
                    board_code,
                    thread_no,
                    post_no,
                },
            ),
            PostStreamMessage::TogglePostYou(post_no) => {
                if let Some(id) = active_id {
                    self.toggle_post_you_on_tab(tabs, topo, out, id, post_no);
                }
                PluginTask::none()
            }
            PostStreamMessage::OpenDeletePost(post_no) => self.handle_quick_reply_message(
                tabs,
                topo,
                out,
                QuickReplyMessage::OpenDeleteConfirm {
                    post_no,
                    board_code: String::new(),
                    has_file: false,
                },
            ),
            PostStreamMessage::QuickReply(qr_msg) => {
                self.handle_quick_reply_message(tabs, topo, out, qr_msg)
            }
            PostStreamMessage::ToggleSelectPost(post_no) => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.toggle_post_selection(post_no);
                    if let Some(ref kind) = active_kind {
                        state.ensure_focused_visible(kind, &self.compiled_filters);
                    }
                }
                PluginTask::none()
            }
            PostStreamMessage::ClearSelectedPosts => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.clear_post_selection();
                    if let Some(ref kind) = active_kind {
                        state.ensure_focused_visible(kind, &self.compiled_filters);
                    }
                }
                PluginTask::none()
            }
            PostStreamMessage::ScreenshotSelectedPosts => {
                self.trigger_active_screenshot(tabs, topo, out, ScreenshotScope::SelectedOrFocused)
            }
            PostStreamMessage::ScreenshotThread => {
                self.trigger_active_screenshot(tabs, topo, out, ScreenshotScope::EntireThread)
            }
            PostStreamMessage::CfOpenInBrowser { url } => {
                out.cross_url_actions.push(CrossUrlRequest {
                    source_tab: active_id,
                    url,
                    mode: CrossUrlMode::ForceExternal,
                });
                PluginTask::none()
            }
            PostStreamMessage::CfRetry { cross_child_key } => {
                let Some(id) = active_id else {
                    return PluginTask::none();
                };
                self.trigger_cf_retry(tabs, topo, out, id, cross_child_key)
            }
            PostStreamMessage::CfPasteFromClipboard { cross_child_key } => {
                let Some(id) = active_id else {
                    return PluginTask::none();
                };
                let domain = cross_child_key
                    .and_then(|ck| {
                        tabs.get(id)
                            .and_then(|s| s.cross_quote_states.get(&ck))
                            .and_then(|cs| match cs {
                                crate::model::session::CrossQuoteState::CloudflareChallenge {
                                    domain,
                                    ..
                                } => Some(domain.clone()),
                                _ => None,
                            })
                    })
                    .or_else(|| {
                        tabs.get(id)
                            .and_then(|s| s.cf_challenge.as_ref())
                            .map(|c| c.domain.clone())
                    })
                    .unwrap_or_else(|| self.settings.site.primary_cookie_domain());
                out.clipboard_reads.push(bough_runtime::ClipboardReadRequest::new(
                    bough_runtime::ClipboardReadKind::Text,
                    move |data| Message::CfClipboardRead {
                        tab_id: id,
                        cross_child_key,
                        domain: domain.clone(),
                        text: data.text,
                    },
                ));
                PluginTask::none()
            }
            PostStreamMessage::CfImportFromBrowser { cross_child_key } => {
                let Some(id) = active_id else {
                    return PluginTask::none();
                };
                self.sync_cookie_and_privacy_to_client();
                let is_private = self.is_tab_private(tabs, topo, id);
                if self.is_sandboxed() || !self.sandbox_browser_dirs.is_empty() {
                    let report = self.cookie_store.import_browser_dirs_for_domain(
                        &self.sandbox_browser_dirs,
                        None,
                        is_private,
                    );
                    if !is_private && report.imported_count > 0 {
                        self.cookie_store.save_nonblocking(self.is_sandboxed());
                    }
                    self.settings_state.sync_cookies(&self.cookie_store);
                    self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(id));
                    if report.imported_count > 0 {
                        return self.trigger_cf_retry(tabs, topo, out, id, cross_child_key);
                    }
                    return PluginTask::none();
                }
                let specs = self.cookie_store.domain_specs_for_target(None);
                PluginTask::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            bough_runtime::import_from_local_browsers(&specs, false)
                        })
                        .await
                        .unwrap_or_default()
                    },
                    move |report| Message::CfBrowserCookiesImported {
                        tab_id: id,
                        cross_child_key,
                        report,
                    },
                )
            }
        }
    }

    pub(crate) fn enqueue_screenshot_job(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        mut job: ChanScreenshotJob,
        out: &mut ChanOutcome,
    ) {
        let seq = self.next_screenshot_seq;
        self.next_screenshot_seq = self.next_screenshot_seq.saturating_add(1);
        let tab_id = job.tab_id;
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        if is_private {
            job.save_dest = None;
        }
        let private_epoch_snapshot = self
            .private_screenshot_epoch
            .load(std::sync::atomic::Ordering::Acquire);
        let epoch_ref = std::sync::Arc::clone(&self.private_screenshot_epoch);
        let filename = job.plan.filename.clone();
        let copy_to_clipboard = job.copy_to_clipboard;
        if let Some(state) = tabs.get_mut(tab_id) {
            state.latest_screenshot_seq = seq;
        }
        if !is_private && copy_to_clipboard {
            self.latest_clipboard_screenshot_seq = seq;
        }
        let job_for_persist = job.clone();
        out.screenshot_requests
            .push(bough_runtime::PluginScreenshotRequest::new(
                Some(tab_id),
                job,
                move |raw_res| {
                    if is_private
                        && epoch_ref.load(std::sync::atomic::Ordering::Acquire)
                            != private_epoch_snapshot
                    {
                        return Message::SequenceScreenshotCompleted {
                            tab_id,
                            seq,
                            is_private: true,
                            private_epoch_snapshot,
                            cancelled_by_epoch: true,
                            filename,
                            copy_to_clipboard,
                            result: Err("Private session closed".to_string()),
                        };
                    }
                    let result = raw_res.and_then(|raw| job_for_persist.persist_rendered(raw));
                    Message::SequenceScreenshotCompleted {
                        tab_id,
                        seq,
                        is_private,
                        private_epoch_snapshot,
                        cancelled_by_epoch: false,
                        filename,
                        copy_to_clipboard,
                        result,
                    }
                },
            ));
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_screenshot_completed(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        out: &mut ChanOutcome,
        tab_id: bough_core::TabId,
        seq: Option<u64>,
        is_private: bool,
        private_epoch_snapshot: u64,
        cancelled_by_epoch: bool,
        filename: String,
        copy_to_clipboard: bool,
        result: Result<crate::core::screenshot::RenderedScreenshot, String>,
    ) -> PluginTask<Message> {
        if is_private {
            let current_epoch = self
                .private_screenshot_epoch
                .load(std::sync::atomic::Ordering::Acquire);
            if cancelled_by_epoch
                || private_epoch_snapshot != current_epoch
                || !tabs.contains_live(tab_id)
            {
                if let Some(state) = tabs.get_mut(tab_id)
                    && seq.is_none_or(|s| s >= state.latest_screenshot_seq)
                    && state.screenshot_status.as_deref() == Some("⏳ Capturing screenshot...")
                {
                    state.set_screenshot_status(None);
                }
                return PluginTask::none();
            }
        }

        let mut status_updated = false;
        match result {
            Ok(rendered) => {
                if let Some(state) = tabs.get_mut(tab_id)
                    && seq.is_none_or(|s| s >= state.latest_screenshot_seq)
                {
                    if let Some(s) = seq {
                        state.latest_screenshot_seq = s;
                    }
                    let status = match (rendered.saved_path.is_some(), copy_to_clipboard) {
                        (true, true) => Some(format!("📸 Saved & Copied ({})", filename)),
                        (true, false) => Some(format!("📸 Saved {}", filename)),
                        (false, true) => Some("📸 Copied to clipboard".to_string()),
                        (false, false) => None,
                    };
                    state.set_screenshot_status(status);
                    status_updated = true;
                }
                if copy_to_clipboard
                    && seq.is_none_or(|s| s >= self.latest_clipboard_screenshot_seq)
                {
                    if let Some(s) = seq {
                        self.latest_clipboard_screenshot_seq = s;
                    }
                    let payload = rendered.to_clipboard_payload();
                    self.last_clipboard_payload = Some(payload.clone());
                    out.clipboard_write = Some(payload);
                }
            }
            Err(err) => {
                if let Some(state) = tabs.get_mut(tab_id)
                    && seq.is_none_or(|s| s >= state.latest_screenshot_seq)
                {
                    if let Some(s) = seq {
                        state.latest_screenshot_seq = s;
                    }
                    state.set_screenshot_status(Some(format!("⚠ {}", err)));
                    status_updated = true;
                }
            }
        }
        if status_updated {
            PluginTask::perform(
                async move {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    tab_id
                },
                Message::ExpireScreenshotStatus,
            )
        } else {
            PluginTask::none()
        }
    }

    pub(crate) fn trigger_active_screenshot(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        scope: ScreenshotScope,
    ) -> PluginTask<Message> {
        let Some(active_id) = topo.active_tab else {
            return PluginTask::none();
        };
        match ChanScreenshotJob::from_tab_session(self, tabs, topo, active_id, scope) {
            Ok(job) => {
                if let Some(state) = tabs.get_mut(job.tab_id) {
                    state.set_screenshot_in_progress_status(
                        "⏳ Capturing screenshot...".to_string(),
                    );
                }
                self.enqueue_screenshot_job(tabs, topo, job, out);
                PluginTask::none()
            }
            Err(err) => {
                if let Some(state) = tabs.get_mut(active_id) {
                    state.set_screenshot_status(Some(format!("⚠ {}", err)));
                }
                PluginTask::perform(
                    async move {
                        tokio::time::sleep(Duration::from_secs(3)).await;
                        active_id
                    },
                    Message::ExpireScreenshotStatus,
                )
            }
        }
    }
}
