use iced::widget::operation::scrollable::{scroll_by, snap_to, AbsoluteOffset, RelativeOffset};
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::state::is_post_visible;
use crate::gui::app::tasks::{download_and_open_video, download_thread_post_original, fetch_board};
use crate::gui::app::IcedApp;
use crate::gui::components::thread_view::{post_card_id, ThreadMessage, ThreadViewMode, THREAD_SCROLLABLE_ID};
use crate::gui::operation::find_bounds;
use crate::model::api::post::QuoteTarget;
use crate::model::tab::{TabId, TabKind};

impl IcedApp {
    pub fn update_thread_unread_count(&mut self, tab_id: TabId) {
        let node_unread = self.tab_tree.nodes.get(&tab_id).map(|n| n.unread_count).unwrap_or(0);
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

    pub(crate) fn handle_thread_message(&mut self, msg: ThreadMessage) -> Task<Message> {
        match msg {
            ThreadMessage::ViewModeChanged(mode) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let board_code = self.tab_tree.get_active_tab().and_then(|t| match &t.kind {
                        TabKind::Thread { board_code, .. } => Some(board_code.as_str()),
                        _ => None,
                    }).unwrap_or("");
                    let filters = &self.compiled_filters;
                    let state = self.tab_states.entry(id).or_default();
                    let is_toggling_media_mode = mode == ThreadViewMode::ImagesOnly || mode == ThreadViewMode::Gallery;
                    state.view_mode = mode;
                    if let Some(thread) = &state.thread_data
                        && !thread.posts.is_empty() {
                            if is_toggling_media_mode
                                && !is_post_visible(
                                    &thread.posts.get(state.focused_idx).cloned().unwrap_or_default(),
                                    board_code,
                                    mode,
                                    &state.search_filter,
                                    filters,
                                )
                                    && let Some(first_vis) = (state.focused_idx..thread.posts.len())
                                        .chain(0..state.focused_idx)
                                        .find(|&i| is_post_visible(&thread.posts[i], board_code, mode, &state.search_filter, filters))
                                    {
                                        state.focused_idx = first_vis;
                                    }
                            let post_no = thread.posts[state.focused_idx.min(thread.posts.len() - 1)].no;
                            state.pending_scroll_target = Some(post_no);
                        }
                }
                Task::none()
            }
            ThreadMessage::FilterChanged(q) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let board_code = self.tab_tree.get_active_tab().and_then(|t| match &t.kind {
                        TabKind::Thread { board_code, .. } => Some(board_code.as_str()),
                        _ => None,
                    }).unwrap_or("");
                    let filters = &self.compiled_filters;
                    let state = self.tab_states.entry(id).or_default();
                    state.search_filter = q;
                    if let Some(thread) = &state.thread_data
                        && !is_post_visible(&thread.posts.get(state.focused_idx).cloned().unwrap_or_default(), board_code, state.view_mode, &state.search_filter, filters)
                            && let Some(first_vis) = (state.focused_idx..thread.posts.len())
                                .chain(0..state.focused_idx)
                                .find(|&i| is_post_visible(&thread.posts[i], board_code, state.view_mode, &state.search_filter, filters))
                            {
                                state.focused_idx = first_vis;
                            }
                }
                Task::none()
            }
            ThreadMessage::PostFocused(idx) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.focused_idx = idx;
                    state.focused_nested_path = None;
                    state.ensure_comment_content_at(idx);
                    self.update_thread_unread_count(id);
                }
                Task::none()
            }
            ThreadMessage::NestedPostFocused(path) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(&post_no) = path.last()
                        && !state.comment_contents.contains_key(&path)
                        && let Some(thread) = &state.thread_data
                        && let Some(post) = thread.find_post(post_no)
                        && let Some(clean) = post.clean_com()
                    {
                        state.comment_contents.insert(
                            path.clone(),
                            iced::widget::text_editor::Content::with_text(&clean),
                        );
                    }
                    state.focused_nested_path = Some(path);
                }
                Task::none()
            }
            ThreadMessage::Scrolled(viewport) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.scroll_y = viewport.absolute_offset().y;
                    state.viewport_y = viewport.bounds.y;
                    state.viewport_height = viewport.bounds.height;
                    state.viewport_width = viewport.bounds.width;
                    state.content_height = viewport.content.height;
                    state.ensure_comment_contents_for_scroll();
                    self.update_thread_unread_count(id);
                }
                Task::none()
            }
            ThreadMessage::JumpToNewPosts => {
                if let Some(id) = self.tab_tree.active_tab_id {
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
                        RelativeOffset::END, iced::widget::operation::Animation::Instant);
                }
                Task::none()
            }
            ThreadMessage::Refresh => {
                self.manual_refresh_active_tab()
            }
            ThreadMessage::ToggleAutoUpdate => {
                self.settings.auto_update_threads = !self.settings.auto_update_threads;
                Task::none()
            }
            ThreadMessage::BackToBoard => {
                if let Some(tab) = self.tab_tree.get_active_tab()
                    && let TabKind::Thread { board_code, .. } = &tab.kind {
                        let b = board_code.clone();
                        let tab_id = self.tab_tree.add_tab(
                            None,
                            format!("/{}/ - Board", b),
                            TabKind::board(b.clone(), "4chan".to_string()),
                        );
                        self.tab_tree.select_tab(tab_id);
                        self.is_refreshing = true;
                        return fetch_board(tab_id, &b, 1, self.settings.storage_directory.clone());
                    }
                Task::none()
            }
            ThreadMessage::ToggleExpandMedia(path) => {
                let p_no = *path.last().unwrap_or(&0);
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Thread { board_code, thread_no, .. } = &tab.kind
                            && let Some(thread) = &state.thread_data
                                && let Some(post) = thread.posts.iter().find(|p| p.no == p_no)
                                    && post.is_video() {
                                        let s_dir = self.settings.storage_directory.clone();
                                        let b_code_cloned = board_code.clone();
                                        let t_no = *thread_no;
                                        let post_cloned = post.clone();
                                        return Task::perform(
                                            download_and_open_video(s_dir, b_code_cloned, t_no, post_cloned),
                                            move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                tab_id: id,
                                                post_no: p_no,
                                                result,
                                            },
                                        );
                                    }

                    if state.expanded_media.contains(&path) {
                        state.expanded_media.retain(|no| no != &path);
                        state.pending_media_check_path = Some(path);
                        return Task::none();
                    } else {
                        state.expanded_media.push(path.clone());
                        state.pending_media_check_path = Some(path);
                        let mut tasks = Vec::new();

                        if let Some(tab) = self.tab_tree.get_active_tab()
                            && let TabKind::Thread { board_code, thread_no, .. } = &tab.kind
                                && let Some(thread) = &state.thread_data
                                    && let Some(post) = thread.posts.iter().find(|p| p.no == p_no).cloned() {
                                        let s_dir = self.settings.storage_directory.clone();
                                        let b_code_cloned = board_code.clone();
                                        let t_no = *thread_no;
                                        tasks.push(Task::perform(
                                            download_thread_post_original(s_dir, b_code_cloned, t_no, post),
                                            move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                tab_id: id,
                                                post_no: p_no,
                                                result,
                                            },
                                        ));
                                    }
                        return Task::batch(tasks);
                    }
                }
                Task::none()
            }
            ThreadMessage::RequestLoadGif(path) => {
                if !self.gif_cache.contains_key(&path) {
                    return Task::perform(
                        async move { (path.clone(), crate::gui::gif::GifAnimation::load_from_file(&path)) },
                        |(path, animation)| Message::GifLoaded { path, animation },
                    );
                }
                Task::none()
            }
            ThreadMessage::PlayVideo(url) => {
                if let Some(player) = &self.video_player {
                    let _ = player.play(&url);
                }
                Task::none()
            }
            ThreadMessage::StopVideo => {
                if let Some(player) = &self.video_player {
                    let _ = player.stop();
                }
                Task::none()
            }
            ThreadMessage::OpenMediaExternal(post_no) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    let storage_dir = self.settings.storage_directory.clone();
                    if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Thread { board_code, thread_no, .. } = &tab.kind
                        && let Some(thread) = &state.thread_data
                        && let Some(post) = thread.posts.iter().find(|p| p.no == post_no)
                        && post.has_file() {
                            let clean_board = board_code.trim_matches('/').to_lowercase();
                            let tim = post.tim.unwrap_or(post.no);
                            let ext = post.ext.as_deref().unwrap_or(".jpg");
                            let clean_ext = if ext.starts_with('.') { ext.to_string() } else { format!(".{}", ext) };
                            let filename = format!("{}{}", tim, clean_ext);
                            let target = crate::model::api::client::find_thread_archive_dir(&storage_dir, &clean_board, *thread_no)
                                .unwrap_or_else(|| crate::model::api::client::thread_archive_dir(&storage_dir, &clean_board, post.time, *thread_no))
                                .join(&filename);
                            if target.exists() && crate::model::api::client::is_real_media_file(&target) {
                                let _ = crate::gui::video::open_native_player(&target.to_string_lossy());
                            } else {
                                let b_code = board_code.clone();
                                let t_no = *thread_no;
                                let post_cloned = post.clone();
                                return Task::perform(
                                    download_thread_post_original(storage_dir, b_code, t_no, post_cloned),
                                    move |(p_no, result)| {
                                        if let Ok(p) = &result {
                                            let _ = crate::gui::video::open_native_player(&p.to_string_lossy());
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
            ThreadMessage::SelectPostAndSwitchView { post_no, mode } => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.view_mode = mode;
                    if let Some(thread) = &state.thread_data
                        && let Some(idx) = thread.posts.iter().position(|p| p.no == post_no) {
                            if let Some(cur_p) = thread.posts.get(state.focused_idx) {
                                state.jump_list.record_jump(crate::gui::app::state::JumpPosition {
                                    post_no: cur_p.no,
                                    nested_path: state.focused_nested_path.clone(),
                                });
                            }
                            state.focused_idx = idx;
                            state.focused_nested_path = None;
                            state.pending_scroll_target = Some(post_no);
                        }
                }
                Task::none()
            }
            ThreadMessage::CloseOverlay => {
                if let Some(player) = &self.video_player {
                    let _ = player.stop();
                }
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_states.entry(id).or_default().expanded_media.clear();
                }
                Task::none()
            }
            ThreadMessage::BacklinkClicked(_) => Task::none(),
            ThreadMessage::QuoteLeftClicked { path, target } => {
                match target {
                    QuoteTarget::Local(quoted_no) => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            let pair = (path.clone(), quoted_no);
                            if state.nested_quotes.contains(&pair) {
                                let mut prefix = path;
                                prefix.push(quoted_no);
                                state.nested_quotes.retain(|(p, q)| !p.starts_with(&prefix) && !(p == &pair.0 && q == &pair.1));
                                state.expanded_media.retain(|p| !p.starts_with(&prefix));
                                state.comment_contents.retain(|p, _| !p.starts_with(&prefix));
                            } else {
                                state.nested_quotes.push(pair);
                                state.ensure_comment_contents();
                            }
                        }
                        Task::none()
                    }
                    QuoteTarget::CrossThread { board_code, thread_no, post_no } => {
                        self.open_cross_thread_tab(board_code, thread_no, post_no)
                    }
                    QuoteTarget::CrossBoard(board_code) => {
                        self.open_cross_board_tab(board_code)
                    }
                    QuoteTarget::Url(url) => {
                        let _ = crate::gui::video::open_native_player(&url);
                        Task::none()
                    }
                }
            }
            ThreadMessage::CommentAction { path, post_no, action } => {
                match action {
                    iced::widget::text_editor::Action::Click(_, kind) => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(top_no) = path.first()
                                && let Some(thread) = &state.thread_data
                                    && let Some(idx) = thread.posts.iter().position(|p| p.no == *top_no) {
                                        state.focused_idx = idx;
                                    }
                            if path.len() > 1 {
                                state.focused_nested_path = Some(path.clone());
                            } else {
                                state.focused_nested_path = None;
                            }
                            let content = state.comment_contents.entry(path.clone()).or_insert_with(|| {
                                let clean = state.thread_data.as_ref()
                                    .and_then(|t| t.find_post(post_no))
                                    .and_then(|p| p.clean_com())
                                    .unwrap_or_default();
                                iced::widget::text_editor::Content::with_text(&clean)
                            });
                            content.perform(action);
                            if kind == iced::advanced::mouse::click::Kind::Single {
                                let cursor = content.cursor();
                                if let Some(line) = content.line(cursor.position.line)
                                    && let Some(target) = crate::model::api::quote_target_at_col(&line.text, cursor.position.index) {
                                        return self.update(Message::Thread(ThreadMessage::QuoteLeftClicked {
                                            path,
                                            target,
                                        }));
                                    }
                            }
                        }
                    }
                    iced::widget::text_editor::Action::Scroll { lines } => {
                        let delta = (lines as f32) * 24.0;
                        return scroll_by(
                            Id::new(THREAD_SCROLLABLE_ID),
                            AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                    }
                    iced::widget::text_editor::Action::Edit(_) => {}
                    action => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            let content = state.comment_contents.entry(path).or_insert_with(|| {
                                let clean = state.thread_data.as_ref()
                                    .and_then(|t| t.find_post(post_no))
                                    .and_then(|p| p.clean_com())
                                    .unwrap_or_default();
                                iced::widget::text_editor::Content::with_text(&clean)
                            });
                            content.perform(action);
                        }
                    }
                }
                Task::none()
            }
            ThreadMessage::CommentRightClicked { path, post_no, point } => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    let content = state.comment_contents.entry(path).or_insert_with(|| {
                        let clean = state.thread_data.as_ref()
                            .and_then(|t| t.find_post(post_no))
                            .and_then(|p| p.clean_com())
                            .unwrap_or_default();
                        iced::widget::text_editor::Content::with_text(&clean)
                    });
                    content.perform(iced::widget::text_editor::Action::Click(
                        point,
                        iced::advanced::mouse::click::Kind::Single,
                    ));
                    let cursor = content.cursor();
                    if let Some(line) = content.line(cursor.position.line)
                        && let Some(target) = crate::model::api::quote_target_at_col(&line.text, cursor.position.index)
                    {
                        return self.update(Message::Thread(ThreadMessage::QuoteRightClicked { target }));
                    }
                }
                Task::none()
            }
            ThreadMessage::QuoteRightClicked { target } => {
                match target {
                    QuoteTarget::Local(quoted_no) => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            let found_idx = state.thread_data.as_ref().and_then(|thread| {
                                let idx = thread.posts.iter().position(|p| p.no == quoted_no)?;
                                if let Some(cur_p) = thread.posts.get(state.focused_idx) {
                                    state.jump_list.record_jump(crate::gui::app::state::JumpPosition {
                                        post_no: cur_p.no,
                                        nested_path: state.focused_nested_path.clone(),
                                    });
                                }
                                Some(idx)
                            });
                            if let Some(idx) = found_idx {
                                state.focused_idx = idx;
                                state.focused_nested_path = None;
                                state.ensure_comment_content_at(idx);
                                let target_id = post_card_id(quoted_no);
                                return iced::advanced::widget::operate(find_bounds(target_id))
                                    .map(|placement| Message::PostBoundsResolved {
                                        placement,
                                        is_nav_down: false,
                                        scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                    });
                            }
                        }
                        Task::none()
                    }
                    QuoteTarget::CrossThread { board_code, thread_no, post_no } => {
                        self.open_cross_thread_tab(board_code, thread_no, post_no)
                    }
                    QuoteTarget::CrossBoard(board_code) => {
                        self.open_cross_board_tab(board_code)
                    }
                    QuoteTarget::Url(url) => {
                        let _ = crate::gui::video::open_native_player(&url);
                        Task::none()
                    }
                }
            }
        }
    }
}
