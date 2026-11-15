use iced::widget::operation::scrollable::{scroll_by, scroll_to, AbsoluteOffset};
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::tasks::{download_thread_post_original, fetch_board};
use crate::gui::app::IcedApp;
use crate::gui::components::container_merged_view::CONTAINER_SCROLLABLE_ID;
use crate::gui::components::thread_view::{post_card_id, THREAD_SCROLLABLE_ID};
use crate::gui::components::PostStreamMessage;
use crate::gui::operation::find_bounds;
use crate::model::api::post::QuoteTarget;
use crate::model::api::Thread;
use crate::model::tab::{ChanRoute, ChanTabNodeExt, ChanTabTreeExt, TabId, TabKind};

impl IcedApp {
    /// Removes `id` and all its recursive descendants from `self.tab_tree`, recording the closed
    /// subtree in `closed_tabs` (unless it is a childless `TabKind::Blank` tab), moving their
    /// `TabSession` entries into `self.closed_tab_sessions`, and clearing `pinned_tab_id` if needed.
    pub(crate) fn remove_tab_and_sessions(&mut self, id: TabId) {
        if let Some(subtree) = self.tab_tree.extract_subtree(id) {
            for node in &subtree.nodes {
                let removed_id = node.id;
                if let Some(session) = self.tab_states.remove(&removed_id) {
                    self.closed_tab_sessions.insert(removed_id, session);
                }
                if self.quick_reply_window.pinned_tab_id == Some(removed_id) {
                    self.quick_reply_window.pinned_tab_id = None;
                }
            }
            self.tab_tree.push_closed_tab(subtree);
            self.prune_closed_tab_sessions();
        }
    }

    /// Projects `unread_count`, `unread_you_count`, and `is_dead` from `TabSession` onto the corresponding `TabNode`.
    pub(crate) fn sync_tab_unread_badges(&mut self, tab_id: TabId) {
        let Some(state) = self.tab_states.get(&tab_id) else {
            return;
        };
        let unread = state.unread_count;
        let unread_you = state.unread_you_count;
        let is_dead = state.is_dead();
        self.tab_tree
            .sync_tab_badges(tab_id, unread, unread_you, is_dead);
        for w in self.app_windows.values_mut() {
            w.tab_tree
                .sync_tab_badges(tab_id, unread, unread_you, is_dead);
        }
        if self.plugin_ctx.is_some() {
            let badge = self
                .tab_tree
                .nodes
                .get(&tab_id)
                .map(|n| n.badge.clone())
                .unwrap_or_else(|| bough_core::TabBadge {
                    primary_count: unread,
                    highlight_count: if unread > 0 { unread_you } else { 0 },
                    highlight_label: (unread > 0 && unread_you > 0).then(|| "(You)".to_string()),
                    alert_label: is_dead.then(|| "404".to_string()),
                });
            self.pending_outcome.badge_updates.push((tab_id, badge));
        }
    }

