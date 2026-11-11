use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::IcedApp;
use crate::gui::components::container_merged_view::ContainerMessage;
use crate::gui::components::thread_view::ThreadViewMode;

impl IcedApp {
    pub(crate) fn handle_container_message(&mut self, msg: ContainerMessage) -> Task<Message> {
        match msg {
            ContainerMessage::ViewModeChanged(mode) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    let filters = &self.compiled_filters;
                    let is_toggling_media_mode = mode == ThreadViewMode::ImagesOnly || mode == ThreadViewMode::Gallery;
                    state.view_mode = mode;
                    if !state.merged_posts.is_empty() {
                        if is_toggling_media_mode
                            && !crate::gui::app::state::is_post_visible(
                                &state.merged_posts.get(state.focused_idx).map(|i| &i.post).cloned().unwrap_or_default(),
                                state.merged_posts.get(state.focused_idx).map(|i| i.board_code.as_str()).unwrap_or(""),
                                mode,
                                &state.search_filter,
                                filters,
                            )
                            && let Some(first_vis) = (state.focused_idx..state.merged_posts.len())
                                .chain(0..state.focused_idx)
                                .find(|&i| crate::gui::app::state::is_post_visible(&state.merged_posts[i].post, &state.merged_posts[i].board_code, mode, &state.search_filter, filters))
                            {
                                state.focused_idx = first_vis;
                            }
                        let post_no = state.merged_posts[state.focused_idx.min(state.merged_posts.len() - 1)].post.no;
                        state.pending_scroll_target = Some(post_no);
                    }
                }
                Task::none()
            }
            ContainerMessage::OpenPostExternal(post_no) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    let storage_dir = self.settings.storage_directory.clone();
                    if let Some(item) = state.merged_posts.iter().find(|i| i.post.no == post_no)
                        && item.post.has_file() {
                            let clean_board = item.board_code.trim_matches('/').to_lowercase();
                            let tim = item.post.tim.unwrap_or(item.post.no);
                            let ext = item.post.ext.as_deref().unwrap_or(".jpg");
                            let clean_ext = if ext.starts_with('.') { ext.to_string() } else { format!(".{}", ext) };
                            let filename = format!("{}{}", tim, clean_ext);
                            let target = crate::model::api::client::find_thread_archive_dir(&storage_dir, &clean_board, item.thread_no)
                                .unwrap_or_else(|| crate::model::api::client::thread_archive_dir(&storage_dir, &clean_board, item.post.time, item.thread_no))
                                .join(&filename);
                            if target.exists() && crate::model::api::client::is_real_media_file(&target) {
                                let _ = crate::gui::video::open_native_player(&target.to_string_lossy());
                            } else {
                                let b_code = item.board_code.clone();
                                let t_no = item.thread_no;
                                let post_cloned = item.post.clone();
                                return Task::perform(
                                    crate::gui::app::tasks::download_thread_post_original(storage_dir, b_code, t_no, post_cloned),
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
            ContainerMessage::FilterChanged(q) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_states.entry(id).or_default().search_filter = q;
                }
                Task::none()
            }
            ContainerMessage::Refresh => {
                self.manual_refresh_active_tab()
            }
            ContainerMessage::PostFocused(idx) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.focused_idx = idx;
                    state.focused_nested_path = None;
                    state.ensure_comment_content_at(idx);
                    self.update_container_unread_counts(id);
                }
                Task::none()
            }
            ContainerMessage::NestedPostFocused(path) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(&post_no) = path.last() {
                        state.ensure_comment_content_for_post_no(post_no);
                    }
                    state.focused_nested_path = Some(path);
                }
                Task::none()
            }
            ContainerMessage::ToggleExpandMedia(path) => {
                let p_no = *path.last().unwrap_or(&0);
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    if state.expanded_media.contains(&path) {
                        state.expanded_media.retain(|no| no != &path);
                        state.pending_media_check_path = Some(path);
                    } else {
                        state.expanded_media.push(path.clone());
                        state.pending_media_check_path = Some(path);
                        let target = state.merged_posts.iter().find(|i| i.post.no == p_no)
                            .map(|i| (i.post.clone(), i.thread_no, i.board_code.clone()));
                        if let Some((post, thread_no, board_code)) = target {
                            let s_dir = self.settings.storage_directory.clone();
                            return Task::perform(
                                crate::gui::app::tasks::download_thread_post_original(s_dir, board_code, thread_no, post),
                                move |(p_no, result)| Message::OriginalMediaDownloaded {
                                    tab_id: id,
                                    post_no: p_no,
                                    result,
                                },
                            );
                        }
                    }
                }
                Task::none()
            }
            ContainerMessage::QuoteLeftClicked { path, target } => {
                match target {
                    crate::model::api::post::QuoteTarget::Local(quoted_no) => {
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
                    crate::model::api::post::QuoteTarget::CrossThread { board_code, thread_no, post_no } => {
                        self.open_cross_thread_tab(board_code, thread_no, post_no)
                    }
                    crate::model::api::post::QuoteTarget::CrossBoard(board_code) => {
                        self.open_cross_board_tab(board_code)
                    }
                    crate::model::api::post::QuoteTarget::Url(url) => {
                        let _ = crate::gui::video::open_native_player(&url);
                        Task::none()
                    }
                }
            }
            ContainerMessage::QuoteRightClicked { target } => {
                match target {
                    crate::model::api::post::QuoteTarget::Local(quoted_no) => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(idx) = state.merged_posts.iter().position(|i| i.post.no == quoted_no) {
                                if let Some(cur_item) = state.merged_posts.get(state.focused_idx) {
                                    state.jump_list.record_jump(crate::gui::app::state::JumpPosition {
                                        post_no: cur_item.post.no,
                                        nested_path: state.focused_nested_path.clone(),
                                    });
                                }
                                state.focused_idx = idx;
                                state.focused_nested_path = None;
                                state.ensure_comment_content_at(idx);
                                let target_id = crate::gui::components::container_merged_view::container_post_card_id(quoted_no);
                                return iced::advanced::widget::operate(crate::gui::operation::find_bounds(target_id))
                                    .map(|placement| Message::PostBoundsResolved {
                                        placement,
                                        is_nav_down: false,
                                        scroller_id: iced::widget::Id::new(crate::gui::components::container_merged_view::CONTAINER_SCROLLABLE_ID),
                                    });
                            }
                        }
                        Task::none()
                    }
                    crate::model::api::post::QuoteTarget::CrossThread { board_code, thread_no, post_no } => {
                        self.open_cross_thread_tab(board_code, thread_no, post_no)
                    }
                    crate::model::api::post::QuoteTarget::CrossBoard(board_code) => {
                        self.open_cross_board_tab(board_code)
                    }
                    crate::model::api::post::QuoteTarget::Url(url) => {
                        let _ = crate::gui::video::open_native_player(&url);
                        Task::none()
                    }
                }
            }
            ContainerMessage::CommentAction { path, post_no, action } => {
                match action {
                    iced::widget::text_editor::Action::Click(_, kind) => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(top_no) = path.first()
                                && let Some(idx) = state.merged_posts.iter().position(|i| i.post.no == *top_no) {
                                    state.focused_idx = idx;
                                }
                            if path.len() > 1 {
                                state.focused_nested_path = Some(path.clone());
                            } else {
                                state.focused_nested_path = None;
                            }
                            let content = state.comment_contents.entry(path.clone()).or_insert_with(|| {
                                let clean = state.merged_posts.iter()
                                    .find(|i| i.post.no == post_no)
                                    .and_then(|i| i.post.clean_com())
                                    .unwrap_or_default();
                                iced::widget::text_editor::Content::with_text(&clean)
                            });
                            content.perform(action);
                            if kind == iced::advanced::mouse::click::Kind::Single {
                                let cursor = content.cursor();
                                if let Some(line) = content.line(cursor.position.line)
                                    && let Some(target) = crate::model::api::quote_target_at_col(&line.text, cursor.position.index) {
                                        return self.update(Message::Container(ContainerMessage::QuoteLeftClicked {
                                            path,
                                            target,
                                        }));
                                    }
                            }
                        }
                    }
                    iced::widget::text_editor::Action::Scroll { lines } => {
                        let delta = (lines as f32) * 24.0;
                        return iced::widget::operation::scrollable::scroll_by(
                            iced::widget::Id::new(crate::gui::components::container_merged_view::CONTAINER_SCROLLABLE_ID),
                            iced::widget::operation::scrollable::AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                    }
                    iced::widget::text_editor::Action::Edit(_) => {}
                    action => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            let content = state.comment_contents.entry(path).or_insert_with(|| {
                                let clean = state.merged_posts.iter()
                                    .find(|i| i.post.no == post_no)
                                    .and_then(|i| i.post.clean_com())
                                    .unwrap_or_default();
                                iced::widget::text_editor::Content::with_text(&clean)
                            });
                            content.perform(action);
                        }
                    }
                }
                Task::none()
            }
            ContainerMessage::CommentRightClicked { path, post_no, point } => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    let content = state.comment_contents.entry(path).or_insert_with(|| {
                        let clean = state.merged_posts.iter()
                            .find(|i| i.post.no == post_no)
                            .and_then(|i| i.post.clean_com())
                            .unwrap_or_default();
                        iced::widget::text_editor::Content::with_text(&clean)
                    });
                    content.perform(iced::widget::text_editor::Action::Click(
                        point,
                        iced::advanced::mouse::click::Kind::Single,
                    ));
                    let cursor = content.cursor();
                    if let Some(line) = content.line(cursor.position.line)
                        && let Some(target) = crate::model::api::quote_target_at_col(&line.text, cursor.position.index) {
                            return self.update(Message::Container(ContainerMessage::QuoteRightClicked { target }));
                        }
                }
                Task::none()
            }
            ContainerMessage::RequestLoadGif(path) => {
                if !self.gif_cache.contains_key(&path) {
                    return Task::perform(
                        async move { (path.clone(), crate::gui::gif::GifAnimation::load_from_file(&path)) },
                        |(path, animation)| Message::GifLoaded { path, animation },
                    );
                }
                Task::none()
            }
            ContainerMessage::OpenThread { board_code, thread_no, post_no } => {
                self.open_cross_thread_tab(board_code, thread_no, Some(post_no))
            }
            ContainerMessage::Scrolled(viewport) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.scroll_y = viewport.absolute_offset().y;
                    state.viewport_y = viewport.bounds.y;
                    state.viewport_height = viewport.bounds.height;
                    state.viewport_width = viewport.bounds.width;
                    state.content_height = viewport.content.height;
                    state.ensure_comment_contents_for_scroll();
                    self.update_container_unread_counts(id);
                }
                Task::none()
            }
        }
    }

    pub fn update_container_unread_counts(&mut self, container_id: crate::model::tab::TabId) {
        use std::collections::HashMap;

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
            if state.scroll_y > 0.0 && state.content_height > state.viewport_height && state.viewport_height > 0.0 {
                let scroll_bottom = state.scroll_y + state.viewport_height;
                let progress = (scroll_bottom / state.content_height).clamp(0.0, 1.0);
                let passed_posts = ((total_posts as f32) * progress).floor() as usize;
                if passed_posts > 0 {
                    reached = reached.max(passed_posts - 1);
                }
            }
            reached.min(total_posts.saturating_sub(1))
        };

        // Track how many posts are AFTER the max_reached index for each thread in the container
        let mut remaining_in_container: HashMap<(String, u64), usize> = HashMap::new();
        if max_reached + 1 < total_posts {
            for item in &state.merged_posts[(max_reached + 1)..] {
                let key = (item.board_code.clone(), item.thread_no);
                *remaining_in_container.entry(key).or_insert(0) += 1;
            }
        }

        // Find max post_no for each thread seen so far
        let mut max_seen_per_thread: HashMap<(String, u64), u64> = HashMap::new();
        for item in &state.merged_posts[..=max_reached] {
            let key = (item.board_code.clone(), item.thread_no);
            let entry = max_seen_per_thread.entry(key).or_insert(item.post.no);
            if item.post.no > *entry {
                *entry = item.post.no;
            }
        }

        // Update each child tab
        let child_threads = self.tab_tree.collect_child_threads(container_id);
        for child_info in child_threads {
            let key = (child_info.board_code.clone(), child_info.thread_no);
            let child_id = child_info.tab_id;
            let child_node_unread = self.tab_tree.nodes.get(&child_id).map(|n| n.unread_count).unwrap_or(0);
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
}
