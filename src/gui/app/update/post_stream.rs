use std::collections::HashMap;
use iced::widget::operation::scrollable::{scroll_by, snap_to, AbsoluteOffset, RelativeOffset};
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::tasks::{download_thread_post_original, fetch_board};
use crate::gui::app::IcedApp;
use crate::gui::components::container_merged_view::{
    container_post_card_id, CONTAINER_SCROLLABLE_ID,
};
use crate::gui::components::thread_view::{post_card_id, THREAD_SCROLLABLE_ID};
use crate::gui::components::PostStreamMessage;
use crate::gui::operation::find_bounds;
use crate::model::api::post::QuoteTarget;
use crate::model::tab::{TabId, TabKind};

impl IcedApp {
    pub fn update_thread_unread_count(&mut self, tab_id: TabId) {
        let node_unread = self
            .tab_tree
            .nodes
            .get(&tab_id)
            .map(|n| n.unread_count)
            .unwrap_or(0);
        let unread = if let Some(state) = self.tab_states.get_mut(&tab_id) {
            if state.unread_count == 0 && node_unread > 0 {
                state.unread_count = node_unread;
            }
            state.update_unread_count()
        } else {
            return;
        };
        if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
            node.unread_count = unread;
        }
    }

    pub fn update_container_unread_counts(&mut self, container_id: TabId) {
        let state = match self.tab_states.get(&container_id) {
            Some(s) => s,
            None => return,
        };

        let total_posts = state.merged_posts.len();
        if total_posts == 0 {
            return;
        }

        let is_at_bottom = state.content_height > state.viewport_height
            && state.scroll_y > 0.0
            && state.scroll_y >= state.content_height - state.viewport_height - 60.0;

        let max_reached = if is_at_bottom {
            total_posts.saturating_sub(1)
        } else {
            let mut reached = state.focused_idx;
            if state.scroll_y > 0.0
                && state.content_height > state.viewport_height
                && state.viewport_height > 0.0
            {
                let scroll_bottom = state.scroll_y + state.viewport_height;
                let progress = (scroll_bottom / state.content_height).clamp(0.0, 1.0);
                let passed_posts = ((total_posts as f32) * progress).floor() as usize;
                if passed_posts > 0 {
                    reached = reached.max(passed_posts - 1);
                }
            }
            reached.min(total_posts.saturating_sub(1))
        };

        let mut remaining_in_container: HashMap<(String, u64), usize> = HashMap::new();
        if max_reached + 1 < total_posts {
            for item in &state.merged_posts[(max_reached + 1)..] {
                let key = (item.board_code.clone(), item.thread_no);
                *remaining_in_container.entry(key).or_insert(0) += 1;
            }
        }

        let mut max_seen_per_thread: HashMap<(String, u64), u64> = HashMap::new();
        for item in &state.merged_posts[..=max_reached] {
            let key = (item.board_code.clone(), item.thread_no);
            let entry = max_seen_per_thread.entry(key).or_insert(item.post.no);
            if item.post.no > *entry {
                *entry = item.post.no;
            }
        }

        let child_threads = self.tab_tree.collect_child_threads(container_id);
        for child_info in child_threads {
            let key = (child_info.board_code.clone(), child_info.thread_no);
            let child_id = child_info.tab_id;
            let child_node_unread = self
                .tab_tree
                .nodes
                .get(&child_id)
                .map(|n| n.unread_count)
                .unwrap_or(0);
            let container_remaining = remaining_in_container.get(&key).copied().unwrap_or(0);

            if let Some(&max_post_no) = max_seen_per_thread.get(&key) {
                if let Some(child_state) = self.tab_states.get_mut(&child_id) {
                    if child_state.unread_count == 0 && child_node_unread > 0 {
                        child_state.unread_count = child_node_unread;
                    }

                    if let Some(thread) = &child_state.thread_data {
                        if let Some(pos) = thread.posts.iter().position(|p| p.no == max_post_no) {
                            let total = thread.posts.len();
                            let remaining = total.saturating_sub(pos + 1);
                            child_state.unread_count = child_state.unread_count.min(remaining);
                        }
                    } else {
                        child_state.unread_count = child_state.unread_count.min(container_remaining);
                    }

                    let new_unread = child_state.unread_count;
                    if let Some(node) = self.tab_tree.nodes.get_mut(&child_id) {
                        node.unread_count = new_unread;
                    }
                } else if let Some(node) = self.tab_tree.nodes.get_mut(&child_id) {
                    node.unread_count = node.unread_count.min(container_remaining);
                }
            } else if is_at_bottom {
                if let Some(child_state) = self.tab_states.get_mut(&child_id) {
                    child_state.unread_count = 0;
                }
                if let Some(node) = self.tab_tree.nodes.get_mut(&child_id) {
                    node.unread_count = 0;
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
                        Some(TabKind::Thread { board_code, .. }) => board_code.as_str(),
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
                        Some(TabKind::Thread { board_code, .. }) => board_code.as_str(),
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
                        if !state.comment_contents.contains_key(&path)
                            && let Some(ref kind) = active_kind
                            && let Some((post, _, _)) = state.post_with_context_by_no(kind, post_no)
                            && let Some(clean) = post.clean_com()
                        {
                            state.comment_contents.insert(
                                path.clone(),
                                iced::widget::text_editor::Content::with_text(&clean),
                            );
                        }
                        state.ensure_comment_content_for_post_no(post_no);
                    }
                    state.focused_nested_path = Some(path);
                }
                Task::none()
            }
            PostStreamMessage::Scrolled(viewport) => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.scroll_y = viewport.absolute_offset().y;
                    state.viewport_y = viewport.bounds.y;
                    state.viewport_height = viewport.bounds.height;
                    state.viewport_width = viewport.bounds.width;
                    state.content_height = viewport.content.height;
                    state.ensure_comment_contents_for_scroll();
                    if is_container {
                        self.update_container_unread_counts(id);
                    } else {
                        self.update_thread_unread_count(id);
                    }
                }
                Task::none()
            }
            PostStreamMessage::JumpToNewPosts => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.unread_count = 0;
                    if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                        node.unread_count = 0;
                    }
                    if let Some(thread) = &state.thread_data {
                        state.focused_idx = thread.posts.len().saturating_sub(1);
                    }
                    let idx = state.focused_idx;
                    state.ensure_comment_content_at(idx);
                    return snap_to(
                        Id::new(THREAD_SCROLLABLE_ID),
                        RelativeOffset::END,
                        iced::widget::operation::Animation::Instant,
                    );
                }
                Task::none()
            }
            PostStreamMessage::Refresh => self.manual_refresh_active_tab(),
            PostStreamMessage::ToggleAutoUpdate => {
                self.settings.auto_update_threads = !self.settings.auto_update_threads;
                Task::none()
            }
            PostStreamMessage::BackToBoard => {
                if let Some(TabKind::Thread { board_code, .. }) = active_kind {
                    let tab_id = self.tab_tree.add_tab(
                        None,
                        format!("/{}/ - Board", board_code),
                        TabKind::board(board_code.clone(), "4chan".to_string()),
                    );
                    self.tab_tree.select_tab(tab_id);
                    self.is_refreshing = true;
                    return fetch_board(tab_id, &board_code, 1, self.settings.storage_directory.clone());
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
                    let state = self.tab_states.entry(id).or_default();
                    let storage_dir = self.settings.storage_directory.clone();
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
                        if state.toggle_quote_at_path(path, quoted_no) {
                            state.ensure_comment_contents();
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
                    let _ = crate::gui::video::open_native_player(&url);
                    Task::none()
                }
            },
            PostStreamMessage::QuoteRightClicked { target } => match target {
                QuoteTarget::Local(quoted_no) => {
                    if let Some(id) = active_id {
                        let state = self.tab_states.entry(id).or_default();
                        if let Some(idx) = state.jump_to_local_post(quoted_no) {
                            state.ensure_comment_content_at(idx);
                            let (target_id, scroller_id) = if is_container {
                                (
                                    container_post_card_id(quoted_no),
                                    Id::new(CONTAINER_SCROLLABLE_ID),
                                )
                            } else {
                                (post_card_id(quoted_no), Id::new(THREAD_SCROLLABLE_ID))
                            };
                            return iced::advanced::widget::operate(find_bounds(target_id)).map(
                                move |placement| Message::PostBoundsResolved {
                                    placement,
                                    is_nav_down: false,
                                    scroller_id: scroller_id.clone(),
                                },
                            );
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
                    let _ = crate::gui::video::open_native_player(&url);
                    Task::none()
                }
            },
            PostStreamMessage::CommentAction {
                path,
                post_no,
                action,
            } => {
                match action {
                    iced::widget::text_editor::Action::Click(_, kind) => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(&top_no) = path.first() {
                                if let Some(thread) = &state.thread_data
                                    && let Some(idx) =
                                        thread.posts.iter().position(|p| p.no == top_no)
                                {
                                    state.focused_idx = idx;
                                } else if let Some(idx) =
                                    state.merged_posts.iter().position(|i| i.post.no == top_no)
                                {
                                    state.focused_idx = idx;
                                }
                            }
                            if path.len() > 1 {
                                state.focused_nested_path = Some(path.clone());
                            } else {
                                state.focused_nested_path = None;
                            }
                            let clean = active_kind
                                .as_ref()
                                .and_then(|k| state.post_with_context_by_no(k, post_no))
                                .and_then(|(p, _, _)| p.clean_com())
                                .unwrap_or_default();
                            let content = state
                                .comment_contents
                                .entry(path.clone())
                                .or_insert_with(|| {
                                    iced::widget::text_editor::Content::with_text(&clean)
                                });
                            content.perform(action);
                            if kind == iced::advanced::mouse::click::Kind::Single {
                                let cursor = content.cursor();
                                if let Some(line) = content.line(cursor.position.line)
                                    && let Some(target) = crate::model::api::quote_target_at_col(
                                        &line.text,
                                        cursor.position.index,
                                    )
                                {
                                    return self.update(Message::PostStream(
                                        PostStreamMessage::QuoteLeftClicked { path, target },
                                    ));
                                }
                            }
                        }
                    }
                    iced::widget::text_editor::Action::Scroll { lines } => {
                        let delta = (lines as f32) * 24.0;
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
                    iced::widget::text_editor::Action::Edit(_) => {}
                    action => {
                        if let Some(id) = active_id {
                            let state = self.tab_states.entry(id).or_default();
                            let clean = active_kind
                                .as_ref()
                                .and_then(|k| state.post_with_context_by_no(k, post_no))
                                .and_then(|(p, _, _)| p.clean_com())
                                .unwrap_or_default();
                            let content = state.comment_contents.entry(path).or_insert_with(|| {
                                iced::widget::text_editor::Content::with_text(&clean)
                            });
                            content.perform(action);
                        }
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
                    let state = self.tab_states.entry(id).or_default();
                    let clean = active_kind
                        .as_ref()
                        .and_then(|k| state.post_with_context_by_no(k, post_no))
                        .and_then(|(p, _, _)| p.clean_com())
                        .unwrap_or_default();
                    let content = state.comment_contents.entry(path).or_insert_with(|| {
                        iced::widget::text_editor::Content::with_text(&clean)
                    });
                    content.perform(iced::widget::text_editor::Action::Click(
                        point,
                        iced::advanced::mouse::click::Kind::Single,
                    ));
                    let cursor = content.cursor();
                    if let Some(line) = content.line(cursor.position.line)
                        && let Some(target) = crate::model::api::quote_target_at_col(
                            &line.text,
                            cursor.position.index,
                        )
                    {
                        return self.update(Message::PostStream(
                            PostStreamMessage::QuoteRightClicked { target },
                        ));
                    }
                }
                Task::none()
            }
        }
    }
}