    /// Unified handler for manual (`ThreadLoaded`) and background (`ThreadAutoUpdated`) thread fetch results,
    /// including 404 local `ArchiveStore` fallback recovery, comment hydration, and `TabNode` badge projection.
    pub(crate) fn apply_thread_fetch_result(
        &mut self,
        tab_id: TabId,
        result: Result<Thread, String>,
        is_auto_update: bool,
    ) -> Task<Message> {
        if !is_auto_update {
            self.is_refreshing = false;
        }
        match result {
            Ok(remote_thread) => {
                self.load_you_posts_for_tab(tab_id);
                let is_active = self.tab_tree.active_tab_id == Some(tab_id)
                    || self
                        .app_windows
                        .values()
                        .any(|w| w.tab_tree.active_tab_id == Some(tab_id));
                let node_unread = self
                    .find_node_any_window(tab_id)
                    .map(|n| n.unread_count())
                    .unwrap_or(0);

                let (target_post, is_initial_load) = {
                    let state = self.tab_states.entry(tab_id).or_default();
                    let (_is_dead, _unread, target_post, is_initial_load) =
                        state.apply_loaded_thread(remote_thread, is_active, node_unread);
                    (target_post, is_initial_load)
                };

                for state in self.tab_states.values_mut() {
                    if state.merged_container_thread_ids.contains(&tab_id) {
                        state.merged_container_thread_ids.clear();
                    }
                }

                self.sync_tab_unread_badges(tab_id);

                if !is_auto_update && let Some(item_no) = target_post {
                    if let Some(state) = self.tab_states.get_mut(&tab_id) {
                        state.pending_scroll_realign =
                            Some(crate::model::session::NavTarget::FocusCard {
                                item_no,
                                nested_path: None,
                                is_down: false,
                            });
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

                self.ensure_focused_item_visible(tab_id);

                if !is_auto_update && is_initial_load {
                    return scroll_to(
                        Id::new(THREAD_SCROLLABLE_ID),
                        AbsoluteOffset { x: 0.0, y: 0.0 },
                        iced::widget::operation::Animation::Instant,
                    );
                }
            }
            Err(err_msg) => {
                let is_private = self.is_tab_private(tab_id);
                let fallback_kind = self.find_node_any_window(tab_id).map(|n| n.kind.clone());
                let state = self.tab_states.entry(tab_id).or_default();
                state.is_auto_updating = false;
                state.reset_refresh_timer();
                if err_msg.contains("404") || err_msg.contains("Not Found") {
                    state.is_dead = true;
                    if !is_private && state.thread_data.is_none() {
                        let store = crate::model::archive_store::ArchiveStore::new(
                            &self.settings.storage_directory,
                        );
                        if let Some(TabKind::View(ChanRoute::Thread {
                            board_code,
                            thread_no,
                            ..
                        })) = fallback_kind.as_ref()
                            && let Some(cached_thread) = store.load_thread(board_code, *thread_no)
                        {
                            state.thread_data = Some(cached_thread);
                            state.ensure_comment_contents();
                        }
                    }
                    self.sync_tab_unread_badges(tab_id);
                }
            }
        }
        Task::none()
    }

    pub fn update_thread_unread_count(&mut self, tab_id: TabId) {
        let node_unread = self
            .tab_tree
            .nodes
            .get(&tab_id)
            .map(|n| n.unread_count())
            .unwrap_or(0);
        if let Some(state) = self.tab_states.get_mut(&tab_id) {
            if state.unread_count == 0 && node_unread > 0 {
                state.unread_count = node_unread;
            }
            let _ = state.update_unread_count();
        } else {
            return;
        }
        self.sync_tab_unread_badges(tab_id);
    }

    pub fn update_container_unread_counts(&mut self, container_id: TabId) {
        let child_threads = self.tab_tree.collect_child_threads(container_id);
        let any_child_unread = child_threads.iter().any(|child_info| {
            let child_id = child_info.tab_id;
            let node_unread = self
                .tab_tree
                .nodes
                .get(&child_id)
                .is_some_and(|n| n.unread_count() > 0 || n.unread_you_count() > 0);
            let state_unread = self
                .tab_states
                .get(&child_id)
                .is_some_and(|s| s.unread_count > 0 || s.unread_you_count > 0);
            node_unread || state_unread
        });
        if !any_child_unread {
            return;
        }

        let Some(progress) = self
            .tab_states
            .get(&container_id)
            .and_then(|s| s.compute_container_unread_progress())
        else {
            return;
        };

        for child_info in child_threads {
            let key = (child_info.board_code.clone(), child_info.thread_no);
            let child_id = child_info.tab_id;
            let child_node_unread = self
                .tab_tree
                .nodes
                .get(&child_id)
                .map(|n| n.unread_count())
                .unwrap_or(0);
            let container_remaining = progress
                .remaining_in_container
                .get(&key)
                .copied()
                .unwrap_or(0);
            let max_seen_post_no = progress.max_seen_per_thread.get(&key).copied();

            if let Some(child_state) = self.tab_states.get_mut(&child_id) {
                let new_unread = child_state.reconcile_child_unread(
                    child_node_unread,
                    max_seen_post_no,
                    container_remaining,
                    progress.is_at_bottom,
                );
                let new_you = child_state.unread_you_count;
                if let Some(node) = self.tab_tree.nodes.get_mut(&child_id) {
                    node.set_unread_count(new_unread);
                    node.set_unread_you_count(new_you);
                    if self.plugin_ctx.is_some() {
                        self.pending_outcome
                            .badge_updates
                            .push((child_id, node.badge.clone()));
                    }
                }
            } else if max_seen_post_no.is_some() {
                if let Some(node) = self.tab_tree.nodes.get_mut(&child_id) {
                    let capped = node.unread_count().min(container_remaining);
                    node.set_unread_count(capped);
                    if capped == 0 {
                        node.set_unread_you_count(0);
                    }
                    if self.plugin_ctx.is_some() {
                        self.pending_outcome
                            .badge_updates
                            .push((child_id, node.badge.clone()));
                    }
                }
            } else if progress.is_at_bottom
                && let Some(node) = self.tab_tree.nodes.get_mut(&child_id)
            {
                node.set_unread_count(0);
                node.set_unread_you_count(0);
                if self.plugin_ctx.is_some() {
                    self.pending_outcome
                        .badge_updates
                        .push((child_id, node.badge.clone()));
                }
            }
        }
    }

    pub(crate) fn handle_post_stream_message(&mut self, msg: PostStreamMessage) -> Task<Message> {
        let active_id = self.tab_tree.active_tab_id;
        let active_kind = self.tab_tree.get_active_tab().map(|t| t.kind.clone());
        let is_container = matches!(active_kind, Some(TabKind::Container));

        match msg {
            PostStreamMessage::ViewModeChanged(mode) => {
                if let Some(id) = active_id {
                    let board_code = match &active_kind {
                        Some(TabKind::View(ChanRoute::Thread { board_code, .. })) => board_code.as_str(),
                        _ => "",
                    };
                    let state = self.tab_states.entry(id).or_default();
                    state.apply_view_mode(mode, board_code, &self.compiled_filters);
                }
                Task::none()
            }
            PostStreamMessage::FilterChanged(q) => {
                if let Some(id) = active_id {
                    let board_code = match &active_kind {
                        Some(TabKind::View(ChanRoute::Thread { board_code, .. })) => board_code.as_str(),
                        _ => "",
                    };
                    let state = self.tab_states.entry(id).or_default();
                    state.apply_search_filter(q, board_code, &self.compiled_filters);
                }
                Task::none()
            }
            PostStreamMessage::PostFocused(idx) => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.focused_idx = idx;
                    state.focused_nested_path = None;
                    state.ensure_comment_content_at(idx);
                    if is_container {
                        self.update_container_unread_counts(id);
                    } else {
                        self.update_thread_unread_count(id);
                    }
                }
                Task::none()
            }
            PostStreamMessage::NestedPostFocused(path) => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(&post_no) = path.last() {
                        state.ensure_comment_for_nested_path(path.clone(), post_no);
                        state.ensure_comment_content_for_post_no(post_no);
                    }
                    state.focused_nested_path = Some(path);
                }
                Task::none()
            }
            PostStreamMessage::Scrolled(viewport) => {
                if let Some(id) = active_id {
                    let font_scale = self.settings.post_font_scale;
                    let (realign_nav, view_mode, changed) = {
                        let state = self.tab_states.entry(id).or_default();
                        let new_y = viewport.absolute_offset().y;
                        let new_content_h = viewport.content.height;
                        let y_unchanged = (state.scroll_y - new_y).abs() < 0.5;
                        let h_unchanged = (state.content_height - new_content_h).abs() < 1.0;
                        let suppress_clamp =
                            std::mem::take(&mut state.suppress_next_scroll_focus_clamp);
                        state.scroll_y = new_y;
                        state.viewport_y = viewport.bounds.y;
                        state.viewport_height = viewport.bounds.height;
                        state.viewport_width = viewport.bounds.width;
                        state.content_height = new_content_h;
                        if y_unchanged && h_unchanged && state.pending_scroll_realign.is_none() {
                            (None, state.view_mode, false)
                        } else {
                            let inserted = state.ensure_comment_contents_for_scroll();
                            let nav = state
                                .pending_scroll_realign
                                .take()
                                .filter(|_| inserted && !suppress_clamp);
                            if !suppress_clamp
                                && !y_unchanged
                                && nav.is_none()
                                && state.pending_scroll_realign.is_none()
                                && let Some(ref kind) = active_kind
                            {
                                state.clamp_focus_to_viewport(
                                    kind,
                                    &self.compiled_filters,
                                    font_scale,
                                );
                            }
                            (nav, state.view_mode, true)
                        }
                    };
                    if !changed {
                        return Task::none();
                    }
                    if is_container {
                        self.update_container_unread_counts(id);
                    } else {
                        self.update_thread_unread_count(id);
                    }
                    if let (Some(kind), Some(nav)) = (active_kind, realign_nav) {
                        return self.scroll_to_nav_target(&kind, view_mode, nav);
                    }
                }
                Task::none()
            }
            PostStreamMessage::JumpToNewPosts => {
                self.update(Message::CommandTriggered(
                    crate::model::command::AppCommand::JumpToNewPosts,
                ))
            }
            PostStreamMessage::JumpToNextYouReply => {
                self.update(Message::CommandTriggered(
                    crate::model::command::AppCommand::NavigateNextYouReply,
                ))
            }
            PostStreamMessage::Refresh => self.manual_refresh_active_tab(),
            PostStreamMessage::ToggleAutoUpdate => {
                if let Some(id) = active_id
                    && matches!(active_kind, Some(TabKind::View(ChanRoute::Thread { .. })))
                {
                    let global_default = self.settings.auto_update_threads;
                    let state = self.tab_states.entry(id).or_default();
                    state.toggle_auto_update(global_default);
                } else {
                    self.settings.auto_update_threads = !self.settings.auto_update_threads;
                    self.pending_outcome.save_settings = true;
                }
                Task::none()
            }
            PostStreamMessage::BackToBoard => {
                if let Some(TabKind::View(ChanRoute::Thread { board_code, .. })) = active_kind {
                    if self.plugin_ctx.is_some() {
                        let clean_board = board_code.trim_matches('/').to_lowercase();
                        self.pending_outcome.nav_actions.push((
                            None,
                            bough_core::NavAction::FocusOrOpen {
                                route: ChanRoute::Board {
                                    board_code: clean_board.clone(),
                                    page: 1,
                                    site: "4chan".to_string(),
                                },
                                title: format!("/{}/ - Board", clean_board),
                                focus: true,
                            },
                        ));
                        return Task::none();
                    }
                    let (tab_id, was_existing) =
                        self.tab_tree.open_or_select_board(None, &board_code, "4chan");
                    if was_existing {
                        self.trigger_tab_blink(tab_id);
                        return self.switch_to_active_tab();
                    }
                    self.is_refreshing = true;
                    let fetch_dir = self.fetch_storage_dir_for_tab(tab_id);
                    return fetch_board(
                        tab_id,
                        &board_code,
                        1,
                        fetch_dir,
                    );
                }
                Task::none()
            }
            PostStreamMessage::ToggleExpandMedia(path) => {
                if let (Some(id), Some(kind)) = (active_id, active_kind) {
                    return self.toggle_media_at_path(id, &kind, path, false);
                }
                Task::none()
            }
            PostStreamMessage::RequestLoadGif(path) => {
                if !self.gif_cache.contains_key(&path) {
                    return Task::perform(
                        async move {
                            (
                                path.clone(),
                                crate::gui::gif::GifAnimation::load_from_file(&path),
                            )
                        },
                        |(path, animation)| Message::GifLoaded { path, animation },
                    );
                }
                Task::none()
            }
            PostStreamMessage::PlayVideo(url) => {
                if let Some(player) = &self.video_player {
                    let _ = player.play(&url);
                }
                Task::none()
            }
            PostStreamMessage::StopVideo => {
                if let Some(player) = &self.video_player {
                    let _ = player.stop();
                }
                Task::none()
            }
            PostStreamMessage::OpenMediaExternal(post_no) => {
                if let (Some(id), Some(kind)) = (active_id, active_kind) {
                    let storage_dir = self.media_storage_dir_for_tab(id);
                    let state = self.tab_states.entry(id).or_default();
                    if let Some((post, thread_no, board_code)) =
                        state.post_with_context_by_no(&kind, post_no)
                        && post.has_file()
                    {
                        let store = crate::model::archive_store::ArchiveStore::new(&storage_dir);
                        if let Some(target) =
                            store.get_existing_thread_media(&board_code, thread_no, &post)
                        {
                            let _ =
                                crate::gui::video::open_native_player(&target.to_string_lossy());
                        } else {
                            return Task::perform(
                                download_thread_post_original(
                                    storage_dir,
                                    board_code,
                                    thread_no,
                                    post,
                                ),
                                move |(p_no, result)| {
                                    if let Ok(p) = &result {
                                        let _ = crate::gui::video::open_native_player(
                                            &p.to_string_lossy(),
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
                    let state = self.tab_states.entry(id).or_default();
                    state.view_mode = mode;
                    if state.jump_to_local_post(post_no).is_some() {
                        state.pending_scroll_target = Some(post_no);
                    }
                }
                Task::none()
            }
            PostStreamMessage::CloseOverlay => {
                if let Some(player) = &self.video_player {
                    let _ = player.stop();
                }
                if let Some(id) = active_id {
                    self.tab_states.entry(id).or_default().expanded_media.clear();
                }
                Task::none()
            }
            PostStreamMessage::BacklinkClicked(_) => Task::none(),
            PostStreamMessage::OpenThread {
                board_code,
                thread_no,
                post_no,
            } => self.open_cross_thread_tab(board_code, thread_no, Some(post_no)),
            PostStreamMessage::QuoteLeftClicked { path, target } => match target {
                QuoteTarget::Local(quoted_no) => {
                    if let Some(id) = active_id {
                        let state = self.tab_states.entry(id).or_default();
                        state.toggle_quote_at_path(path, quoted_no);
                    }
                    Task::none()
                }
                QuoteTarget::CrossThread {
                    board_code,
                    thread_no,
                    post_no,
                } => self.open_cross_thread_tab(board_code, thread_no, post_no),
                QuoteTarget::CrossBoard(board_code) => self.open_cross_board_tab(board_code),
                QuoteTarget::Url(url) => {
                    if self.plugin_ctx.is_some() {
                        self.pending_outcome
                            .cross_url_actions
                            .push(bough_iced::CrossUrlRequest {
                                source_tab: active_id,
                                url,
                                mode: bough_iced::CrossUrlMode::OpenChild,
                            });
                    } else {
                        let _ = crate::gui::video::open_native_player(&url);
                    }
                    Task::none()
                }
            },
            PostStreamMessage::QuoteRightClicked { target } => match target {
                QuoteTarget::Local(quoted_no) => {
                    if let Some(id) = active_id {
                        let nav_opt = {
                            let state = self.tab_states.entry(id).or_default();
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
                            return self.scroll_to_nav_target(&kind, view_mode, nav);
                        }
                    }
                    Task::none()
                }
                QuoteTarget::CrossThread {
                    board_code,
                    thread_no,
                    post_no,
                } => self.open_cross_thread_tab(board_code, thread_no, post_no),
                QuoteTarget::CrossBoard(board_code) => self.open_cross_board_tab(board_code),
                QuoteTarget::Url(url) => {
                    if self.plugin_ctx.is_some() {
                        self.pending_outcome
                            .cross_url_actions
                            .push(bough_iced::CrossUrlRequest {
                                source_tab: active_id,
                                url,
                                mode: bough_iced::CrossUrlMode::OpenChild,
                            });
                    } else {
                        let _ = crate::gui::video::open_native_player(&url);
                    }
                    Task::none()
                }
            },
            PostStreamMessage::CommentAction {
                path,
                post_no,
                action,
            } => {
                if let Some(id) = active_id {
                    let outcome = {
                        let state = self.tab_states.entry(id).or_default();
                        state.apply_comment_action(active_kind.as_ref(), path.clone(), post_no, action)
                    };
                    match outcome {
                        crate::gui::app::state::CommentInteractionOutcome::QuoteClicked(target) => {
                            return self.update(Message::PostStream(
                                PostStreamMessage::QuoteLeftClicked { path, target },
                            ));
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
                    let target_opt = {
                        let state = self.tab_states.entry(id).or_default();
                        state.apply_comment_right_click(active_kind.as_ref(), path, post_no, point)
                    };
                    if let Some(target) = target_opt {
                        return self.update(Message::PostStream(
                            PostStreamMessage::QuoteRightClicked { target },
                        ));
                    }
                }
                Task::none()
            }
            PostStreamMessage::ToggleQuickReply => {
                self.update(Message::CommandTriggered(
                    crate::model::command::AppCommand::ToggleQuickReply,
                ))
            }
            PostStreamMessage::QuotePost(post_no) => {
                self.handle_quick_reply_message(
                    crate::gui::components::quick_reply::QuickReplyMessage::QuotePost(post_no),
                )
            }
            PostStreamMessage::TogglePostYou(post_no) => {
                if let Some(id) = active_id {
                    self.toggle_post_you_on_tab(id, post_no);
                }
                Task::none()
            }
            PostStreamMessage::OpenDeletePost(post_no) => {
                self.handle_quick_reply_message(
                    crate::gui::components::quick_reply::QuickReplyMessage::OpenDeleteConfirm {
                        post_no,
                        board_code: String::new(),
                        has_file: false,
                    },
                )
            }
            PostStreamMessage::QuickReply(qr_msg) => self.handle_quick_reply_message(qr_msg),
            PostStreamMessage::ToggleSelectPost(post_no) => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.toggle_post_selection(post_no);
                    if let Some(ref kind) = active_kind {
                        state.ensure_focused_visible(kind, &self.compiled_filters);
                    }
                }
                Task::none()
            }
            PostStreamMessage::ClearSelectedPosts => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.clear_post_selection();
                    if let Some(ref kind) = active_kind {
                        state.ensure_focused_visible(kind, &self.compiled_filters);
                    }
                }
                Task::none()
            }
            PostStreamMessage::ScreenshotSelectedPosts => {
                self.trigger_active_screenshot(crate::gui::app::state::ScreenshotScope::SelectedOrFocused)
            }
            PostStreamMessage::ScreenshotThread => {
                self.trigger_active_screenshot(crate::gui::app::state::ScreenshotScope::EntireThread)
            }
        }
    }

    pub(crate) fn trigger_active_screenshot(
        &mut self,
        scope: crate::gui::app::state::ScreenshotScope,
    ) -> Task<Message> {
        let Some(active_id) = self.tab_tree.active_tab_id else {
            return Task::none();
        };
        match crate::gui::screenshot::prepare_tab_screenshot_job(self, active_id, scope) {
            Ok(job) => {
                let tab_id = job.tab_id;
                let filename = job.plan.filename.clone();
                let copy_to_clipboard = job.copy_to_clipboard;
                if let Some(state) = self.tab_states.get_mut(&tab_id) {
                    state.set_screenshot_in_progress_status("⏳ Capturing screenshot...".to_string());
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
                if let Some(state) = self.tab_states.get_mut(&active_id) {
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
