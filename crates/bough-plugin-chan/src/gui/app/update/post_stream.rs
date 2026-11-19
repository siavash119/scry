use bough_core::PluginTabStore;
use iced::widget::Id;
use iced::widget::operation::scrollable::{AbsoluteOffset, scroll_by, scroll_to};
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::state::TabSession;
use crate::gui::app::tasks::download_thread_post_original;
use crate::gui::app::{ChanOutcome, ChanPlugin, ChanTopology};
use crate::gui::components::PostStreamMessage;
use crate::gui::components::container_merged_view::CONTAINER_SCROLLABLE_ID;
use crate::gui::components::thread_view::{THREAD_SCROLLABLE_ID, post_card_id};
use bough_iced::find_bounds;
use crate::model::api::Thread;
use crate::model::api::post::QuoteTarget;
use crate::model::tab::{ChanRoute, TabId, TabKind};

fn build_chan_badge(unread: usize, unread_you: usize, is_dead: bool) -> bough_core::TabBadge {
    let effective_you = if unread > 0 { unread_you } else { 0 };
    bough_core::TabBadge {
        primary_count: unread,
        highlight_count: effective_you,
        highlight_label: (effective_you > 0).then(|| "(You)".to_string()),
        alert_label: is_dead.then(|| "404".to_string()),
    }
}

impl ChanPlugin {
    /// Projects `unread_count`, `unread_you_count`, and `is_dead` from `TabSession` into a
    /// declarative `TabBadge` update for `BrowserShell`.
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

