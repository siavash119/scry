pub(crate) mod board;
pub(crate) mod commands;
pub(crate) mod container;
pub(crate) mod media;
pub(crate) mod navigation;
pub(crate) mod search;
pub(crate) mod settings;
pub(crate) mod sidebar;
pub(crate) mod thread;

use iced::widget::operation::scrollable::{scroll_by, scroll_to, AbsoluteOffset};
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::IcedApp;
use crate::gui::components::board_view::BOARD_SCROLLABLE_ID;
use crate::gui::components::container_merged_view::CONTAINER_SCROLLABLE_ID;
use crate::gui::components::thread_view::{post_card_id, ThreadViewMode, THREAD_SCROLLABLE_ID};
use crate::gui::operation::find_bounds;
use crate::model::api::client::ChanClient;
use crate::model::api::endpoint::ChanSite;
use crate::model::command::parse_key_command_with_config;
use crate::model::tab::TabKind;

impl IcedApp {
    pub fn update(&mut self, message: Message) -> Task<Message> {
        let prev_tree = self.tab_tree.clone();
        let task = self.update_inner(message);
        if self.tab_tree != prev_tree {
            let _ = self.tab_tree.save_session();
        }
        task
    }

    fn update_inner(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AutoUpdateTick => {
                let storage_dir = self.settings.storage_directory.clone();
                let mut tasks = Vec::new();

                for (&tab_id, node) in &self.tab_tree.nodes {
                    if node.is_dead || self.tab_states.get(&tab_id).map(|s| s.is_dead()).unwrap_or(false) {
                        continue;
                    }
                    if let TabKind::Thread { board_code, thread_no, .. } = &node.kind {
                        let b = board_code.clone();
                        let t_no = *thread_no;
                        let s_dir = storage_dir.clone();
                        tasks.push(Task::perform(
                            async move {
                                let client = ChanClient::new(ChanSite::four_chan());
                                let res = client.fetch_thread(&b, t_no, Some(&s_dir)).await.map_err(|e| e.to_string());
                                (tab_id, b, t_no, res)
                            },
                            |(tab_id, board_code, thread_no, result)| {
                                Message::ThreadAutoUpdated {
                                    tab_id,
                                    board_code,
                                    thread_no,
                                    result,
                                }
                            },
                        ));
                    }
                }

                Task::batch(tasks)
            }
            Message::AnimationTick => Task::none(),
            Message::MediaDownloadTick => {
                let _ = crate::model::api::client::take_media_updated();
                Task::none()
            }
            Message::GifLoaded { path, animation } => {
                if let Ok(anim) = animation {
                    self.gif_cache.insert(path, anim);
                }
                Task::none()
            }
            Message::ThreadAutoUpdated { tab_id, result, .. } => {
                match result {
                    Ok(remote_thread) => {
                        let is_dead = remote_thread.is_dead();
                        let state = self.tab_states.entry(tab_id).or_default();
                        if is_dead {
                            state.is_dead = true;
                            if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                node.is_dead = true;
                            }
                        }
                        let prev_opt = state.thread_data.as_ref().map(|t| t.posts.len());
                        let new_total = remote_thread.posts.len();

                        if let Some(prev) = prev_opt {
                            let new_posts = new_total.saturating_sub(prev);
                            if new_posts > 0 {
                                let is_active = self.tab_tree.active_tab_id == Some(tab_id);
                                let was_at_bottom = is_active
                                    && (state.focused_idx + 1 >= prev
                                        || (state.content_height > state.viewport_height
                                            && state.scroll_y > 0.0
                                            && state.scroll_y >= state.content_height - state.viewport_height - 60.0));

                                if was_at_bottom {
                                    state.unread_count = 0;
                                    if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                        node.unread_count = 0;
                                    }
                                    state.focused_idx = new_total.saturating_sub(1);
                                } else {
                                    state.unread_count += new_posts;
                                    if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                        node.unread_count += new_posts;
                                    }
                                }
                            }
                        } else {
                            let node_unread = self.tab_tree.nodes.get(&tab_id).map(|n| n.unread_count).unwrap_or(0);
                            if node_unread > 0 {
                                state.unread_count = node_unread;
                            }
                        }

                        state.thread_data = Some(remote_thread);
                        state.ensure_comment_contents();
                        self.ensure_focused_item_visible(tab_id);
                    }
                    Err(err_msg) => {
                        if err_msg.contains("404") || err_msg.contains("Not Found") {
                            let state = self.tab_states.entry(tab_id).or_default();
                            state.is_dead = true;
                            if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                node.is_dead = true;
                            }
                            if state.thread_data.is_none() {
                                let storage_dir = self.settings.storage_directory.clone();
                                if let Some(node) = self.tab_tree.nodes.get(&tab_id)
                                    && let TabKind::Thread { board_code, thread_no, .. } = &node.kind
                                    && let Some(cached_text) = crate::model::api::client::load_thread_archive(&storage_dir, board_code, *thread_no)
                                    && let Ok(cached_thread) = crate::model::api::parse_thread(&cached_text) {
                                        state.thread_data = Some(cached_thread);
                                        state.ensure_comment_contents();
                                    }
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::OriginalMediaDownloaded { result, .. } => {
                if let Ok(path) = &result
                    && path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("gif")).unwrap_or(false)
                        && !self.gif_cache.contains_key(path)
                            && let Ok(anim) = crate::gui::gif::GifAnimation::load_from_file(path) {
                                self.gif_cache.insert(path.clone(), anim);
                            }
                Task::none()
            }
            Message::CopyMediaReady {
                result,
                clipboard_content,
                ..
            } => {
                if let Ok(path) = &result
                    && path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("gif")).unwrap_or(false)
                        && !self.gif_cache.contains_key(path)
                            && let Ok(anim) = crate::gui::gif::GifAnimation::load_from_file(path) {
                                self.gif_cache.insert(path.clone(), anim);
                            }
                if let Some(content) = clipboard_content {
                    self.last_clipboard_content = Some(content.clone());
                    return iced::clipboard::write(content).discard();
                }
                Task::none()
            }
            Message::PostBoundsResolved { placement, is_nav_down, scroller_id } => {
                if let Some(placement) = placement {
                    let card_top = placement.card_screen_bounds.y;
                    let card_bottom = placement.card_screen_bounds.y + placement.card_screen_bounds.height;
                    let card_height = placement.card_screen_bounds.height;
                    let win_top = placement.viewport_screen_bounds.y + 8.0;
                    let win_bottom = placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - 8.0;
                    let win_height = win_bottom - win_top;

                    if is_nav_down {
                        // Scrolling forward/down using 'j':
                        if card_height > win_height {
                            // If post is larger than view, position post at the top of the view
                            let delta = card_top - win_top;
                            if delta.abs() > 1.0 {
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                            }
                        } else {
                            // Post fits inside view: ensure entire post is visible
                            if card_bottom > win_bottom {
                                let delta = card_bottom - win_bottom;
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                            }
                            if card_top < win_top {
                                let delta = card_top - win_top;
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                            }
                        }
                    } else {
                        // Scrolling backward/up using 'k':
                        if card_height > win_height {
                            // If post is larger than view, position bottom of post at the bottom of the view
                            let delta = card_bottom - win_bottom;
                            if delta.abs() > 1.0 {
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                            }
                        } else {
                            // Post fits inside view: ensure entire post is visible
                            if card_top < win_top {
                                let delta = card_top - win_top;
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                            }
                            if card_bottom > win_bottom {
                                let delta = card_bottom - win_bottom;
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::ProcessPendingFrameLifecycle => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(post_no) = state.pending_scroll_target.take() {
                        let is_container = self.tab_tree.get_active_tab().map(|t| matches!(t.kind, TabKind::Container)).unwrap_or(false);
                        let scroller_id = if is_container {
                            Id::new(crate::gui::components::container_merged_view::CONTAINER_SCROLLABLE_ID)
                        } else {
                            Id::new(crate::gui::components::thread_view::THREAD_SCROLLABLE_ID)
                        };
                        let target_id = if is_container {
                            if state.view_mode == ThreadViewMode::Gallery {
                                crate::gui::components::container_merged_view::container_gallery_post_card_id(post_no)
                            } else {
                                crate::gui::components::container_merged_view::container_post_card_id(post_no)
                            }
                        } else {
                            if state.view_mode == ThreadViewMode::Gallery {
                                crate::gui::components::thread_view::gallery_post_card_id(post_no)
                            } else {
                                crate::gui::components::thread_view::post_card_id(post_no)
                            }
                        };
                        let sid = scroller_id.clone();
                        return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                            Message::ScrollSelectedToTopResolved {
                                placement,
                                scroller_id: sid.clone(),
                            }
                        });
                    }
                    if let Some(path) = state.pending_media_check_path.take() {
                        let target_id = crate::gui::components::post_card::post_media_id(&path);
                        return iced::advanced::widget::operate(find_bounds(target_id))
                            .map(Message::MediaExpandedBoundsResolved);
                    }
                }
                Task::none()
            }
            Message::ProcessPendingScroll => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(post_no) = state.pending_scroll_target.take() {
                        let is_container = self.tab_tree.get_active_tab().map(|t| matches!(t.kind, TabKind::Container)).unwrap_or(false);
                        let scroller_id = if is_container {
                            Id::new(crate::gui::components::container_merged_view::CONTAINER_SCROLLABLE_ID)
                        } else {
                            Id::new(crate::gui::components::thread_view::THREAD_SCROLLABLE_ID)
                        };
                        let target_id = if is_container {
                            if state.view_mode == ThreadViewMode::Gallery {
                                crate::gui::components::container_merged_view::container_gallery_post_card_id(post_no)
                            } else {
                                crate::gui::components::container_merged_view::container_post_card_id(post_no)
                            }
                        } else {
                            if state.view_mode == ThreadViewMode::Gallery {
                                crate::gui::components::thread_view::gallery_post_card_id(post_no)
                            } else {
                                crate::gui::components::thread_view::post_card_id(post_no)
                            }
                        };
                        let sid = scroller_id.clone();
                        return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                            Message::ScrollSelectedToTopResolved {
                                placement,
                                scroller_id: sid.clone(),
                            }
                        });
                    }
                }
                Task::none()
            }
            Message::CheckMediaExpandedBounds(path) => {
                let target_id = crate::gui::components::post_card::post_media_id(&path);
                iced::advanced::widget::operate(find_bounds(target_id))
                    .map(Message::MediaExpandedBoundsResolved)
            }
            Message::MediaExpandedBoundsResolved(placement) => {
                if let Some(placement) = placement {
                    let scroller_id = if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Container => Id::new(CONTAINER_SCROLLABLE_ID),
                            TabKind::Board { .. } => Id::new(BOARD_SCROLLABLE_ID),
                            _ => Id::new(THREAD_SCROLLABLE_ID),
                        }
                    } else {
                        Id::new(THREAD_SCROLLABLE_ID)
                    };
                    let media_top = placement.card_screen_bounds.y;
                    let media_bottom = placement.card_screen_bounds.y + placement.card_screen_bounds.height;
                    let media_height = placement.card_screen_bounds.height;
                    let win_top = placement.viewport_screen_bounds.y + 8.0;
                    let win_bottom = placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - 8.0;
                    let win_height = win_bottom - win_top;

                    let delta = if media_height >= win_height {
                        // Media is as tall or taller than viewport: position top of media at win_top
                        media_top - win_top
                    } else if media_top < win_top {
                        // Media extends above viewport: scroll so top of media is at win_top
                        media_top - win_top
                    } else if media_bottom > win_bottom {
                        // Media extends below viewport: scroll so bottom of media is at win_bottom
                        // This prioritizes keeping the full image in frame even if scrolling below post card header
                        media_bottom - win_bottom
                    } else {
                        // Media is already fully in view!
                        0.0
                    };

                    if delta.abs() > 1.0 {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            state.scroll_y = (state.scroll_y + delta).max(0.0);
                        }
                        return scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                    }
                }
                Task::none()
            }
            Message::ScrollSelectedToTopResolved { placement, scroller_id } => {
                if let Some(placement) = placement {
                    let card_top = placement.card_screen_bounds.y;
                    let win_top = placement.viewport_screen_bounds.y + 8.0;
                    let delta = card_top - win_top;
                    if delta.abs() > 0.5 {
                        return scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                    }
                }
                Task::none()
            }
            Message::ScrollSelectedToBottomResolved { placement, scroller_id } => {
                if let Some(placement) = placement {
                    let card_bottom = placement.card_screen_bounds.y + placement.card_screen_bounds.height;
                    let win_bottom = placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - 8.0;
                    let delta = card_bottom - win_bottom;
                    if delta.abs() > 0.5 {
                        return scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                    }
                }
                Task::none()
            }
            Message::KeyPressed {
                key,
                code,
                modifiers,
                is_input_focused,
            } => {
                self.current_modifiers = modifiers;
                if let Some(cmd) = parse_key_command_with_config(
                    &key,
                    &code,
                    &modifiers,
                    is_input_focused,
                    &self.settings.keybinds,
                ) {
                    return self.update(Message::CommandTriggered(cmd));
                }
                Task::none()
            }
            Message::ModifiersChanged(modifiers) => {
                self.current_modifiers = modifiers;
                Task::none()
            }
            Message::TabBlinkTick => {
                if let Some(ref b) = self.tab_blink
                    && b.start_time.elapsed() >= std::time::Duration::from_millis(700) {
                        self.tab_blink = None;
                    }
                Task::none()
            }
            Message::CommandTriggered(cmd) => self.handle_command(cmd),
            Message::Sidebar(sidebar_msg) => self.handle_sidebar_message(sidebar_msg),
            Message::TabSelected(tab_id) => {
                self.context_menu_tab = None;
                self.tab_tree.select_tab(tab_id);
                self.switch_to_active_tab()
            }
            Message::SidebarResizeStarted => {
                self.is_resizing_sidebar = true;
                Task::none()
            }
            Message::SidebarResized(x) => {
                if self.is_resizing_sidebar {
                    self.settings.sidebar_width = x.clamp(140.0, 700.0);
                }
                Task::none()
            }
            Message::SidebarResizeEnded => {
                self.is_resizing_sidebar = false;
                let _ = self.settings.save();
                Task::none()
            }
            Message::SidebarResizeReset => {
                self.settings.sidebar_width = 250.0;
                let _ = self.settings.save();
                Task::none()
            }
            Message::OpenSettings => self.open_settings(),
            Message::CloseSettings => self.close_settings(),
            Message::ThemeSelected(theme) => self.select_theme(theme),
            Message::CustomColorInputChanged { field, value } => self.update_custom_color(field, value),
            Message::ResetCustomColors(base) => self.reset_custom_colors(base),
            Message::SettingsStorageInputChanged(val) => {
                self.settings_storage_input = val;
                Task::none()
            }
            Message::SaveStorageDirectory => self.save_storage_directory(),
            Message::ResetStorageDirectoryToDefault => self.reset_storage_directory_to_default(),
            Message::OpenStorageDirectoryInFileManager => self.open_storage_directory_in_file_manager(),
            Message::SettingsConfigInputChanged(val) => {
                self.settings_config_input = val;
                Task::none()
            }
            Message::SaveConfigPath => self.save_config_path(),
            Message::ResetConfigPathToDefault => self.reset_config_path_to_default(),
            Message::SettingsSessionInputChanged(val) => {
                self.settings_session_input = val;
                Task::none()
            }
            Message::SaveSessionPath => self.save_session_path(),
            Message::ResetSessionPathToDefault => self.reset_session_path_to_default(),
            Message::ToggleSettingsAutoArchive => self.toggle_settings_auto_archive(),
            Message::ToggleSettingsAutoUpdate => self.toggle_settings_auto_update(),
            Message::IncreaseFontSize => self.increase_font_size(),
            Message::DecreaseFontSize => self.decrease_font_size(),
            Message::ResetFontSize => self.reset_font_size(),
            Message::ResetKeybindsToDefault => self.reset_keybinds_to_default(),
            Message::UpdateActionKeybinds { action, keys_str } => self.update_action_keybinds(action, keys_str),
            Message::SettingsTabSelected(tab) => self.select_settings_tab(tab),
            Message::FilterCategorySelected(cat) => self.select_filter_category(cat),
            Message::FilterAction(action) => self.handle_filter_action(action),
            Message::UpdatePostFilter { category, filter_text } => self.update_post_filter(category, filter_text),
            Message::SavePostFilters => Task::none(),
            Message::NavigateBack => Task::none(),
            Message::NavigateForward => Task::none(),
            Message::RefreshCurrentTab => self.manual_refresh_active_tab(),
            Message::BoardLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(data) = result {
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.board_data = Some(data);
                    state.ensure_comment_contents();
                    state.scroll_y = 0.0;
                    self.ensure_focused_item_visible(tab_id);
                    return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                }
                Task::none()
            }
            Message::ThreadLoaded { tab_id, result } => {
                self.is_refreshing = false;
                match result {
                    Ok(remote_thread) => {
                        let is_dead = remote_thread.is_dead();
                        let state = self.tab_states.entry(tab_id).or_default();
                        if is_dead {
                            state.is_dead = true;
                            if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                node.is_dead = true;
                            }
                        }
                        let prev_opt = state.thread_data.as_ref().map(|t| t.posts.len());
                        let new_total = remote_thread.posts.len();

                        if let Some(target_post) = state.pending_target_post.take()
                            && let Some(idx) = remote_thread.posts.iter().position(|p| p.no == target_post) {
                                state.focused_idx = idx;
                                let target_id = post_card_id(target_post);
                                state.thread_data = Some(remote_thread);
                                state.ensure_comment_contents();
                                return iced::advanced::widget::operate(find_bounds(target_id))
                                    .map(|placement| Message::PostBoundsResolved {
                                        placement,
                                        is_nav_down: false,
                                        scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                    });
                            }

                        if let Some(prev) = prev_opt {
                            let new_posts = new_total.saturating_sub(prev);
                            if new_posts > 0 {
                                let is_active = self.tab_tree.active_tab_id == Some(tab_id);
                                let was_at_bottom = is_active
                                    && (state.focused_idx + 1 >= prev
                                        || (state.content_height > state.viewport_height
                                            && state.scroll_y > 0.0
                                            && state.scroll_y >= state.content_height - state.viewport_height - 60.0));

                                if was_at_bottom {
                                    state.unread_count = 0;
                                    if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                        node.unread_count = 0;
                                    }
                                    state.focused_idx = new_total.saturating_sub(1);
                                } else {
                                    state.unread_count += new_posts;
                                    if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                        node.unread_count += new_posts;
                                    }
                                }
                            }
                        } else {
                            let node_unread = self.tab_tree.nodes.get(&tab_id).map(|n| n.unread_count).unwrap_or(0);
                            if node_unread > 0 {
                                state.unread_count = node_unread;
                            }
                        }

                        if prev_opt.is_none() {
                            state.scroll_y = 0.0;
                        }
                        state.thread_data = Some(remote_thread);
                        state.ensure_comment_contents();
                        self.ensure_focused_item_visible(tab_id);

                        if prev_opt.is_none() {
                            return scroll_to(
                                Id::new(THREAD_SCROLLABLE_ID),
                                AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                        }
                    }
                    Err(err_msg) => {
                        if err_msg.contains("404") || err_msg.contains("Not Found") {
                            let state = self.tab_states.entry(tab_id).or_default();
                            state.is_dead = true;
                            if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                node.is_dead = true;
                            }
                            if state.thread_data.is_none() {
                                let storage_dir = self.settings.storage_directory.clone();
                                if let Some(node) = self.tab_tree.nodes.get(&tab_id)
                                    && let TabKind::Thread { board_code, thread_no, .. } = &node.kind
                                    && let Some(cached_text) = crate::model::api::client::load_thread_archive(&storage_dir, board_code, *thread_no)
                                    && let Ok(cached_thread) = crate::model::api::parse_thread(&cached_text) {
                                        state.thread_data = Some(cached_thread);
                                        state.ensure_comment_contents();
                                    }
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::MergedLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(posts) = result {
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.merged_posts = posts;
                    state.ensure_comment_contents();
                }
                Task::none()
            }
            Message::CatalogLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(catalog) = result {
                    let all_threads: Vec<_> = crate::model::api::CatalogExt::all_threads(catalog.as_slice()).into_iter().cloned().collect();
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.catalog_data = Some(all_threads);
                    state.ensure_comment_contents();
                    state.scroll_y = 0.0;
                    self.ensure_focused_item_visible(tab_id);
                    return scroll_to(Id::new(crate::gui::components::catalog_view::CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                }
                Task::none()
            }
            Message::CatalogSortChanged(sort) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.catalog_sort = sort;
                    state.focused_idx = 0;
                    self.ensure_focused_item_visible(id);
                    return scroll_to(Id::new(crate::gui::components::catalog_view::CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                }
                Task::none()
            }
            Message::OpenCatalog { board_code } => {
                let clean_board = board_code.trim_matches('/').to_lowercase();
                let title = format!("/{}/ - Catalog", clean_board);
                let existing = self.tab_tree.nodes.iter().find_map(|(tid, node)| match &node.kind {
                    TabKind::Catalog { board_code: b, .. } if b == &clean_board => Some(*tid),
                    _ => None,
                });
                let tab_id = if let Some(id) = existing {
                    id
                } else {
                    self.tab_tree.add_tab(
                        None,
                        title,
                        TabKind::Catalog {
                            board_code: clean_board,
                            site: "4chan".to_string(),
                        },
                    )
                };
                self.tab_tree.select_tab(tab_id);
                self.switch_to_active_tab()
            }
            Message::OpenArchive { board_code } => {
                let clean_board = board_code.map(|b| b.trim_matches('/').to_lowercase());
                let title = if let Some(ref b) = clean_board {
                    format!("/{}/ - Archive", b)
                } else {
                    "Local Archive".to_string()
                };
                let existing = self.tab_tree.nodes.iter().find_map(|(tid, node)| match &node.kind {
                    TabKind::Archive { board_code: bc } if bc == &clean_board => Some(*tid),
                    _ => None,
                });
                let tab_id = if let Some(id) = existing {
                    id
                } else {
                    self.tab_tree.add_tab(
                        None,
                        title,
                        TabKind::Archive {
                            board_code: clean_board,
                        },
                    )
                };
                self.tab_tree.select_tab(tab_id);
                self.switch_to_active_tab()
            }
            Message::ArchiveThreadsLoaded { tab_id, result } => {
                self.is_refreshing = false;
                match result {
                    Ok((threads, boards)) => {
                        let state = self.tab_states.entry(tab_id).or_default();
                        state.archive_threads = Some(threads);
                        state.archive_boards = boards;
                        state.ensure_comment_contents();
                    }
                    Err(e) => {
                        tracing::error!(tab_id, error = %e, "Failed to load archive threads");
                    }
                }
                Task::none()
            }
            Message::ArchiveRescanComplete { tab_id, result } => {
                self.is_refreshing = false;
                let state = self.tab_states.entry(tab_id).or_default();
                state.is_scanning = false;
                match result {
                    Ok((report, threads, boards)) => {
                        state.archive_threads = Some(threads);
                        state.archive_boards = boards;
                        state.ensure_comment_contents();
                        state.scan_status_message = Some(format!(
                            "Scan complete: {} threads indexed in {:.2?}",
                            report.threads_found, report.duration
                        ));
                    }
                    Err(e) => {
                        tracing::error!(tab_id, error = %e, "Archive rescan failed");
                        state.scan_status_message = Some(format!("Scan error: {}", e));
                    }
                }
                Task::none()
            }
            Message::Catalog(cat_msg) => self.handle_catalog_message(cat_msg),
            Message::Archive(archive_msg) => self.handle_archive_message(archive_msg),
            Message::Board(board_msg) => self.handle_board_message(board_msg),
            Message::Thread(thread_msg) => self.handle_thread_message(thread_msg),
            Message::Container(container_msg) => self.handle_container_message(container_msg),
            Message::SearchBar(search_msg) => self.handle_search_message(search_msg),
            Message::WindowResized { width, height } => {
                self.window_width = width;
                self.window_height = height;
                let sidebar_w = if self.sidebar_visible { self.settings.sidebar_width } else { 0.0 };
                let vp_w = (width - sidebar_w).max(400.0);
                let vp_h = (height - 80.0).max(300.0);
                for state in self.tab_states.values_mut() {
                    state.viewport_width = vp_w;
                    state.viewport_height = vp_h;
                }
                self.default_state.viewport_width = vp_w;
                self.default_state.viewport_height = vp_h;
                Task::none()
            }
        }
    }

    pub(crate) fn handle_catalog_message(&mut self, msg: crate::gui::components::catalog_view::CatalogMessage) -> Task<Message> {
        use crate::gui::components::catalog_view::CatalogMessage;
        match msg {
            CatalogMessage::OpenThread { board_code, thread_no, title } => {
                if self.current_modifiers.control() {
                    self.open_child_thread_tab_in_background(board_code, thread_no, title)
                } else {
                    self.open_child_thread_tab(board_code, thread_no, title)
                }
            }
            CatalogMessage::OpenThreadBackground { board_code, thread_no, title } => {
                self.open_child_thread_tab_in_background(board_code, thread_no, title)
            }
            CatalogMessage::SortChanged(sort) => {
                self.update(Message::CatalogSortChanged(sort))
            }
            CatalogMessage::FilterChanged(query) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.search_filter = query;
                    state.focused_idx = 0;
                    self.ensure_focused_item_visible(id);
                }
                Task::none()
            }
            CatalogMessage::ThreadFocused(idx) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.focused_idx = idx;
                }
                Task::none()
            }
            CatalogMessage::Refresh => {
                self.manual_refresh_active_tab()
            }
            CatalogMessage::BackToBoard => {
                if let Some(tab) = self.tab_tree.get_active_tab()
                    && let TabKind::Catalog { board_code, .. } = &tab.kind {
                        let b = board_code.clone();
                        let existing = self.tab_tree.nodes.iter().find_map(|(tid, node)| match &node.kind {
                            TabKind::Board { board_code: bc, .. } if bc == &b => Some(*tid),
                            _ => None,
                        });
                        let tab_id = if let Some(id) = existing {
                            id
                        } else {
                            self.tab_tree.add_tab(
                                None,
                                format!("/{}/ - Board", b),
                                TabKind::board(b.clone(), "4chan"),
                            )
                        };
                        self.tab_tree.select_tab(tab_id);
                        return self.switch_to_active_tab();
                    }
                Task::none()
            }
        }
    }

    pub(crate) fn handle_archive_message(&mut self, msg: crate::gui::components::archive_view::ArchiveMessage) -> Task<Message> {
        use crate::gui::components::archive_view::ArchiveMessage;
        match msg {
            ArchiveMessage::OpenThread { board_code, thread_no, title } => {
                if self.current_modifiers.control() {
                    self.open_child_thread_tab_in_background(board_code, thread_no, title)
                } else {
                    self.open_child_thread_tab(board_code, thread_no, title)
                }
            }
            ArchiveMessage::OpenThreadBackground { board_code, thread_no, title } => {
                self.open_child_thread_tab_in_background(board_code, thread_no, title)
            }
            ArchiveMessage::DeleteThread { board_code, thread_no } => {
                let storage_dir = self.settings.storage_directory.clone();
                if let Ok(db) = crate::model::db::ArchiveDatabase::open_or_create(&storage_dir) {
                    let _ = db.delete_thread(&board_code, thread_no);
                }
                if let Some(folder) = crate::model::api::client::find_thread_archive_dir(&storage_dir, &board_code, thread_no)
                    && folder.exists() {
                        let _ = std::fs::remove_dir_all(&folder);
                    }
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(ref mut threads) = state.archive_threads {
                        threads.retain(|t| !(t.board == board_code && t.thread_no == thread_no));
                    }
                    state.scan_status_message = Some(format!("Deleted /{}/#{} and local files", board_code, thread_no));
                }
                Task::none()
            }
            ArchiveMessage::FilterChanged(q) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.search_filter = q;
                }
                Task::none()
            }
            ArchiveMessage::ToggleFullMediaOnly => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.archive_full_media_only = !state.archive_full_media_only;
                    state.focused_idx = 0;
                }
                Task::none()
            }
            ArchiveMessage::ToggleBoardPicker => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.archive_board_picker_open = !state.archive_board_picker_open;
                    if state.archive_board_picker_open {
                        let mut options = vec!["All Boards".to_string()];
                        for b in &state.archive_boards {
                            options.push(b.trim_start_matches('/').to_string());
                        }
                        let current_display = if let Some(tab) = self.tab_tree.get_active_tab() {
                            if let TabKind::Archive { board_code } = &tab.kind {
                                board_code.as_ref().map(|b| b.trim_start_matches('/').to_string()).unwrap_or_else(|| "All Boards".to_string())
                            } else {
                                "All Boards".to_string()
                            }
                        } else {
                            "All Boards".to_string()
                        };
                        state.archive_board_picker_idx = options.iter().position(|o| o == &current_display).unwrap_or(0);
                    }
                }
                Task::none()
            }
            ArchiveMessage::CloseBoardPicker => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.archive_board_picker_open = false;
                }
                Task::none()
            }
            ArchiveMessage::BoardSelected(selected) => {
                let board_code = if selected == "All Boards" {
                    None
                } else {
                    Some(selected.trim_start_matches('/').to_lowercase())
                };
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.archive_board_picker_open = false;
                    if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                        node.kind = TabKind::Archive { board_code: board_code.clone() };
                        node.title = if let Some(ref b) = board_code {
                            format!("/{}/ - Archive", b)
                        } else {
                            "Local Archive".to_string()
                        };
                    }
                    let state = self.tab_states.entry(id).or_default();
                    state.archive_threads = None;
                    self.is_refreshing = true;
                    return crate::gui::app::tasks::fetch_archive_threads(id, board_code, self.settings.storage_directory.clone());
                }
                Task::none()
            }
            ArchiveMessage::RescanArchive => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let board_code = if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Archive { board_code } = &tab.kind {
                            board_code.clone()
                    } else {
                        None
                    };
                    let state = self.tab_states.entry(id).or_default();
                    state.is_scanning = true;
                    state.scan_status_message = Some("Scanning archive directory...".to_string());
                    return crate::gui::app::tasks::rescan_archive_task(id, board_code, self.settings.storage_directory.clone(), false);
                }
                Task::none()
            }
            ArchiveMessage::RebuildDatabase => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let board_code = if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Archive { board_code } = &tab.kind {
                            board_code.clone()
                    } else {
                        None
                    };
                    let state = self.tab_states.entry(id).or_default();
                    state.is_scanning = true;
                    state.scan_status_message = Some("Rebuilding archive database...".to_string());
                    return crate::gui::app::tasks::rescan_archive_task(id, board_code, self.settings.storage_directory.clone(), true);
                }
                Task::none()
            }
            ArchiveMessage::ThreadFocused(idx) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.focused_idx = idx;
                    state.ensure_comment_content_at(idx);
                }
                Task::none()
            }
            ArchiveMessage::ToggleExpandMedia(thread_no) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(record) = state.archive_threads.as_ref().and_then(|t| t.iter().find(|r| r.thread_no == thread_no)) {
                        let post = record.to_op_post();
                        let board_code = record.board.clone();
                        return self.toggle_media_for_post(id, post, thread_no, board_code);
                    }
                }
                Task::none()
            }
            ArchiveMessage::CommentAction { path, thread_no, action } => {
                match action {
                    iced::widget::text_editor::Action::Click(_, kind) => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(threads) = &state.archive_threads
                                && let Some(idx) = threads.iter().position(|t| t.thread_no == thread_no) {
                                    state.focused_idx = idx;
                                }
                            let clean_fallback = state.archive_threads.as_ref().and_then(|threads| {
                                threads.iter().find(|t| t.thread_no == thread_no).and_then(|t| t.to_op_post().clean_com())
                            });
                            let content = state.comment_contents.entry(path).or_insert_with(|| {
                                iced::widget::text_editor::Content::with_text(&clean_fallback.unwrap_or_default())
                            });
                            content.perform(action);
                            if kind == iced::advanced::mouse::click::Kind::Single {
                                let cursor = content.cursor();
                                if let Some(line) = content.line(cursor.position.line)
                                    && let Some(crate::model::api::post::QuoteTarget::Url(url)) =
                                        crate::model::api::quote_target_at_col(&line.text, cursor.position.index)
                                {
                                    let _ = crate::gui::video::open_native_player(&url);
                                }
                            }
                        }
                    }
                    iced::widget::text_editor::Action::Scroll { lines } => {
                        let delta = (lines as f32) * 24.0;
                        return scroll_by(
                            Id::new(crate::gui::components::archive_view::ARCHIVE_SCROLLABLE_ID),
                            AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                    }
                    iced::widget::text_editor::Action::Edit(_) => {}
                    action => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            let clean_fallback = state.archive_threads.as_ref().and_then(|threads| {
                                threads.iter().find(|t| t.thread_no == thread_no).and_then(|t| t.to_op_post().clean_com())
                            });
                            let content = state.comment_contents.entry(path).or_insert_with(|| {
                                iced::widget::text_editor::Content::with_text(&clean_fallback.unwrap_or_default())
                            });
                            content.perform(action);
                        }
                    }
                }
                Task::none()
            }
            ArchiveMessage::Scrolled(viewport) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.scroll_y = viewport.absolute_offset().y;
                    state.viewport_y = viewport.bounds.y;
                    state.viewport_height = viewport.bounds.height;
                    state.viewport_width = viewport.bounds.width;
                    state.content_height = viewport.content.height;
                    state.ensure_comment_contents_for_scroll();
                }
                Task::none()
            }
        }
    }

    pub(crate) fn trigger_tab_blink(&mut self, tab_id: crate::model::tab::TabId) {
        self.tab_blink = Some(crate::gui::app::TabBlinkState {
            tab_id,
            start_time: std::time::Instant::now(),
        });
    }

    pub(crate) fn open_child_thread_tab_in_background(
        &mut self,
        board_code: String,
        thread_no: u64,
        title: String,
    ) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let existing = self.tab_tree.nodes.iter().find_map(|(id, node)| match &node.kind {
            TabKind::Thread { board_code: b, thread_no: t, .. }
                if b.trim_matches('/').to_lowercase() == clean_board && *t == thread_no => Some(*id),
            _ => None,
        });

        if let Some(existing_id) = existing {
            self.trigger_tab_blink(existing_id);
            Task::none()
        } else {
            let parent_id = self.tab_tree.active_tab_id;
            let tab_id = self.tab_tree.add_tab_unfocused(
                parent_id,
                title,
                TabKind::thread(clean_board.clone(), thread_no, "".to_string(), "4chan".to_string()),
            );
            let storage_dir = self.settings.storage_directory.clone();
            crate::gui::app::tasks::fetch_thread(tab_id, &clean_board, thread_no, storage_dir)
        }
    }
}
