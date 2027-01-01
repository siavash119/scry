use std::time::Duration;

use scry_core::{MediaKey, NavAction, PluginTabStore, TabBadge};
use scry_plugin_sdk::{
    CrossUrlMode, CrossUrlRequest, GifAnimation, MediaStore, PluginTask, ScrollIntent,
    StreamScrollerKind,
};

use crate::core::geometry::{PostCardLayoutParams, sync_viewport_headless};
use crate::core::message::{IngestionPhase, Message, PostStreamMessage, QuickReplyMessage};
use crate::core::screenshot::ChanScreenshotJob;
use crate::core::{ChanCore, ChanOutcome, ChanTopology, TabSession};
use crate::model::api::Thread;
use crate::model::api::post::QuoteTarget;
use crate::model::command::ChanCommand;
use crate::model::repository::ChanRepository;
use crate::model::session::ScreenshotScope;
use crate::model::tab::{ChanRoute, TabId, TabKind};

pub(crate) struct PreparedThreadLoad<'a> {
    pub tab_id: TabId,
    pub expected_route: Option<(&'a str, u64)>,
    pub actual_thread_no_override: Option<u64>,
    pub phase: IngestionPhase,
    pub result: Result<
        crate::core::message::PreparedThreadData,
        crate::core::message::PreparedThreadError,
    >,
    pub is_auto_update: bool,
}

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
        let stripped = crate::model::api::strip_site_title_prefix(current_title);
        if stripped.is_empty() {
            return true;
        }
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let p1 = format!("/{clean_board}/ - #{thread_no}");
        let p2 = format!("/{clean_board}/ - Thread #{thread_no}");
        let p3 = format!("/{clean_board}/thread/{thread_no}");
        let p4 = format!("/{clean_board}/{thread_no}");
        stripped.eq_ignore_ascii_case(&p1)
            || stripped.eq_ignore_ascii_case(&p2)
            || stripped.eq_ignore_ascii_case(&p3)
            || stripped.eq_ignore_ascii_case(&p4)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn sync_loaded_thread_tab_title(
        &self,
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
        let site_id = self.tab_site_id(topo, Some(tab_id));
        let base_title = thread.default_tab_title(board_code, thread_no);
        let next_title = self.format_site_tab_title(&site_id, &base_title);
        tabs.entry_or_default(tab_id, is_private)
            .set_last_auto_thread_title(Some(next_title.clone()));
        if next_title != cur {
            out.title_updates.push((tab_id, next_title));
        }
    }

    fn resolve_notification_thumbnail_path(
        &self,
        tabs: &PluginTabStore<TabSession>,
        state: &TabSession,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> Option<std::path::PathBuf> {
        if topo.is_tab_private(tab_id) || tabs.is_tab_private(tab_id) || state.unread_count() == 0 {
            return None;
        }
        let Some(TabKind::View(ChanRoute::Thread {
            board_code,
            thread_no,
            ..
        })) = Self::tab_kind(topo, tab_id)
        else {
            return None;
        };
        let thread = state.thread_data()?;
        let posts = &thread.posts;
        let unread = state.unread_count().min(posts.len());
        let tail_start = posts.len().saturating_sub(unread);
        let site_id = self.tab_site_id(topo, Some(tab_id));
        let site_repo = self.repo.for_site(&site_id);
        let is_os_notification_image = |path: &std::path::Path| -> bool {
            path.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "gif" | "bmp"
                    )
                })
        };
        let peek_post_thumb = |p: &crate::model::api::post::Post| -> Option<std::path::PathBuf> {
            let thumb_ref = p.thread_thumb_ref(&board_code, thread_no);
            match site_repo.peek_media(false, &thumb_ref) {
                Some(MediaKey::Disk(path)) if is_os_notification_image(&path) => Some(path),
                _ => None,
            }
        };
        if state.unread_you_count() > 0
            && let Some(path) = posts[tail_start..]
                .iter()
                .rev()
                .filter(|p| state.post_quotes_you(&board_code, p))
                .find_map(peek_post_thumb)
        {
            return Some(path);
        }
        if let Some(path) = posts[tail_start..].iter().rev().find_map(peek_post_thumb) {
            return Some(path);
        }
        posts.first().and_then(peek_post_thumb)
    }

    fn push_tab_badge_with_notification_icon(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        badge: TabBadge,
    ) {
        if let Some(state) = tabs.get(tab_id)
            && let Some(thumb_path) =
                self.resolve_notification_thumbnail_path(tabs, state, topo, tab_id)
        {
            out.notification_icon_updates.push((tab_id, thumb_path));
        }
        out.badge_updates.push((tab_id, badge));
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
        let badge = build_chan_badge(
            state.unread_count(),
            state.unread_you_count(),
            effective_dead,
        );
        self.push_tab_badge_with_notification_icon(tabs, topo, out, tab_id, badge);
    }

    pub(crate) fn apply_prepared_thread_fetch_result(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        load: PreparedThreadLoad<'_>,
    ) -> PluginTask<Message> {
        let tab_id = load.tab_id;
        let is_auto_update = load.is_auto_update;
        let current_thread_route = match Self::tab_kind(topo, tab_id) {
            Some(TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            })) => Some((board_code, thread_no)),
            _ => None,
        };

        if let Some((expected_board, expected_route_thread_no)) = load.expected_route {
            let route_matches = match &current_thread_route {
                Some((cur_b, cur_t)) => {
                    ChanRepository::clean_board(cur_b)
                        == ChanRepository::clean_board(expected_board)
                        && *cur_t == expected_route_thread_no
                }
                None => {
                    if Self::tab_kind(topo, tab_id).is_none() && !is_auto_update {
                        self.is_refreshing = false;
                    }
                    false
                }
            };
            if !route_matches {
                return PluginTask::none();
            }
        }

        let resolved_board_and_tno: Option<(String, u64)> = match load.expected_route {
            Some((expected_board, expected_route_thread_no)) => Some((
                expected_board.to_string(),
                load.actual_thread_no_override
                    .unwrap_or(expected_route_thread_no),
            )),
            None => current_thread_route.map(|(b_code, t_no)| {
                (
                    b_code,
                    load.actual_thread_no_override.unwrap_or(t_no),
                )
            }),
        };

        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let phase = load.phase;
        let tab_kind = Self::tab_kind(topo, tab_id).unwrap_or(TabKind::Blank);
        let is_active = topo.active_tab == Some(tab_id);
        let node_unread = Self::tab_unread_count(topo, tab_id);
        let extra_dead = Self::is_tab_dead(topo, tab_id);
        let actual_thread_no = resolved_board_and_tno.as_ref().map(|(_, tno)| *tno);
        let merge_ghosts = matches!(phase, IngestionPhase::CachedDisk { .. })
            || (load.expected_route.is_some() && phase != IngestionPhase::DirectSeed);
        let show_archive_subposts = self.settings.show_archive_subposts;
        let auto_scroll_at_bottom = self.settings.auto_scroll_at_bottom;
        let auto_scroll_background_at_bottom = self.settings.auto_scroll_background_at_bottom;

        let needs_remote_catchup = load.result.is_ok() && phase.needs_remote_catchup();
        if is_auto_update {
            let mut parent_opt = topo.tab_parent(tab_id);
            while let Some(pid) = parent_opt {
                if topo.is_container(pid)
                    && let Some(p_state) = tabs.get_mut(pid)
                {
                    p_state.background_refresh_mut().mark_settled(1);
                }
                parent_opt = topo.tab_parent(pid);
            }
        } else if !needs_remote_catchup
            && let Some(state) = tabs.get_mut(tab_id)
        {
            state.manual_refresh_mut().clear();
        }

        match load.result {
            Ok(prepared) => {
                let needs_remote_catchup = phase.needs_remote_catchup();
                if !is_auto_update {
                    self.is_refreshing = needs_remote_catchup;
                }
                if let Some((ref expected_board, _)) = resolved_board_and_tno {
                    self.apply_prepared_single_board_you_posts(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        expected_board,
                        prepared.board_you_posts,
                    );
                } else {
                    self.apply_prepared_single_board_you_posts(tabs, topo, out, tab_id, "", None);
                }

                let ingest_params = crate::model::session::ThreadIngestParams {
                    tab_kind: &tab_kind,
                    actual_thread_no,
                    phase,
                    merge_ghosts,
                    is_active_tab: is_active,
                    is_auto_update,
                    is_private,
                    extra_dead,
                    node_unread,
                    show_archive_subposts,
                    auto_scroll_at_bottom,
                    auto_scroll_background_at_bottom,
                    filters: &self.compiled_filters,
                };
                let eff_archive = self.effective_archive_settings();
                let (tr, loaded_thread, should_sync_full_media, explicitly_unarchived) = {
                    let state = tabs.entry_or_default(tab_id, is_private);
                    let tr = state.ingest_thread(prepared.thread, ingest_params);
                    let already_downloading = state.full_media_downloading();
                    let has_any_file = state
                        .thread_data()
                        .is_some_and(|t| t.posts.iter().any(|p| p.has_file()));
                    let has_missing_media = !needs_remote_catchup
                        && !already_downloading
                        && !prepared.is_fully_archived
                        && has_any_file;
                    let refresh_effect = state.archive_state_mut().on_thread_refreshed(
                        is_private,
                        eff_archive,
                        prepared.is_permanently_archived,
                        prepared.is_fully_archived,
                        has_missing_media,
                    );
                    (
                        tr,
                        state.thread_data().cloned(),
                        refresh_effect.download_missing_full_media,
                        state.explicitly_unarchived(),
                    )
                };

                if let (Some((expected_board, actual_tno)), Some(loaded)) =
                    (resolved_board_and_tno.as_ref(), loaded_thread.as_ref())
                {
                    if !is_private {
                        let tab_site = self.tab_site_id(topo, Some(tab_id));
                        let arc_t = std::sync::Arc::new(loaded.clone());
                        self.repo.index_public_thread_for_site(
                            &tab_site,
                            expected_board,
                            *actual_tno,
                            &arc_t,
                        );
                    }
                    self.sync_loaded_thread_tab_title(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        expected_board,
                        *actual_tno,
                        loaded,
                    );
                }
                self.settings_state.sync_cookies(&self.cookie_store);

                if let Some(badge) = tr.badge {
                    self.push_tab_badge_with_notification_icon(tabs, topo, out, tab_id, badge);
                } else {
                    self.sync_tab_unread_badges(tabs, topo, out, tab_id);
                }

                if let Some(op) = tr.scroll {
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Thread,
                        op,
                    });
                }

                if needs_remote_catchup
                    && let Some((ref expected_board, actual_tno)) = resolved_board_and_tno
                {
                    let existing_in_ram = tabs.get(tab_id).and_then(|s| s.thread_data().cloned());
                    let tab_repo = self.scoped_repo_for_tab(tabs, topo, tab_id);
                    if is_auto_update {
                        return crate::core::tasks::fetch_thread_auto_update_with_opt_out(
                            tab_repo,
                            existing_in_ram,
                            tab_id,
                            expected_board,
                            actual_tno,
                            crate::model::api::RequestPriority::Background,
                            explicitly_unarchived,
                        );
                    }
                    return crate::core::tasks::fetch_thread_with_existing_and_opt_out(
                        tab_repo,
                        existing_in_ram,
                        tab_id,
                        expected_board,
                        actual_tno,
                        explicitly_unarchived,
                    );
                }

                if should_sync_full_media {
                    if let (Some((expected_board, actual_tno)), Some(loaded)) =
                        (resolved_board_and_tno.as_ref(), loaded_thread)
                    {
                        let tab_repo = self.scoped_repo_for_tab(tabs, topo, tab_id);
                        return crate::core::tasks::archive_thread_full_media_task(
                            tab_repo,
                            tab_id,
                            expected_board,
                            *actual_tno,
                            loaded,
                        );
                    } else {
                        tabs.entry_or_default(tab_id, is_private)
                            .set_full_media_downloading(false);
                    }
                }
            }
            Err(prepared_err) => {
                if !is_auto_update {
                    self.is_refreshing = false;
                }
                let (fallback_thread, fallback_you) = match prepared_err.fallback_cached {
                    Some(cached) => (Some(cached.thread), cached.board_you_posts),
                    None => (None, None),
                };
                let ingest_params = crate::model::session::ThreadIngestParams {
                    tab_kind: &tab_kind,
                    actual_thread_no,
                    phase,
                    merge_ghosts,
                    is_active_tab: is_active,
                    is_auto_update,
                    is_private,
                    extra_dead,
                    node_unread,
                    show_archive_subposts,
                    auto_scroll_at_bottom,
                    auto_scroll_background_at_bottom,
                    filters: &self.compiled_filters,
                };
                let (tr, loaded_fallback) = {
                    let state = tabs.entry_or_default(tab_id, is_private);
                    let had_thread_before = state.thread_data().is_some();
                    let tr = state.ingest_thread_error(
                        &prepared_err.error,
                        fallback_thread,
                        ingest_params,
                    );
                    let newly_loaded = if !had_thread_before {
                        state.thread_data().cloned()
                    } else {
                        None
                    };
                    (tr, newly_loaded)
                };
                self.settings_state.sync_cookies(&self.cookie_store);
                if let (Some((expected_board, actual_tno)), Some(cached_thread)) =
                    (resolved_board_and_tno.as_ref(), loaded_fallback.as_ref())
                {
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
                    self.sync_loaded_thread_tab_title(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        expected_board,
                        *actual_tno,
                        cached_thread,
                    );
                }
                if let Some(badge) = tr.badge {
                    out.badge_updates.push((tab_id, badge));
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
        let node_unread_you = Self::tab_unread_you_count(topo, tab_id);
        if let Some(state) = tabs.get_mut(tab_id) {
            state.seed_unread_from_badge(node_unread, node_unread_you);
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
                .is_some_and(|s| s.unread_count() > 0 || s.unread_you_count() > 0);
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
            let child_site = if child_info.site.trim().is_empty() {
                self.settings.site_registry.default_site.clone()
            } else {
                self.settings
                    .site_registry
                    .site_for_route_str(&child_info.site)
                    .id
                    .clone()
            };
            let key = (
                child_site,
                child_info.board_code.clone(),
                child_info.thread_no,
            );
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
                let new_you = child_state.unread_you_count();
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
                    tabs.entry_or_default(id, is_private).focus_item(idx);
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
                    tabs.entry_or_default(id, is_private)
                        .set_focused_nested_path(Some(path));
                }
                PluginTask::none()
            }
            PostStreamMessage::Scrolled(vp) => {
                if let Some(id) = active_id {
                    let font_scale = self.settings.effective_post_font_scale();
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let (realign_tr, changed) = {
                        let state = tabs.entry_or_default(id, is_private);
                        state.set_grid_inner_width(vp.grid_inner_width);
                        let had_realign = state.pending_scroll_realign().is_some();
                        let info = state.record_scrolled_viewport(
                            vp.scroll_y,
                            vp.viewport_y,
                            vp.viewport_width,
                            vp.viewport_height,
                            vp.content_height,
                            vp.suppress_focus_clamp,
                        );
                        let headless_layout =
                            PostCardLayoutParams::with_font_scale(&self.settings, font_scale);
                        if info.within_deadband && !had_realign {
                            if state.view_mode() != crate::model::session::ThreadViewMode::Gallery
                                && state.stream().effective_viewport_index_ratios().is_none()
                                && let Some(ref kind) = active_kind
                            {
                                sync_viewport_headless(
                                    state,
                                    kind,
                                    &self.compiled_filters,
                                    headless_layout,
                                    false,
                                );
                            }
                            (None, false)
                        } else {
                            let tr = active_kind.as_ref().and_then(|kind| {
                                state.resolve_scroll_realign_after_hydration(
                                    kind,
                                    !info.suppress_clamp,
                                )
                            });
                            let should_clamp = !info.suppress_clamp
                                && !info.y_unchanged
                                && tr.is_none()
                                && state.pending_scroll_realign().is_none();
                            if should_clamp && let Some(resolved_idx) = vp.clamped_focused_idx {
                                if resolved_idx != state.focused_idx() {
                                    state.focus_item(resolved_idx);
                                }
                                if let Some(ref kind) = active_kind {
                                    sync_viewport_headless(
                                        state,
                                        kind,
                                        &self.compiled_filters,
                                        headless_layout,
                                        false,
                                    );
                                }
                            } else if let Some(ref kind) = active_kind {
                                sync_viewport_headless(
                                    state,
                                    kind,
                                    &self.compiled_filters,
                                    headless_layout,
                                    should_clamp,
                                );
                            }
                            (tr, true)
                        }
                    };
                    if !changed {
                        return PluginTask::none();
                    }
                    if is_container {
                        self.update_container_unread_counts(tabs, topo, out, id);
                    } else {
                        self.update_thread_unread_count(tabs, topo, out, id);
                    }
                    let embed_task =
                        self.schedule_autoload_link_embeds_for_tab(tabs, topo, id);
                    if let (Some(kind), Some(tr)) = (active_kind, realign_tr) {
                        let tr_task = self.apply_session_transition(tabs, topo, out, &kind, tr);
                        return PluginTask::batch(vec![tr_task, embed_task]);
                    }
                    return embed_task;
                }
                PluginTask::none()
            }
            PostStreamMessage::JumpToNewPosts => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(ChanCommand::JumpToNewPosts),
            ),
            PostStreamMessage::JumpToNextYouReply => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(ChanCommand::NavigateNextYouReply),
            ),
            PostStreamMessage::TogglePosterIdHighlight(poster_id) => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    state.toggle_poster_id_highlight(&poster_id);
                    state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
                }
                PluginTask::none()
            }
            PostStreamMessage::TogglePosterIdFilterOnly => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    state.toggle_poster_id_filter_only(None);
                    state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
                }
                PluginTask::none()
            }
            PostStreamMessage::ClearPosterId => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    if state.clear_poster_id() {
                        state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
                    }
                }
                PluginTask::none()
            }
            PostStreamMessage::NavigatePosterId(forward) => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(if forward {
                    ChanCommand::NavigateNextPosterId
                } else {
                    ChanCommand::NavigatePrevPosterId
                }),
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
                if let Some(TabKind::View(
                    ref cur_route @ ChanRoute::Thread { ref board_code, .. },
                )) = active_kind
                {
                    let site_id = self.route_site_id(cur_route);
                    let clean_board = board_code.trim_matches('/').to_lowercase();
                    let title = self
                        .format_site_tab_title(&site_id, &format!("/{}/ - Board", clean_board));
                    out.nav_actions.push((
                        None,
                        NavAction::FocusOrOpen {
                            route: ChanRoute::Board {
                                board_code: clean_board,
                                page: 1,
                                site: site_id.as_str().to_string(),
                            },
                            title,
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
            PostStreamMessage::ToggleExpandAttachment {
                path,
                attachment_idx,
            } => {
                if let (Some(id), Some(kind)) = (active_id, active_kind) {
                    return self.toggle_attachment_at_path(
                        tabs,
                        topo,
                        id,
                        &kind,
                        path,
                        attachment_idx,
                        false,
                    );
                }
                PluginTask::none()
            }
            PostStreamMessage::ToggleZoomMedia(path) => {
                if let (Some(id), Some(kind)) = (active_id, active_kind) {
                    return self.toggle_media_zoom_at_path(tabs, topo, id, &kind, path, false);
                }
                PluginTask::none()
            }
            PostStreamMessage::ToggleZoomAttachment {
                path,
                attachment_idx,
            } => {
                if let (Some(id), Some(kind)) = (active_id, active_kind) {
                    return self.toggle_attachment_zoom_at_path(
                        tabs,
                        topo,
                        id,
                        &kind,
                        path,
                        attachment_idx,
                        false,
                    );
                }
                PluginTask::none()
            }
            PostStreamMessage::SelectAttachment {
                path,
                attachment_idx,
            } => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .set_active_attachment_at_path(path, attachment_idx);
                }
                PluginTask::none()
            }
            PostStreamMessage::FocusGalleryAttachment {
                post_idx,
                post_key,
                attachment_idx,
            } => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.focus_item(post_idx);
                    state.set_active_attachment_at_path(vec![post_key], attachment_idx);
                    if is_container {
                        self.update_container_unread_counts(tabs, topo, out, id);
                    } else {
                        self.update_thread_unread_count(tabs, topo, out, id);
                    }
                }
                PluginTask::none()
            }
            PostStreamMessage::RequestLoadGif(key) => {
                if media.get_gif(&key).is_none() {
                    let priv_bytes = self.repo.scoped(key.is_ephemeral()).get_private_media(&key);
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
            PostStreamMessage::OpenMediaExternal(post_no) => self.handle_post_stream_message(
                tabs,
                media,
                topo,
                out,
                PostStreamMessage::OpenAttachmentExternal {
                    post_no,
                    attachment_idx: tabs
                        .get(active_id.unwrap_or(0))
                        .and_then(|s| {
                            active_kind.as_ref().and_then(|k| {
                                s.post_with_context_by_no(k, post_no).map(|(p, _, _)| {
                                    s.active_attachment_at_path(
                                        &[p.stream_key()],
                                        p.attachment_count(),
                                    )
                                })
                            })
                        })
                        .unwrap_or(0),
                },
            ),
            PostStreamMessage::OpenAttachmentExternal {
                post_no,
                attachment_idx,
            } => {
                if let (Some(id), Some(kind)) = (active_id, active_kind) {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let post_ctx = tabs
                        .entry_or_default(id, is_private)
                        .post_with_context_by_no(&kind, post_no)
                        .and_then(|(p, t_no, b_code)| {
                            p.single_attachment_post(attachment_idx)
                                .map(|ap| (ap, t_no, b_code))
                        });
                    if let Some((post, thread_no, board_code)) = post_ctx {
                        return self.launch_attachment_external_or_soundpost(
                            tabs,
                            topo,
                            id,
                            board_code,
                            thread_no,
                            post,
                            true,
                        );
                    }
                }
                PluginTask::none()
            }
            PostStreamMessage::PlayAttachmentSoundpost {
                post_no,
                attachment_idx,
            } => {
                if let (Some(id), Some(kind)) = (active_id, active_kind) {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let post_ctx = tabs
                        .entry_or_default(id, is_private)
                        .post_with_context_by_no(&kind, post_no)
                        .and_then(|(p, t_no, b_code)| {
                            p.single_attachment_post(attachment_idx)
                                .map(|ap| (ap, t_no, b_code))
                        });
                    if let Some((post, thread_no, board_code)) = post_ctx {
                        return self.launch_attachment_external_or_soundpost(
                            tabs,
                            topo,
                            id,
                            board_code,
                            thread_no,
                            post,
                            false,
                        );
                    }
                }
                PluginTask::none()
            }
            PostStreamMessage::SaveAttachmentMedia {
                path,
                attachment_idx,
                save_as,
            } => {
                if let (Some(id), Some(kind)) = (active_id, active_kind)
                    && let Some(&post_no) = path.last()
                {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let post_ctx = tabs
                        .entry_or_default(id, is_private)
                        .post_with_context_by_no(&kind, post_no)
                        .and_then(|(p, t_no, b_code)| {
                            p.single_attachment_post(attachment_idx)
                                .map(|ap| (ap, t_no, b_code))
                        });
                    if let Some((post, thread_no, board_code)) = post_ctx {
                        let site_id = post.site_id.clone().unwrap_or_else(|| match &kind {
                            TabKind::View(route) => self.route_site_id(route),
                            _ => self.settings.site_registry.default_site.clone(),
                        });
                        let suggested_filename = crate::core::suggested_saved_media_filename(
                            site_id.as_str(),
                            &board_code,
                            &post,
                        );
                        let eff_b = post.effective_board(&board_code);
                        let is_board_index =
                            matches!(kind, TabKind::View(ChanRoute::Board { .. }));
                        let site_repo = self.repo.for_site(&site_id);
                        let cached_key = if is_board_index {
                            let op_time = self.op_time_for_post(
                                tabs,
                                topo,
                                id,
                                &board_code,
                                thread_no,
                                Some(&post),
                                post.time,
                            );
                            site_repo
                                .peek_media(is_private, &post.board_original_ref(eff_b, op_time))
                                .or_else(|| {
                                    site_repo.peek_media(
                                        is_private,
                                        &post.thread_original_ref(eff_b, thread_no),
                                    )
                                })
                        } else {
                            site_repo
                                .peek_media(is_private, &post.thread_original_ref(eff_b, thread_no))
                        };
                        let chan_site = self
                            .settings
                            .site_registry
                            .get(site_id.as_str())
                            .cloned()
                            .unwrap_or_else(crate::model::api::ChanSite::four_chan);
                        let remote_fetcher = post.effective_attachments().first().and_then(|att| {
                            let orig_url = post
                                .archive_media_url
                                .as_deref()
                                .filter(|u| !u.trim().is_empty())
                                .map(str::to_string)
                                .unwrap_or_else(|| att.resolved_original_url(&chan_site, eff_b));
                            (!orig_url.trim().is_empty()).then(|| {
                                let ext_owned =
                                    (!att.ext.trim().is_empty()).then(|| att.ext.clone());
                                let expected_digest =
                                    crate::model::api::ChanClient::expected_original_digest_for_attachment(
                                        att,
                                    );
                                self.repo.lightbox_original_fetcher(
                                    &chan_site.id,
                                    is_private,
                                    orig_url,
                                    ext_owned,
                                    post.archive_source_domain.clone(),
                                    expected_digest,
                                )
                            })
                        });
                        out.saved_media_exports
                            .push(scry_plugin_sdk::SavedMediaExportRequest {
                                tab_id: Some(id),
                                cached_key,
                                fallback_key: None,
                                disk_candidates: Vec::new(),
                                remote_fetcher,
                                suggested_filename,
                                save_as,
                                from_lightbox: false,
                            });
                    }
                }
                PluginTask::none()
            }
            PostStreamMessage::SelectPostAndSwitchView { post_no, mode } => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.set_view_mode_raw(mode);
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
                    state.clear_expanded_media();
                    media.demote_tab_expanded(id);
                }
                PluginTask::none()
            }
            PostStreamMessage::BacklinkClicked(_) => PluginTask::none(),
            PostStreamMessage::OpenThread {
                board_code,
                thread_no,
                post_no,
            } => self.open_cross_thread_tab(topo, out, board_code, thread_no, Some(post_no)),
            PostStreamMessage::OpenThreadOnSite {
                site,
                board_code,
                thread_no,
                post_no,
            } => {
                let explicit_site = site
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| self.settings.site_registry.site_for_route_str(s).id.clone());
                self.open_cross_thread_tab_for_site(
                    topo,
                    out,
                    topo.active_tab,
                    explicit_site,
                    board_code,
                    thread_no,
                    Some(post_no),
                )
            }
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
                            .is_some_and(|s| s.nested_quotes().contains(&(path.clone(), quoted_no))))
                {
                    tabs.entry_or_default(id, is_private)
                        .toggle_quote_at_path(path, quoted_no);
                    return PluginTask::none();
                }

                let quote_site = self.resolve_path_site_id(tabs, topo, id, &path);
                let resolved = self.resolve_quote_for_tab_path(tabs, id, &kind, &path, &target);
                match resolved {
                    crate::model::api::post::ResolvedQuote::Local(quoted_no) => {
                        tabs.entry_or_default(id, is_private)
                            .toggle_quote_at_path(path, quoted_no);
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
                        if newly_expanded {
                            self.request_cross_quote_resolution_for_site(
                                tabs,
                                topo,
                                id,
                                Some(quote_site),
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
                        self.open_cross_board_tab_for_site(topo, out, Some(quote_site), board_code)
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
                let quote_site = self.resolve_path_site_id(tabs, topo, id, &path);
                let resolved = self.resolve_quote_for_tab_path(tabs, id, &kind, &path, &target);
                match resolved {
                    crate::model::api::post::ResolvedQuote::Local(quoted_no) => {
                        let tr_opt = tabs
                            .entry_or_default(id, is_private)
                            .jump_to_local_post_and_focus_card(&kind, quoted_no, false);
                        if let Some(tr) = tr_opt {
                            return self.apply_session_transition(tabs, topo, out, &kind, tr);
                        }
                        PluginTask::none()
                    }
                    crate::model::api::post::ResolvedQuote::CrossThread {
                        board_code,
                        thread_no,
                        post_key,
                    } => self.navigate_to_cross_thread_post(
                        tabs,
                        topo,
                        out,
                        id,
                        is_private,
                        quote_site,
                        board_code,
                        thread_no,
                        post_key,
                    ),
                    crate::model::api::post::ResolvedQuote::CrossBoard(board_code) => {
                        self.open_cross_board_tab_for_site(topo, out, Some(quote_site), board_code)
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
            PostStreamMessage::QuoteHoverChanged { tab_id, key } => {
                let generation = {
                    let g = self.hover_fetch_generations.entry(tab_id).or_insert(0);
                    *g = g.wrapping_add(1);
                    *g
                };
                let Some(ref key_str) = key else {
                    return PluginTask::none();
                };
                let Some(crate::model::api::post::QuoteTarget::CrossThread {
                    board_code: board,
                    thread_no,
                    post_no,
                }) = crate::core::quote_hover::parse_chan_quote_hover_key(key_str)
                else {
                    return PluginTask::none();
                };
                let target_no = post_no.unwrap_or(thread_no);
                let known_thread_no = post_no.map(|_| thread_no);
                let clean_board = board.trim_matches('/').to_string();
                let is_private = self.is_tab_private(tabs, topo, tab_id);
                let quote_site = self.resolve_path_site_id(tabs, topo, tab_id, &[]);
                let scoped_repo = self.repo.for_site(&quote_site);
                if crate::core::quote_hover::is_cross_thread_quote_resolved_or_negative(
                    tabs.get(tab_id),
                    &scoped_repo,
                    is_private,
                    &clean_board,
                    known_thread_no,
                    target_no,
                ) {
                    return PluginTask::none();
                }
                let debounce_ms = scry_core::QUOTE_HOVER_PREVIEW_NETWORK_DEBOUNCE_MS;
                PluginTask::perform(
                    async move {
                        tokio::time::sleep(std::time::Duration::from_millis(debounce_ms)).await;
                        Message::PostStream(PostStreamMessage::QuoteHoverDebounceFired {
                            tab_id,
                            generation,
                            board: clean_board,
                            known_thread_no,
                            post_no: target_no,
                        })
                    },
                    |m| m,
                )
            }
            PostStreamMessage::QuoteHoverDebounceFired {
                tab_id,
                generation,
                board,
                known_thread_no,
                post_no,
            } => {
                if active_id != Some(tab_id)
                    || self.hover_fetch_generations.get(&tab_id).copied() != Some(generation)
                {
                    return PluginTask::none();
                }
                let quote_site = self.resolve_path_site_id(tabs, topo, tab_id, &[]);
                self.request_cross_quote_resolution_for_site(
                    tabs,
                    topo,
                    tab_id,
                    Some(quote_site),
                    board,
                    known_thread_no,
                    post_no,
                    crate::model::api::RequestPriority::Interactive,
                )
            }
            PostStreamMessage::ToggleQuickReply => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(ChanCommand::ToggleQuickReply),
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
                    return self.toggle_post_you_on_tab(tabs, topo, out, id, post_no);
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
            PostStreamMessage::LoadLinkEmbed { key, post_no } => {
                let Some(id) = active_id else {
                    return PluginTask::none();
                };
                let is_private = self.is_tab_private(tabs, topo, id);
                let effective_mode = self.link_embed_mode.effective_for_privacy(is_private);
                if effective_mode == scry_core::LinkEmbedMode::Off {
                    return PluginTask::none();
                }
                let state = tabs.entry_or_default(id, is_private);
                if let Some(existing) = state.link_embed_state(&key)
                    && matches!(
                        existing,
                        scry_core::LinkEmbedState::Loading | scry_core::LinkEmbedState::Loaded(_)
                    )
                {
                    return PluginTask::none();
                }
                // Check non-blocking RAM cache first to avoid unnecessary async round-trips.
                if let Some(cached) = self.link_embed_service.peek_cached(&key, is_private) {
                    crate::core::link_embed::hydrate_private_embed_thumbnail_for_tab(
                        &self.link_embed_service,
                        media,
                        id,
                        is_private,
                        &cached,
                    );
                    state.set_link_embed_state(
                        &key,
                        scry_core::LinkEmbedState::loaded(cached),
                        post_no,
                    );
                    return PluginTask::none();
                }
                state.set_link_embed_state(&key, scry_core::LinkEmbedState::Loading, post_no);
                let svc = self.link_embed_service.clone();
                let proxy = self.repo.proxy_policy();
                let req_key = key.clone();
                PluginTask::perform(
                    async move { svc.resolve(&req_key, is_private, &proxy).await },
                    move |result| {
                        Message::PostStream(PostStreamMessage::LinkEmbedResolved {
                            tab_id: id,
                            key,
                            is_private,
                            post_no,
                            result,
                        })
                    },
                )
            }
            PostStreamMessage::LinkEmbedResolved {
                tab_id,
                key,
                is_private,
                post_no,
                result,
            } => {
                let Some(state) = tabs.get_mut(tab_id) else {
                    return PluginTask::none();
                };
                match result {
                    Ok(data) => {
                        crate::core::link_embed::hydrate_private_embed_thumbnail_for_tab(
                            &self.link_embed_service,
                            media,
                            tab_id,
                            is_private,
                            &data,
                        );
                        state.set_link_embed_state(
                            &key,
                            scry_core::LinkEmbedState::loaded(data),
                            post_no,
                        );
                    }
                    Err(err) => {
                        state.set_link_embed_state(
                            &key,
                            scry_core::LinkEmbedState::Failed(err),
                            post_no,
                        );
                    }
                }
                PluginTask::none()
            }
            PostStreamMessage::OpenLinkEmbedPrimary { key, raw_url } => {
                let is_sandboxed = self
                    .plugin_ctx
                    .as_ref()
                    .is_some_and(|ctx| ctx.is_sandboxed);
                match key.provider {
                    scry_core::LinkEmbedProvider::YouTube => {
                        let play_url =
                            crate::core::link_embed::resolve_embed_browser_url(&key, &raw_url);
                        if let Err(err) = self.media_player.play_url(&play_url, is_sandboxed)
                            && let Some(id) = active_id
                        {
                            out.push_tab_toast(
                                id,
                                scry_core::TabToast::error(format!(
                                    "Failed to launch media player: {err}"
                                )),
                                None,
                            );
                        }
                    }
                    scry_core::LinkEmbedProvider::X => {
                        let is_private = active_id
                            .is_some_and(|id| self.is_tab_private(tabs, topo, id));
                        out.cross_url_actions.push(CrossUrlRequest {
                            source_tab: active_id,
                            url: key.canonical_url,
                            mode: if is_private {
                                CrossUrlMode::OpenPrivateChild
                            } else {
                                CrossUrlMode::OpenChild
                            },
                        });
                    }
                }
                PluginTask::none()
            }
            PostStreamMessage::OpenLinkEmbedBrowser { url } => {
                out.cross_url_actions.push(CrossUrlRequest {
                    source_tab: active_id,
                    url,
                    mode: CrossUrlMode::ForceExternal,
                });
                PluginTask::none()
            }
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
            PostStreamMessage::ToggleFilterStub(post_key) => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .toggle_filter_stub_expanded(post_key);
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
            PostStreamMessage::ToggleArchiveThread => {
                if let Some(id) = active_id {
                    return self.toggle_archive_thread_on_tab(tabs, topo, out, id);
                }
                PluginTask::none()
            }
            PostStreamMessage::ArchiveThreadFullMedia => {
                if let Some(id) = active_id {
                    return self.archive_thread_full_media_on_tab(tabs, topo, out, id);
                }
                PluginTask::none()
            }
            PostStreamMessage::CfOpenInBrowser { url } => {
                out.auth_recovery_requests.push(scry_plugin_sdk::AuthRecoveryRequest {
                    tab_id: active_id,
                    sub_key: None,
                    is_private: active_id.is_some_and(|id| self.is_tab_private(tabs, topo, id)),
                    domain: String::new(),
                    browser_url: url,
                    action: scry_core::AuthRecoveryAction::OpenBrowser,
                    sandbox_browser_dirs: self.sandbox_browser_dirs.clone(),
                });
                PluginTask::none()
            }
            PostStreamMessage::AuthRecovery {
                cross_child_key,
                domain,
                browser_url,
                action,
            } => {
                let is_private = active_id.is_some_and(|id| self.is_tab_private(tabs, topo, id));
                self.sync_cookie_and_privacy_to_repo();
                out.auth_recovery_requests.push(scry_plugin_sdk::AuthRecoveryRequest {
                    tab_id: active_id,
                    sub_key: cross_child_key,
                    is_private,
                    domain,
                    browser_url,
                    action,
                    sandbox_browser_dirs: self.sandbox_browser_dirs.clone(),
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
                            .and_then(|s| s.cross_quote_states().get(&ck))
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
                            .and_then(|s| s.auth_recovery())
                            .map(|c| c.domain.clone())
                    })
                    .unwrap_or_else(|| self.settings.default_site_config().primary_cookie_domain());
                out.clipboard_reads.push(scry_plugin_sdk::ClipboardReadRequest::new(
                    scry_plugin_sdk::ClipboardReadKind::Text,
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
                self.sync_cookie_and_privacy_to_repo();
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
                    if let Some(st) = tabs.get_mut(id) {
                        st.invalidate_all_layouts();
                    }
                    if report.imported_count > 0 {
                        return self.trigger_cf_retry(tabs, topo, out, id, cross_child_key);
                    }
                    return PluginTask::none();
                }
                let specs = self.cookie_store.domain_specs_for_target(None);
                PluginTask::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            scry_plugin_sdk::import_from_local_browsers(&specs, false)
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
            state.set_latest_screenshot_seq(seq);
        }
        if copy_to_clipboard {
            if is_private {
                self.latest_private_clipboard_screenshot = Some((seq, private_epoch_snapshot));
            } else {
                self.latest_clipboard_screenshot_seq = seq;
            }
        }
        let job_for_persist = job.clone();
        out.screenshot_requests
            .push(scry_plugin_sdk::PluginScreenshotRequest::new(
                Some(tab_id),
                job,
                move |raw_res| {
                    if is_private
                        && epoch_ref.load(std::sync::atomic::Ordering::Acquire)
                            != private_epoch_snapshot
                    {
                        return Message::SequenceScreenshotCompleted(
                            crate::core::message::ScreenshotCompletion {
                                tab_id,
                                seq: Some(seq),
                                is_private: true,
                                private_epoch_snapshot,
                                cancelled_by_epoch: true,
                                filename,
                                copy_to_clipboard,
                                result: Err("Private session closed".to_string()),
                            },
                        );
                    }
                    let result = raw_res.and_then(|raw| job_for_persist.persist_rendered(raw));
                    Message::SequenceScreenshotCompleted(
                        crate::core::message::ScreenshotCompletion {
                            tab_id,
                            seq: Some(seq),
                            is_private,
                            private_epoch_snapshot,
                            cancelled_by_epoch: false,
                            filename,
                            copy_to_clipboard,
                            result,
                        },
                    )
                },
            ));
    }

    pub(crate) fn apply_screenshot_completed(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        out: &mut ChanOutcome,
        completion: crate::core::message::ScreenshotCompletion,
    ) -> PluginTask<Message> {
        let crate::core::message::ScreenshotCompletion {
            tab_id,
            seq,
            is_private,
            private_epoch_snapshot,
            cancelled_by_epoch,
            filename,
            copy_to_clipboard,
            result,
        } = completion;
        if is_private {
            let current_epoch = self
                .private_screenshot_epoch
                .load(std::sync::atomic::Ordering::Acquire);
            if cancelled_by_epoch
                || private_epoch_snapshot != current_epoch
                || !tabs.contains_live(tab_id)
            {
                if let Some(state) = tabs.get_mut(tab_id)
                    && seq.is_none_or(|s| s >= state.latest_screenshot_seq())
                    && state.screenshot_status() == Some("Capturing screenshot...")
                {
                    state.set_screenshot_status(None);
                }
                return PluginTask::none();
            }
        }

        match result {
            Ok(rendered) => {
                if let Some(state) = tabs.get_mut(tab_id)
                    && seq.is_none_or(|s| s >= state.latest_screenshot_seq())
                {
                    if let Some(s) = seq {
                        state.set_latest_screenshot_seq(s);
                    }
                    let status = match (rendered.saved_path.is_some(), copy_to_clipboard) {
                        (true, true) => Some(format!("Saved & Copied ({})", filename)),
                        (true, false) => Some(format!("Saved {}", filename)),
                        (false, true) => Some("Copied to clipboard".to_string()),
                        (false, false) => None,
                    };
                    if let Some(msg) = status {
                        out.push_tab_toast(
                            tab_id,
                            scry_core::TabToast::success(msg),
                            Some(Duration::from_secs(3)),
                        );
                    }
                }
                let min_clip_seq = self.effective_clipboard_screenshot_seq();
                if copy_to_clipboard && seq.is_none_or(|s| s >= min_clip_seq) {
                    if let Some(s) = seq {
                        if is_private {
                            self.latest_private_clipboard_screenshot =
                                Some((s, private_epoch_snapshot));
                        } else {
                            self.latest_clipboard_screenshot_seq = s;
                        }
                    }
                    let payload = rendered.to_clipboard_payload();
                    self.last_clipboard_payload = Some(payload.clone());
                    out.clipboard_write = Some(payload);
                }
            }
            Err(err) => {
                if let Some(state) = tabs.get_mut(tab_id)
                    && seq.is_none_or(|s| s >= state.latest_screenshot_seq())
                {
                    if let Some(s) = seq {
                        state.set_latest_screenshot_seq(s);
                    }
                    out.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::error(format!("Screenshot failed: {}", err)),
                        Some(Duration::from_secs(3)),
                    );
                }
            }
        }
        PluginTask::none()
    }

    /// Launches a single-attachment post in `ExternalMediaPlayer`, automatically fetching and
    /// verifying `[sound=...]` companion audio when present and allowlisted.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn launch_attachment_external_or_soundpost(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
        board_code: String,
        thread_no: u64,
        post: crate::model::api::Post,
        fallback_plain_when_blocked: bool,
    ) -> PluginTask<Message> {
        use crate::model::repository::ScopedChanRepo;
        use crate::model::soundpost::{
            DEFAULT_SOUNDPOST_MAX_BYTES, SoundpostResolution,
            resolve_soundpost_from_filename_with_policy,
        };

        let is_sandboxed = self.is_sandboxed();
        let scoped_repo =
            self.scoped_repo_for_post(tabs, topo, tab_id, &board_code, thread_no, Some(&post));
        let op_time = self.op_time_for_post(
            tabs,
            topo,
            tab_id,
            &board_code,
            thread_no,
            Some(&post),
            post.time,
        );
        let trusted_hosts = self.settings.soundpost_trusted_hosts.clone();
        let filename = post.filename.as_deref().unwrap_or("");
        let resolution =
            resolve_soundpost_from_filename_with_policy(filename, &trusted_hosts, is_sandboxed);

        match resolution {
            SoundpostResolution::Allowed(tag) => {
                let is_still_image = !post.is_video();
                let post_no = post.no;
                let existing_key = scoped_repo.resolve_thread_media(&board_code, thread_no, &post);
                return PluginTask::perform(
                    async move {
                        let media_key = match existing_key {
                            Some(k) => k,
                            None => {
                                let (_, dl_res) = scoped_repo
                                    .download_thread_post_original(
                                        board_code,
                                        thread_no,
                                        op_time,
                                        post,
                                    )
                                    .await;
                                match dl_res {
                                    Ok(k) => k,
                                    Err(e) => return (post_no, None, Err(e)),
                                }
                            }
                        };
                        let proxy_policy = scoped_repo.proxy_policy();
                        let audio_res = ScopedChanRepo::fetch_verified_soundpost_audio_with_proxy(
                            &tag.normalized_url,
                            &trusted_hosts,
                            DEFAULT_SOUNDPOST_MAX_BYTES,
                            is_sandboxed,
                            &proxy_policy,
                        )
                        .await;
                        let play_res = match audio_res {
                            Ok((audio_bytes, audio_ext)) => scoped_repo
                                .open_resolved_media_with_soundpost(
                                    &media_key,
                                    &audio_bytes,
                                    audio_ext,
                                    is_still_image,
                                    is_sandboxed,
                                ),
                            Err(e) => Err(e),
                        };
                        (post_no, Some(media_key), play_res)
                    },
                    move |(p_no, media_key, result)| Message::SoundpostPlaybackResult {
                        tab_id,
                        post_no: p_no,
                        media_key,
                        result,
                    },
                );
            }
            SoundpostResolution::Blocked { reason, .. } => {
                let err_task = PluginTask::perform(async move { reason }, move |err| {
                    Message::SoundpostPlaybackResult {
                        tab_id,
                        post_no: post.no,
                        media_key: None,
                        result: Err(err),
                    }
                });
                if !fallback_plain_when_blocked {
                    return err_task;
                }
                // Fall through to open plain media alongside the blocked-host warning.
                if let Some(target) =
                    scoped_repo.resolve_thread_media(&board_code, thread_no, &post)
                {
                    let _ = scoped_repo.open_resolved_media_in_player(&target, is_sandboxed);
                    return err_task;
                }
                let open_repo = scoped_repo.clone();
                let dl_task = PluginTask::perform(
                    async move {
                        scoped_repo
                            .download_thread_post_original(board_code, thread_no, op_time, post)
                            .await
                    },
                    move |(p_no, result)| {
                        if let Ok(key) = &result {
                            let _ = open_repo.open_resolved_media_in_player(key, is_sandboxed);
                        }
                        Message::OriginalMediaDownloaded {
                            tab_id,
                            post_no: p_no,
                            result,
                        }
                    },
                );
                return PluginTask::batch(vec![err_task, dl_task]);
            }
            SoundpostResolution::None => {}
        }

        if let Some(target) = scoped_repo.resolve_thread_media(&board_code, thread_no, &post) {
            let _ = scoped_repo.open_resolved_media_in_player(&target, is_sandboxed);
            PluginTask::none()
        } else {
            let open_repo = scoped_repo.clone();
            PluginTask::perform(
                async move {
                    scoped_repo
                        .download_thread_post_original(board_code, thread_no, op_time, post)
                        .await
                },
                move |(p_no, result)| {
                    if let Ok(key) = &result {
                        let _ = open_repo.open_resolved_media_in_player(key, is_sandboxed);
                    }
                    Message::OriginalMediaDownloaded {
                        tab_id,
                        post_no: p_no,
                        result,
                    }
                },
            )
        }
    }

    pub(crate) fn trigger_active_screenshot(
        &mut self,
        _tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        scope: ScreenshotScope,
    ) -> PluginTask<Message> {
        let Some(active_id) = topo.active_tab else {
            return PluginTask::none();
        };
        let core_scope = match scope {
            ScreenshotScope::SelectedOrFocused => scry_core::ScreenshotCaptureScope::SelectedOrFocused,
            ScreenshotScope::EntireThread => scry_core::ScreenshotCaptureScope::FullStream,
        };
        out.stream_screenshot_intents
            .push(scry_plugin_sdk::StreamScreenshotIntent::Capture {
                tab_id: active_id,
                scope: core_scope,
            });
        PluginTask::none()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn navigate_to_cross_thread_post(
        &mut self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        id: TabId,
        is_private: bool,
        quote_site: crate::model::api::SiteId,
        board_code: String,
        thread_no: Option<u64>,
        post_key: u64,
    ) -> PluginTask<Message> {
        let clean_board = ChanRepository::clean_board(&board_code);
        let raw_no = crate::model::api::post::decode_archive_subpost_key(post_key)
            .map(|(n, _)| n)
            .unwrap_or(post_key);
        let known_t = thread_no
            .filter(|&t| t > 0)
            .or_else(|| {
                tabs.get(id).and_then(|s| {
                    s.cross_threads().iter().find_map(|((b, t), th)| {
                        (b == &clean_board
                            && th.posts.first().is_none_or(|p| {
                                p.site_id.as_ref().is_none_or(|ps| ps == &quote_site)
                            })
                            && th.find_post(post_key).is_some())
                        .then_some(*t)
                    })
                })
            })
            .or_else(|| {
                (!is_private)
                    .then(|| {
                        self.repo
                            .lookup_public_post_thread_no_for_site(
                                &quote_site,
                                &clean_board,
                                raw_no,
                            )
                            .or_else(|| {
                                topo.open_tabs().into_iter().find_map(|open| {
                                    if open.is_private
                                        || self.route_site_id(open.route) != quote_site
                                    {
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
                                            .is_some_and(|td| td.find_post(post_key).is_some())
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
            self.open_cross_thread_tab_for_site(
                topo,
                out,
                Some(id),
                Some(quote_site),
                clean_board,
                t_no,
                Some(post_key),
            )
        } else {
            crate::core::tasks::resolve_cross_thread_right_click(
                self.repo.scoped_for_site(&quote_site, is_private),
                id,
                clean_board,
                post_key,
            )
        }
    }

    pub(crate) fn toggle_archive_thread_on_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        _out: &mut ChanOutcome,
        tab_id: TabId,
    ) -> PluginTask<Message> {
        if self.is_tab_private(tabs, topo, tab_id) {
            return PluginTask::none();
        }
        let Some(TabKind::View(ChanRoute::Thread {
            board_code,
            thread_no,
            ..
        })) = Self::tab_kind(topo, tab_id)
        else {
            return PluginTask::none();
        };
        let eff = self.effective_archive_settings();
        let (toggle_effect, thread_opt) = {
            let state = tabs.entry_or_default(tab_id, false);
            let effect = state.archive_state_mut().toggle_archive(false, eff);
            (effect, state.thread_data().cloned())
        };
        let Some(toggle_effect) = toggle_effect else {
            return PluginTask::none();
        };
        let tab_repo = self.scoped_repo_for_tab(tabs, topo, tab_id);
        match toggle_effect {
            scry_core::ArchiveToggleEffect::Archive {
                download_full_media,
            } => crate::core::tasks::archive_thread_task(
                tab_repo,
                tab_id,
                &board_code,
                thread_no,
                thread_opt,
                download_full_media,
            ),
            scry_core::ArchiveToggleEffect::DemoteToRolling => {
                crate::core::tasks::unarchive_thread_task(
                    tab_repo,
                    tab_id,
                    &board_code,
                    thread_no,
                    scry_core::RetentionPolicy::RollingWithArchived,
                )
            }
            scry_core::ArchiveToggleEffect::RemoveFromArchive => {
                crate::core::tasks::unarchive_thread_task(
                    tab_repo,
                    tab_id,
                    &board_code,
                    thread_no,
                    eff.retention_policy,
                )
            }
        }
    }

    pub(crate) fn archive_thread_full_media_on_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
    ) -> PluginTask<Message> {
        if self.is_tab_private(tabs, topo, tab_id) {
            return PluginTask::none();
        }
        let Some(TabKind::View(ChanRoute::Thread {
            board_code,
            thread_no,
            ..
        })) = Self::tab_kind(topo, tab_id)
        else {
            return PluginTask::none();
        };
        let thread_opt = {
            let state = tabs.entry_or_default(tab_id, false);
            let Some(thread) = state.thread_data().cloned() else {
                return PluginTask::none();
            };
            if !state.archive_state_mut().request_full_media(false) {
                return PluginTask::none();
            }
            out.push_tab_toast(
                tab_id,
                scry_core::TabToast::success("Archiving thread with full media..."),
                Some(std::time::Duration::from_secs(2)),
            );
            Some(thread)
        };
        let Some(thread) = thread_opt else {
            return PluginTask::none();
        };
        let tab_repo = self.scoped_repo_for_tab(tabs, topo, tab_id);
        crate::core::tasks::archive_thread_full_media_task(
            tab_repo,
            tab_id,
            &board_code,
            thread_no,
            thread,
        )
    }

    pub(crate) fn trigger_active_screenshot_save_as(
        &mut self,
        _tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
    ) -> PluginTask<Message> {
        if let Some(active_id) = topo.active_tab {
            out.stream_screenshot_intents
                .push(scry_plugin_sdk::StreamScreenshotIntent::SaveAs { tab_id: active_id });
        }
        PluginTask::none()
    }
}