    /// Unified handler for manual (`ThreadLoaded`) and background (`ThreadAutoUpdated`) thread fetch results,
    /// including 404 local `ArchiveStore` fallback recovery, comment hydration, and `TabNode` badge projection.
    pub(crate) fn apply_thread_fetch_result(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        result: Result<Thread, String>,
        is_auto_update: bool,
    ) -> Task<Message> {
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
                    && let Some(store) = self.archive_for_tab(tabs, topo, tab_id)
                {
                    for post in &remote_thread.posts {
                        if post.has_file() {
                            let _ = store.resolve_thread_thumbnail(&board_code, thread_no, post);
                        }
                    }
                }
                self.load_you_posts_for_tab(tabs, topo, out, tab_id);
                let is_active = topo.active_tab == Some(tab_id);
                let node_unread = Self::tab_unread_count(topo, tab_id);

                let (target_post, is_initial_load) = {
                    let state = tabs.entry_or_default(tab_id, is_private);
                    let (_is_dead, _unread, target_post, is_initial_load) =
                        state.apply_loaded_thread(remote_thread, is_active, node_unread);
                    self.view_caches
                        .entry_mut(tab_id, is_private)
                        .ensure_comment_contents(state);
                    (target_post, is_initial_load)
                };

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
                        state.set_pending_scroll_realign_nav(Some(
                            crate::model::session::NavTarget::FocusCard {
                                item_no,
                                nested_path: None,
                                is_down: false,
                            },
                        ));
                    }
                    let target_id = post_card_id(item_no);
                    return iced::advanced::widget::operate(find_bounds(target_id)).map(
                        |placement| Message::PostBoundsResolved {
                            placement,
                            is_nav_down: false,
                            scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                        },
                    );
                }

                self.ensure_focused_item_visible(tabs, topo, tab_id);

                if !is_auto_update && is_initial_load {
                    return scroll_to(
                        Id::new(THREAD_SCROLLABLE_ID),
                        AbsoluteOffset { x: 0.0, y: 0.0 },
                        iced::widget::operation::Animation::Instant,
                    );
                }
            }
            Err(err_msg) => {
                let fallback_kind = Self::tab_kind(topo, tab_id);
                let became_404 = {
                    let state = tabs.entry_or_default(tab_id, is_private);
                    state.set_is_auto_updating(false);
                    state.reset_refresh_timer();
                    if err_msg.contains("404") || err_msg.contains("Not Found") {
                        state.mark_dead();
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
                            state.set_thread_data(Some(cached_thread));
                            self.view_caches
                                .entry_mut(tab_id, is_private)
                                .ensure_comment_contents(state);
                        }
                        true
                    } else {
                        false
                    }
                };
                if became_404 {
                    self.sync_tab_unread_badges(tabs, topo, out, tab_id);
                }
            }
        }
        Task::none()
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
        media: &mut bough_iced::MediaCache,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        msg: PostStreamMessage,
    ) -> Task<Message> {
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
                Task::none()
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
                Task::none()
            }
            PostStreamMessage::PostFocused(idx) => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    {
                        let state = tabs.entry_or_default(id, is_private);
                        state.focused_idx = idx;
                        state.set_focused_nested_path(None);
                        self.view_caches
                            .entry_mut(id, is_private)
                            .ensure_comment_content_at(state, idx);
                    }
                    if is_container {
                        self.update_container_unread_counts(tabs, topo, out, id);
                    } else {
                        self.update_thread_unread_count(tabs, topo, out, id);
                    }
                }
                Task::none()
            }
            PostStreamMessage::NestedPostFocused(path) => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    let vcache = self.view_caches.entry_mut(id, is_private);
                    if let Some(&post_no) = path.last() {
                        vcache.ensure_comment_for_nested_path(state, &path, post_no);
                        vcache.ensure_comment_content_for_post_no(state, post_no);
                    }
                    state.set_focused_nested_path(Some(path));
                }
                Task::none()
            }
            PostStreamMessage::Scrolled(viewport) => {
                if let Some(id) = active_id {
                    let font_scale = self.settings.post_font_scale;
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let (realign_nav, view_mode, changed) = {
                        let state = tabs.entry_or_default(id, is_private);
                        let vcache = self.view_caches.entry_mut(id, is_private);
                        let new_y = viewport.absolute_offset().y;
                        let new_content_h = if viewport.content.height > 0.0 {
                            viewport.content.height
                        } else {
                            vcache
                                .measured_layout_cache
                                .read()
                                .ok()
                                .map(|g| g.total_content_height)
                                .filter(|&h| h > 0.0)
                                .unwrap_or(state.content_height)
                        };
                        let y_unchanged = (state.scroll_y - new_y).abs() < 0.5;
                        let within_deadband = state.stream.is_within_scroll_deadband(
                            new_y,
                            viewport.bounds.width,
                            viewport.bounds.height,
                            new_content_h,
                        );
                        let suppress_clamp =
                            std::mem::take(&mut state.suppress_next_scroll_focus_clamp);
                        state.scroll_y = new_y;
                        state.viewport_y = viewport.bounds.y;
                        state.viewport_height = viewport.bounds.height;
                        state.viewport_width = viewport.bounds.width;
                        state.content_height = new_content_h;
                        if within_deadband && state.pending_scroll_realign.is_none() {
                            (None, state.view_mode, false)
                        } else {
                            let inserted = vcache.ensure_comment_contents_for_scroll(state);
                            let nav = state
                                .take_pending_scroll_realign_nav()
                                .filter(|_| inserted && !suppress_clamp);
                            if !suppress_clamp
                                && !y_unchanged
                                && nav.is_none()
                                && state.pending_scroll_realign.is_none()
                                && let Some(ref kind) = active_kind
                            {
                                vcache.clamp_focus_to_viewport_with_card_width(
                                    state,
                                    kind,
                                    &self.compiled_filters,
                                    font_scale,
                                    self.settings.post_card_width_mode,
                                    self.settings.effective_post_card_max_width(),
                                );
                            }
                            (nav, state.view_mode, true)
                        }
                    };
                    if !changed {
                        return Task::none();
                    }
                    if is_container {
                        self.update_container_unread_counts(tabs, topo, out, id);
                    } else {
                        self.update_thread_unread_count(tabs, topo, out, id);
                    }
                    if let (Some(kind), Some(nav)) = (active_kind, realign_nav) {
                        return self.scroll_to_nav_target(tabs, topo, out, &kind, view_mode, nav);
                    }
                }
                Task::none()
            }
            PostStreamMessage::JumpToNewPosts => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(crate::model::command::AppCommand::JumpToNewPosts),
            ),
            PostStreamMessage::JumpToNextYouReply => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(crate::model::command::AppCommand::NavigateNextYouReply),
            ),
            PostStreamMessage::Refresh => self.manual_refresh_active_tab(tabs, topo),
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
                Task::none()
            }
            PostStreamMessage::BackToBoard => {
                if let Some(TabKind::View(ChanRoute::Thread { board_code, .. })) = active_kind {
                    let clean_board = board_code.trim_matches('/').to_lowercase();
                    out.nav_actions.push((
                        None,
                        bough_core::NavAction::FocusOrOpen {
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
                Task::none()
            }
            PostStreamMessage::ToggleExpandMedia(path) => {
                if let (Some(id), Some(kind)) = (active_id, active_kind) {
                    return self.toggle_media_at_path(tabs, topo, id, &kind, path, false);
                }
                Task::none()
            }
            PostStreamMessage::ToggleZoomMedia(path) => {
                if let (Some(id), Some(kind)) = (active_id, active_kind) {
                    return self.toggle_media_zoom_at_path(tabs, topo, id, &kind, path, false);
                }
                Task::none()
            }
            PostStreamMessage::RequestLoadGif(key) => {
                if media.get_gif(&key).is_none() {
                    let priv_bytes = self.client.get_private_media(&key);
                    return Task::perform(
                        async move {
                            let anim = match &key {
                                bough_core::MediaKey::Ephemeral(_) => match priv_bytes {
                                    Some(bytes) => bough_iced::GifAnimation::from_bytes(&bytes),
                                    None => Err("Missing private GIF bytes".to_string()),
                                },
                                bough_core::MediaKey::Disk(path) => {
                                    bough_iced::GifAnimation::load_from_file(path)
                                }
                            };
                            (key, anim)
                        },
                        |(key, animation)| Message::GifLoaded { key, animation },
                    );
                }
                Task::none()
            }
            PostStreamMessage::PlayVideo(url) => {
                let _ = self.media_player.play(&url, self.is_sandboxed());
                Task::none()
            }
            PostStreamMessage::StopVideo => Task::none(),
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
                            if let Some(disk_path) = target.as_disk_path() {
                                let _ = bough_iced::open_native_media_player(
                                    &disk_path.to_string_lossy(),
                                    is_sandboxed,
                                );
                            }
                        } else {
                            let client = self.client.clone();
                            let store_cloned = store.cloned();
                            let op_time = self.op_time_for_tab(tabs, id, post.time);
                            return Task::perform(
                                download_thread_post_original(
                                    client,
                                    store_cloned,
                                    board_code,
                                    thread_no,
                                    op_time,
                                    post,
                                ),
                                move |(p_no, result)| {
                                    if let Ok(key) = &result
                                        && let Some(disk_path) = key.as_disk_path()
                                    {
                                        let _ = bough_iced::open_native_media_player(
                                            &disk_path.to_string_lossy(),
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
                Task::none()
            }
            PostStreamMessage::SelectPostAndSwitchView { post_no, mode } => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.view_mode = mode;
                    if state.jump_to_local_post(post_no).is_some() {
                        state.pending_scroll_target = Some(post_no);
                    }
                }
                Task::none()
            }
            PostStreamMessage::CloseOverlay => {
                if let Some(id) = active_id
                    && let Some(state) = tabs.get_mut(id)
                {
                    state.stream.clear_expanded_media();
                }
                Task::none()
            }
            PostStreamMessage::BacklinkClicked(_) => Task::none(),
            PostStreamMessage::OpenThread {
                board_code,
                thread_no,
                post_no,
            } => self.open_cross_thread_tab(topo, out, board_code, thread_no, Some(post_no)),
            PostStreamMessage::QuoteLeftClicked { path, target } => match target {
                QuoteTarget::Local(quoted_no) => {
                    if let Some(id) = active_id {
                        let is_private = self.is_tab_private(tabs, topo, id);
                        let state = tabs.entry_or_default(id, is_private);
                        state.toggle_quote_at_path(path, quoted_no);
                    }
                    Task::none()
                }
                QuoteTarget::CrossThread {
                    board_code,
                    thread_no,
                    post_no,
                } => self.open_cross_thread_tab(topo, out, board_code, thread_no, post_no),
                QuoteTarget::CrossBoard(board_code) => self.open_cross_board_tab(topo, out, board_code),
                QuoteTarget::Url(url) => {
                    out.cross_url_actions.push(bough_iced::CrossUrlRequest {
                        source_tab: active_id,
                        url,
                        mode: bough_iced::CrossUrlMode::OpenChild,
                    });
                    Task::none()
                }
            },
            PostStreamMessage::QuoteRightClicked { target } => match target {
                QuoteTarget::Local(quoted_no) => {
                    if let Some(id) = active_id {
                        let is_private = self.is_tab_private(tabs, topo, id);
                        let nav_opt = {
                            let state = tabs.entry_or_default(id, is_private);
                            state.jump_to_local_post(quoted_no).map(|_| {
                                (
                                    crate::model::session::NavTarget::FocusCard {
                                        item_no: quoted_no,
                                        nested_path: None,
                                        is_down: false,
                                    },
                                    state.view_mode,
                                )
                            })
                        };
                        if let (Some(kind), Some((nav, view_mode))) = (active_kind, nav_opt) {
                            return self.scroll_to_nav_target(tabs, topo, out, &kind, view_mode, nav);
                        }
                    }
                    Task::none()
                }
                QuoteTarget::CrossThread {
                    board_code,
                    thread_no,
                    post_no,
                } => self.open_cross_thread_tab(topo, out, board_code, thread_no, post_no),
                QuoteTarget::CrossBoard(board_code) => self.open_cross_board_tab(topo, out, board_code),
                QuoteTarget::Url(url) => {
                    out.cross_url_actions.push(bough_iced::CrossUrlRequest {
                        source_tab: active_id,
                        url,
                        mode: bough_iced::CrossUrlMode::OpenChild,
                    });
                    Task::none()
                }
            },
            PostStreamMessage::CommentAction {
                path,
                post_no,
                action,
            } => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let outcome = {
                        let state = tabs.entry_or_default(id, is_private);
                        self.view_caches.entry_mut(id, is_private).apply_comment_action(
                            state,
                            active_kind.as_ref(),
                            path.clone(),
                            post_no,
                            action,
                        )
                    };
                    match outcome {
                        crate::gui::app::state::CommentInteractionOutcome::QuoteClicked(target) => {
                            return self.update_inner(
                                tabs,
                                media,
                                topo,
                                out,
                                Message::PostStream(PostStreamMessage::QuoteLeftClicked {
                                    path,
                                    target,
                                }),
                            );
                        }
                        crate::gui::app::state::CommentInteractionOutcome::QuoteSecondaryClicked(
                            target,
                        ) => {
                            return self.update_inner(
                                tabs,
                                media,
                                topo,
                                out,
                                Message::PostStream(PostStreamMessage::QuoteRightClicked {
                                    target,
                                }),
                            );
                        }
                        crate::gui::app::state::CommentInteractionOutcome::ScrollDelta(delta) => {
                            let scroller_id = if is_container {
                                Id::new(CONTAINER_SCROLLABLE_ID)
                            } else {
                                Id::new(THREAD_SCROLLABLE_ID)
                            };
                            return scroll_by(
                                scroller_id,
                                AbsoluteOffset { x: 0.0, y: delta },
                                iced::widget::operation::Animation::Instant,
                            );
                        }
                        crate::gui::app::state::CommentInteractionOutcome::None => {}
                    }
                }
                Task::none()
            }
            PostStreamMessage::CommentBodyEvent {
                path,
                post_no,
                event,
            } => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let outcome = {
                        let state = tabs.entry_or_default(id, is_private);
                        self.view_caches
                            .entry_mut(id, is_private)
                            .apply_comment_body_event(
                                state,
                                active_kind.as_ref(),
                                path.clone(),
                                post_no,
                                event,
                            )
                    };
                    match outcome {
                        crate::gui::app::state::CommentInteractionOutcome::QuoteClicked(target) => {
                            return self.update_inner(
                                tabs,
                                media,
                                topo,
                                out,
                                Message::PostStream(PostStreamMessage::QuoteLeftClicked {
                                    path,
                                    target,
                                }),
                            );
                        }
                        crate::gui::app::state::CommentInteractionOutcome::QuoteSecondaryClicked(
                            target,
                        ) => {
                            return self.update_inner(
                                tabs,
                                media,
                                topo,
                                out,
                                Message::PostStream(PostStreamMessage::QuoteRightClicked {
                                    target,
                                }),
                            );
                        }
                        crate::gui::app::state::CommentInteractionOutcome::ScrollDelta(delta) => {
                            let scroller_id = if is_container {
                                Id::new(CONTAINER_SCROLLABLE_ID)
                            } else {
                                Id::new(THREAD_SCROLLABLE_ID)
                            };
                            return scroll_by(
                                scroller_id,
                                AbsoluteOffset { x: 0.0, y: delta },
                                iced::widget::operation::Animation::Instant,
                            );
                        }
                        crate::gui::app::state::CommentInteractionOutcome::None => {}
                    }
                }
                Task::none()
            }
            PostStreamMessage::CommentRightClicked {
                path,
                post_no,
                point,
            } => {
                if let Some(id) = active_id {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let target_opt = {
                        let state = tabs.entry_or_default(id, is_private);
                        self.view_caches
                            .entry_mut(id, is_private)
                            .apply_comment_right_click(state, active_kind.as_ref(), path, post_no, point)
                    };
                    if let Some(target) = target_opt {
                        return self.update_inner(
                            tabs,
                            media,
                            topo,
                            out,
                            Message::PostStream(PostStreamMessage::QuoteRightClicked { target }),
                        );
                    }
                }
                Task::none()
            }
            PostStreamMessage::ToggleQuickReply => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(crate::model::command::AppCommand::ToggleQuickReply),
            ),
            PostStreamMessage::QuotePost(post_no) => self.handle_quick_reply_message(
                tabs,
                topo,
                out,
                crate::gui::components::quick_reply::QuickReplyMessage::QuotePost(post_no),
            ),
            PostStreamMessage::QuotePostInThread {
                board_code,
                thread_no,
                post_no,
            } => self.handle_quick_reply_message(
                tabs,
                topo,
                out,
                crate::gui::components::quick_reply::QuickReplyMessage::QuotePostWithContext {
                    board_code,
                    thread_no,
                    post_no,
                },
            ),
            PostStreamMessage::TogglePostYou(post_no) => {
                if let Some(id) = active_id {
                    self.toggle_post_you_on_tab(tabs, topo, out, id, post_no);
                }
                Task::none()
            }
            PostStreamMessage::OpenDeletePost(post_no) => self.handle_quick_reply_message(
                tabs,
                topo,
                out,
                crate::gui::components::quick_reply::QuickReplyMessage::OpenDeleteConfirm {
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
                Task::none()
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
                Task::none()
            }
            PostStreamMessage::ScreenshotSelectedPosts => self.trigger_active_screenshot(
                tabs,
                topo,
                crate::gui::app::state::ScreenshotScope::SelectedOrFocused,
            ),
            PostStreamMessage::ScreenshotThread => self.trigger_active_screenshot(
                tabs,
                topo,
                crate::gui::app::state::ScreenshotScope::EntireThread,
            ),
        }
    }

    pub(crate) fn trigger_active_screenshot(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        scope: crate::gui::app::state::ScreenshotScope,
    ) -> Task<Message> {
        let Some(active_id) = topo.active_tab else {
            return Task::none();
        };
        match crate::gui::screenshot::prepare_tab_screenshot_job(self, tabs, topo, active_id, scope)
        {
            Ok(job) => {
                let tab_id = job.tab_id;
                let filename = job.plan.filename.clone();
                let copy_to_clipboard = job.copy_to_clipboard;
                if let Some(state) = tabs.get_mut(tab_id) {
                    state.set_screenshot_in_progress_status(
                        "⏳ Capturing screenshot...".to_string(),
                    );
                }
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || job.execute())
                            .await
                            .map_err(|e| format!("Screenshot worker failed: {}", e))?
                    },
                    move |result| Message::ScreenshotCompleted {
                        tab_id,
                        filename,
                        copy_to_clipboard,
                        result,
                    },
                )
            }
            Err(err) => {
                if let Some(state) = tabs.get_mut(active_id) {
                    state.set_screenshot_status(Some(format!("⚠ {}", err)));
                }
                Task::perform(
                    async move {
                        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                        active_id
                    },
                    Message::ExpireScreenshotStatus,
                )
            }
        }
    }
}
