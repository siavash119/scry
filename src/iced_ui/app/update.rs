use std::path::PathBuf;
use iced::widget::operation::{focus, scroll_by, scroll_to, snap_to, AbsoluteOffset, RelativeOffset};
use iced::widget::Id;
use iced::Task;

use crate::iced_ui::app::message::Message;
use crate::iced_ui::app::state::is_post_visible;
use crate::iced_ui::app::tasks::{
    download_and_open_video, download_thread_post_original, fetch_board, fetch_container, fetch_thread,
};
use crate::iced_ui::app::IcedApp;
use crate::iced_ui::components::board_view::{
    thread_card_id, BoardMessage, BOARD_SCROLLABLE_ID,
};
use crate::iced_ui::components::container_merged_view::{
    container_post_card_id, ContainerMessage, CONTAINER_SCROLLABLE_ID,
};
use crate::iced_ui::components::search_bar::{SearchBarMessage, BOTTOM_SEARCH_INPUT_ID};
use crate::iced_ui::components::sidebar::{
    DropPosition, SidebarMessage, SIDEBAR_URL_INPUT_ID, TAB_RENAME_INPUT_ID,
};
use crate::iced_ui::components::thread_view::{
    post_card_id, post_path_card_id, ThreadMessage, ThreadViewMode, THREAD_SCROLLABLE_ID,
};
use crate::iced_ui::operation::find_bounds;
use crate::model::api::client::{list_archived_threads, load_cached_file, load_thread_archive, ChanClient};
use crate::model::api::endpoint::{parse_target_url, ChanSite, ParsedTarget};
use crate::model::api::post::{Post, QuoteTarget};
use crate::model::api::{parse_index_page, parse_thread};
use crate::model::command::{parse_key_command_with_config, AppCommand};
use crate::model::settings::AppSettings;
use crate::model::tab::{TabId, TabKind};

impl IcedApp {
    pub fn update(&mut self, message: Message) -> Task<Message> {
        let prev_tree = self.tab_tree.clone();
        let task = self.update_inner(message);
        if self.tab_tree != prev_tree {
            let _ = self.tab_tree.save_session();
        }
        task
    }

    /// Consolidated media expansion helper for images, GIFs, and videos.
    fn toggle_media_for_post(
        &mut self,
        tab_id: TabId,
        post: Post,
        thread_no: u64,
        board_code: String,
    ) -> Task<Message> {
        let state = self.tab_states.entry(tab_id).or_default();
        if !post.has_file() {
            return Task::none();
        }

        if post.is_video() {
            let s_dir = self.settings.storage_directory.clone();
            return Task::perform(
                download_and_open_video(s_dir, board_code, thread_no, post),
                move |(p_no, result)| Message::OriginalMediaDownloaded {
                    tab_id,
                    post_no: p_no,
                    result,
                },
            );
        }

        let path = vec![post.no];
        if state.expanded_media.contains(&path) {
            state.expanded_media.retain(|no| no != &path);
            Task::perform(
                async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                move |_| Message::CheckMediaExpandedBounds(path),
            )
        } else {
            state.expanded_media.push(path.clone());
            let mut tasks = Vec::new();
            tasks.push(Task::perform(
                async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                move |_| Message::CheckMediaExpandedBounds(path),
            ));

            let s_dir = self.settings.storage_directory.clone();
            tasks.push(Task::perform(
                download_thread_post_original(s_dir, board_code, thread_no, post),
                move |(p_no, result)| Message::OriginalMediaDownloaded {
                    tab_id,
                    post_no: p_no,
                    result,
                },
            ));

            Task::batch(tasks)
        }
    }

    fn update_inner(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AutoUpdateTick => {
                let storage_dir = self.settings.storage_directory.clone();
                let mut tasks = Vec::new();

                for (&tab_id, node) in &self.tab_tree.nodes {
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
                if let Ok(remote_thread) = result {
                    let state = self.tab_states.entry(tab_id).or_default();
                    let prev_opt = state.thread_data.as_ref().map(|t| t.posts.len());
                    let new_total = remote_thread.posts.len();

                    if let Some(prev) = prev_opt {
                        let new_posts = new_total.saturating_sub(prev);
                        if new_posts > 0 {
                            let is_active = self.tab_tree.active_tab_id == Some(tab_id);
                            let was_at_bottom = is_active
                                && (state.focused_idx + 1 >= prev
                                    || (state.content_height > 0.0
                                        && state.scroll_y + state.viewport_height >= state.content_height - 60.0));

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
                        state.unread_count = 0;
                    }

                    state.thread_data = Some(remote_thread);
                    state.ensure_comment_contents();
                }
                Task::none()
            }
            Message::OriginalMediaDownloaded { result, .. } => {
                if let Ok(path) = &result
                    && path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("gif")).unwrap_or(false)
                        && !self.gif_cache.contains_key(path)
                            && let Ok(anim) = crate::iced_ui::gif::GifAnimation::load_from_file(path) {
                                self.gif_cache.insert(path.clone(), anim);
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
                                    AbsoluteOffset { x: 0.0, y: delta },
                                );
                            }
                        } else {
                            // Post fits inside view: ensure entire post is visible
                            if card_bottom > win_bottom {
                                let delta = card_bottom - win_bottom;
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta },
                                );
                            }
                            if card_top < win_top {
                                let delta = card_top - win_top;
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta },
                                );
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
                                    AbsoluteOffset { x: 0.0, y: delta },
                                );
                            }
                        } else {
                            // Post fits inside view: ensure entire post is visible
                            if card_top < win_top {
                                let delta = card_top - win_top;
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta },
                                );
                            }
                            if card_bottom > win_bottom {
                                let delta = card_bottom - win_bottom;
                                return scroll_by(
                                    scroller_id,
                                    AbsoluteOffset { x: 0.0, y: delta },
                                );
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::CheckMediaExpandedBounds(path) => {
                let target_id = if let Some(tab) = self.tab_tree.get_active_tab() {
                    match &tab.kind {
                        TabKind::Container => {
                            if let Some(post_no) = path.first() {
                                container_post_card_id(*post_no)
                            } else {
                                post_path_card_id(&path)
                            }
                        }
                        TabKind::Board { .. } => {
                            if let Some(post_no) = path.first() {
                                if let Some(id) = self.tab_tree.active_tab_id
                                    && let Some(state) = self.tab_states.get(&id)
                                    && let Some(index) = &state.board_data
                                    && index.threads.iter().any(|t| t.op().map(|op| op.no == *post_no).unwrap_or(false)) {
                                        thread_card_id(*post_no)
                                    } else {
                                        post_card_id(*post_no)
                                    }
                            } else {
                                post_path_card_id(&path)
                            }
                        }
                        _ => post_path_card_id(&path),
                    }
                } else {
                    post_path_card_id(&path)
                };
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
                    let card_top = placement.card_screen_bounds.y;
                    let card_bottom = placement.card_screen_bounds.y + placement.card_screen_bounds.height;
                    let card_height = placement.card_screen_bounds.height;
                    let win_top = placement.viewport_screen_bounds.y + 8.0;
                    let win_bottom = placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - 8.0;
                    let win_height = win_bottom - win_top;

                    let delta = if card_height > win_height {
                        // Card is taller than viewport: position the top of the post at win_top so the post header and top of image are fully in view
                        card_top - win_top
                    } else if card_top < win_top {
                        // Card top extends above viewport (e.g. after collapsing or when scrolled down): scroll up so top of post is at win_top
                        card_top - win_top
                    } else if card_bottom > win_bottom {
                        // Card bottom extends below viewport: scroll down so bottom of post is at win_bottom
                        card_bottom - win_bottom
                    } else {
                        // Post is already fully in view!
                        0.0
                    };

                    if delta.abs() > 1.0 {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            state.scroll_y = (state.scroll_y + delta).max(0.0);
                        }
                        return scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta });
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
                        return scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta });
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
                        return scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta });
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
            Message::CommandTriggered(cmd) => self.handle_command(cmd),
            Message::Sidebar(sidebar_msg) => match sidebar_msg {
                SidebarMessage::TabSelected(tab_id) => {
                    self.tab_tree.select_tab(tab_id);
                    self.switch_to_active_tab()
                }
                SidebarMessage::UrlInputChanged(val) => {
                    self.sidebar_url_input = val;
                    Task::none()
                }
                SidebarMessage::UrlSubmitted => {
                    if let Some(target) = parse_target_url(&self.sidebar_url_input) {
                        self.sidebar_url_input.clear();
                        let parent_id = self.tab_tree.active_tab_id;
                        match target {
                            ParsedTarget::Board { board_code } => {
                                let tab_id = self.tab_tree.add_tab(
                                    parent_id,
                                    format!("/{}/ - Board", board_code),
                                    TabKind::board(board_code.clone(), "4chan".to_string()),
                                );
                                self.tab_tree.select_tab(tab_id);
                                self.is_refreshing = true;
                                return fetch_board(tab_id, &board_code, 1, self.settings.storage_directory.clone());
                            }
                            ParsedTarget::Thread { board_code, thread_no } => {
                                let tab_id = self.tab_tree.add_tab(
                                    parent_id,
                                    format!("/{}/ - #{}", board_code, thread_no),
                                    TabKind::thread(board_code.clone(), thread_no, "".to_string(), "4chan".to_string()),
                                );
                                self.tab_tree.select_tab(tab_id);
                                self.is_refreshing = true;
                                return fetch_thread(tab_id, &board_code, thread_no, self.settings.storage_directory.clone());
                            }
                        }
                    }
                    Task::none()
                }
                SidebarMessage::OpenArchives => {
                    let archived = list_archived_threads(&self.settings.storage_directory);
                    let parent_id = self.tab_tree.active_tab_id;
                    if let Some(first) = archived.first() {
                        let tab_id = self.tab_tree.add_tab(
                            parent_id,
                            format!("/{}/ - #{}", first.board, first.thread_no),
                            TabKind::thread(first.board.clone(), first.thread_no, "".to_string(), "4chan".to_string()),
                        );
                        self.tab_tree.select_tab(tab_id);
                        self.is_refreshing = true;
                        return fetch_thread(tab_id, &first.board, first.thread_no, self.settings.storage_directory.clone());
                    }
                    Task::none()
                }
                SidebarMessage::OpenSettings => {
                    self.is_settings_open = true;
                    self.settings_storage_input = self.settings.storage_directory.to_string_lossy().to_string();
                    self.settings_status_message = None;
                    Task::none()
                }
                SidebarMessage::DragStarted(id) => {
                    self.dragged_tab = Some(id);
                    self.drop_target = None;
                    Task::none()
                }
                SidebarMessage::DragOver(target) => {
                    if let Some(dragged_id) = self.dragged_tab
                        && (target.position == DropPosition::RootEnd
                            || (dragged_id != target.target_id && !self.tab_tree.is_descendant(dragged_id, target.target_id)))
                        {
                            self.drop_target = Some(target);
                        }
                    Task::none()
                }
                SidebarMessage::DragLeave => {
                    self.drop_target = None;
                    Task::none()
                }
                SidebarMessage::Drop => {
                    if let Some(dragged_id) = self.dragged_tab
                        && let Some(drop_target) = self.drop_target {
                            match drop_target.position {
                                DropPosition::Before => {
                                    self.tab_tree.drop_before(dragged_id, drop_target.target_id);
                                }
                                DropPosition::Into => {
                                    self.tab_tree.drop_into(dragged_id, drop_target.target_id);
                                }
                                DropPosition::After => {
                                    self.tab_tree.drop_after(dragged_id, drop_target.target_id);
                                }
                                DropPosition::RootEnd => {
                                    self.tab_tree.move_to_root_end(dragged_id);
                                }
                            }
                            let _ = self.tab_tree.save_session();
                        }
                    self.dragged_tab = None;
                    self.drop_target = None;
                    Task::none()
                }
                SidebarMessage::CancelDrag => {
                    self.dragged_tab = None;
                    self.drop_target = None;
                    Task::none()
                }
                SidebarMessage::MoveTabUp(id) => {
                    self.context_menu_tab = None;
                    self.tab_tree.move_up(id);
                    let _ = self.tab_tree.save_session();
                    Task::none()
                }
                SidebarMessage::MoveTabDown(id) => {
                    self.context_menu_tab = None;
                    self.tab_tree.move_down(id);
                    let _ = self.tab_tree.save_session();
                    Task::none()
                }
                SidebarMessage::IncreaseIndent(id) => {
                    self.context_menu_tab = None;
                    self.tab_tree.increase_indent(id);
                    let _ = self.tab_tree.save_session();
                    Task::none()
                }
                SidebarMessage::DecreaseIndent(id) => {
                    self.context_menu_tab = None;
                    self.tab_tree.decrease_indent(id);
                    let _ = self.tab_tree.save_session();
                    Task::none()
                }
                SidebarMessage::TabContextMenu(id) => {
                    self.context_menu_tab = if self.context_menu_tab == Some(id) {
                        None
                    } else {
                        Some(id)
                    };
                    Task::none()
                }
                SidebarMessage::CloseContextMenu => {
                    self.context_menu_tab = None;
                    Task::none()
                }
                SidebarMessage::CloseTab(id) => {
                    self.context_menu_tab = None;
                    if self.renaming_tab == Some(id) {
                        self.renaming_tab = None;
                        self.renaming_title.clear();
                    }
                    if self.dragged_tab == Some(id) {
                        self.dragged_tab = None;
                        self.drop_target = None;
                    }
                    let was_active = self.tab_tree.active_tab_id == Some(id);
                    self.tab_tree.remove_tab(id);
                    let _ = self.tab_tree.save_session();
                    if was_active
                        && let Some(next_tab) = self.tab_tree.flatten_visible().first() {
                            let next_id = next_tab.id;
                            self.tab_tree.select_tab(next_id);
                            return self.switch_to_active_tab();
                        }
                    Task::none()
                }
                SidebarMessage::StartRename(id) => {
                    self.context_menu_tab = None;
                    if let Some(node) = self.tab_tree.get_node(id) {
                        self.renaming_tab = Some(id);
                        self.renaming_title = node.title.clone();
                        return focus(Id::new(TAB_RENAME_INPUT_ID));
                    }
                    Task::none()
                }
                SidebarMessage::RenameInputChanged(val) => {
                    self.renaming_title = val;
                    Task::none()
                }
                SidebarMessage::RenameSubmitted => {
                    if let Some(id) = self.renaming_tab {
                        let trimmed = self.renaming_title.trim();
                        if !trimmed.is_empty() {
                            self.tab_tree.rename_tab(id, trimmed.to_string());
                            let _ = self.tab_tree.save_session();
                        }
                    }
                    self.renaming_tab = None;
                    self.renaming_title.clear();
                    Task::none()
                }
                SidebarMessage::CancelRename => {
                    self.renaming_tab = None;
                    self.renaming_title.clear();
                    Task::none()
                }
            },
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
            Message::OpenSettings => {
                self.is_settings_open = true;
                self.settings_storage_input = self.settings.storage_directory.to_string_lossy().to_string();
                self.settings_status_message = None;
                self.settings_keybind_inputs.clear();
                for (action, chords) in &self.settings.keybinds {
                    self.settings_keybind_inputs.insert(action.clone(), chords.join(", "));
                }
                Task::none()
            }
            Message::CloseSettings => {
                self.is_settings_open = false;
                self.settings_status_message = None;
                Task::none()
            }
            Message::ThemeSelected(theme) => {
                self.settings.theme = theme;
                if self.settings.theme == "custom" && self.settings.custom_colors.is_none() {
                    self.settings.custom_colors = Some(crate::model::settings::CustomColors::from_palette(&self.active_palette));
                }
                self.active_palette = self.settings.resolve_palette();
                let _ = self.settings.save();
                Task::none()
            }
            Message::CustomColorInputChanged { field, value } => {
                if self.settings.custom_colors.is_none() {
                    self.settings.custom_colors = Some(crate::model::settings::CustomColors::from_palette(&self.active_palette));
                }
                if let Some(colors) = &mut self.settings.custom_colors {
                    match field.as_str() {
                        "bg_base" => colors.bg_base = value,
                        "bg_surface" => colors.bg_surface = value,
                        "bg_card" => colors.bg_card = value,
                        "bg_card_alt" => colors.bg_card_alt = value,
                        "bg_card_hover" => colors.bg_card_hover = value,
                        "bg_input" => colors.bg_input = value,
                        "bg_input_alt" => colors.bg_input_alt = value,
                        "border_color" => colors.border_color = value,
                        "border_subtle" => colors.border_subtle = value,
                        "accent" => colors.accent = value,
                        "accent_hover" => colors.accent_hover = value,
                        "accent_green" => colors.accent_green = value,
                        "accent_orange" => colors.accent_orange = value,
                        "danger" => colors.danger = value,
                        "danger_hover" => colors.danger_hover = value,
                        "text_primary" => colors.text_primary = value,
                        "text_secondary" => colors.text_secondary = value,
                        "text_muted" => colors.text_muted = value,
                        "match_highlight" => colors.match_highlight = value,
                        _ => {}
                    }
                }
                self.active_palette = self.settings.resolve_palette();
                let _ = self.settings.save();
                Task::none()
            }
            Message::ResetCustomColors(base) => {
                let palette = match base.to_lowercase().as_str() {
                    "light" => crate::iced_ui::theme::LIGHT_PALETTE,
                    _ => crate::iced_ui::theme::DARK_PALETTE,
                };
                self.settings.custom_colors = Some(crate::model::settings::CustomColors::from_palette(&palette));
                self.active_palette = self.settings.resolve_palette();
                let _ = self.settings.save();
                Task::none()
            }
            Message::SettingsStorageInputChanged(val) => {
                self.settings_storage_input = val;
                Task::none()
            }
            Message::SaveStorageDirectory => {
                let trimmed = self.settings_storage_input.trim();
                if !trimmed.is_empty() {
                    let new_dir = PathBuf::from(trimmed);
                    let _ = std::fs::create_dir_all(&new_dir);
                    self.settings.storage_directory = new_dir.clone();
                    let _ = self.settings.save();
                    self.settings_status_message = Some(format!("✓ Saved & Active: {}", new_dir.display()));
                }
                Task::none()
            }
            Message::ResetStorageDirectoryToDefault => {
                let default_dir = AppSettings::default_storage_dir();
                self.settings_storage_input = default_dir.to_string_lossy().to_string();
                let _ = std::fs::create_dir_all(&default_dir);
                self.settings.storage_directory = default_dir.clone();
                let _ = self.settings.save();
                self.settings_status_message = Some(format!("✓ Reset to Default: {}", default_dir.display()));
                Task::none()
            }
            Message::OpenStorageDirectoryInFileManager => {
                let _ = std::fs::create_dir_all(&self.settings.storage_directory);
                let _ = crate::iced_ui::video::open_native_player(&self.settings.storage_directory.to_string_lossy());
                Task::none()
            }
            Message::ToggleSettingsAutoArchive => {
                self.settings.auto_archive = !self.settings.auto_archive;
                let _ = self.settings.save();
                Task::none()
            }
            Message::ToggleSettingsAutoUpdate => {
                self.settings.auto_update_threads = !self.settings.auto_update_threads;
                let _ = self.settings.save();
                Task::none()
            }
            Message::IncreaseFontSize => {
                let cur = self.settings.post_font_scale;
                self.settings.post_font_scale = ((cur + 0.1).min(2.5) * 10.0).round() / 10.0;
                let _ = self.settings.save();
                Task::none()
            }
            Message::DecreaseFontSize => {
                let cur = self.settings.post_font_scale;
                self.settings.post_font_scale = ((cur - 0.1).max(0.6) * 10.0).round() / 10.0;
                let _ = self.settings.save();
                Task::none()
            }
            Message::ResetFontSize => {
                self.settings.post_font_scale = 1.0;
                let _ = self.settings.save();
                Task::none()
            }
            Message::ResetKeybindsToDefault => {
                self.settings.keybinds = crate::model::command::default_keybinds();
                self.settings_keybind_inputs.clear();
                for (action, chords) in &self.settings.keybinds {
                    self.settings_keybind_inputs.insert(action.clone(), chords.join(", "));
                }
                let _ = self.settings.save();
                self.settings_status_message = Some("✓ Keybindings reset to defaults".to_string());
                Task::none()
            }
            Message::UpdateActionKeybinds { action, keys_str } => {
                self.settings_keybind_inputs.insert(action.clone(), keys_str.clone());

                let keys: Vec<String> = keys_str
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();

                for (other_action, other_keys) in self.settings.keybinds.iter_mut() {
                    if other_action != &action {
                        other_keys.retain(|k| {
                            let other_chord = crate::model::command::KeybindChord::parse(k);
                            !keys.iter().any(|new_k| crate::model::command::KeybindChord::parse(new_k) == other_chord)
                        });
                    }
                }

                self.settings.keybinds.insert(action, keys);
                let _ = self.settings.save();
                Task::none()
            }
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
                    state.focused_idx = 0;
                    return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                }
                Task::none()
            }
            Message::ThreadLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(remote_thread) = result {
                    let state = self.tab_states.entry(tab_id).or_default();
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
                                    || (state.content_height > 0.0
                                        && state.scroll_y + state.viewport_height >= state.content_height - 60.0));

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
                        state.unread_count = 0;
                    }

                    state.thread_data = Some(remote_thread);
                    state.ensure_comment_contents();
                }
                Task::none()
            }
            Message::MergedLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(posts) = result {
                    self.tab_states.entry(tab_id).or_default().merged_posts = posts;
                }
                Task::none()
            }
            Message::Board(board_msg) => match board_msg {
                BoardMessage::OpenThread { board_code, thread_no, title } => {
                    let existing = self.tab_tree.nodes.iter().find_map(|(tid, node)| match &node.kind {
                        TabKind::Thread { board_code: b, thread_no: t, .. } if b == &board_code && *t == thread_no => Some(*tid),
                        _ => None,
                    });

                    if let Some(existing_tab_id) = existing {
                        self.tab_tree.select_tab(existing_tab_id);
                        self.switch_to_active_tab()
                    } else {
                        let parent_id = self.tab_tree.active_tab_id;
                        let tab_id = self.tab_tree.add_tab(
                            parent_id,
                            title,
                            TabKind::thread(board_code.clone(), thread_no, "".to_string(), "4chan".to_string()),
                        );
                        self.tab_states.entry(tab_id).or_default();
                        self.tab_tree.select_tab(tab_id);
                        self.is_refreshing = true;
                        fetch_thread(tab_id, &board_code, thread_no, self.settings.storage_directory.clone())
                    }
                }
                BoardMessage::FilterChanged(q) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        self.tab_states.entry(id).or_default().search_filter = q;
                    }
                    Task::none()
                }
                BoardMessage::ThreadFocused(idx) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        self.tab_states.entry(id).or_default().focused_idx = idx;
                    }
                    Task::none()
                }
                BoardMessage::ToggleExpandMedia(post_no) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let target = if let Some(tab) = self.tab_tree.get_active_tab()
                            && let TabKind::Board { board_code, .. } = &tab.kind
                            && let Some(state) = self.tab_states.get(&id)
                            && let Some(index) = &state.board_data {
                                index.threads.iter().find_map(|t| {
                                    if let Some(op) = t.op() && op.no == post_no {
                                        Some((op.clone(), op.no, board_code.clone()))
                                    } else if let Some(reply) = t.replies().iter().find(|r| r.no == post_no) {
                                        Some((reply.clone(), t.op().map(|o| o.no).unwrap_or(post_no), board_code.clone()))
                                    } else {
                                        None
                                    }
                                })
                        } else {
                            None
                        };

                        if let Some((p, t_no, b_code)) = target {
                            return self.toggle_media_for_post(id, p, t_no, b_code);
                        }
                    }
                    Task::none()
                }
                BoardMessage::CommentAction { path, post_no: _, action } => {
                    match action {
                        iced::widget::text_editor::Action::Click(_) => {
                            if let Some(id) = self.tab_tree.active_tab_id {
                                let state = self.tab_states.entry(id).or_default();
                                if let Some(top_no) = path.first()
                                    && let Some(index) = &state.board_data
                                    && let Some(idx) = index.threads.iter().position(|t| t.op().map(|op| op.no == *top_no).unwrap_or(false)) {
                                        state.focused_idx = idx;
                                    }
                                if let Some(content) = state.comment_contents.get_mut(&path) {
                                    content.perform(action);
                                }
                            }
                        }
                        iced::widget::text_editor::Action::Scroll { lines } => {
                            let delta = (lines as f32) * 24.0;
                            return scroll_by(
                                Id::new(BOARD_SCROLLABLE_ID),
                                AbsoluteOffset { x: 0.0, y: delta },
                            );
                        }
                        iced::widget::text_editor::Action::Edit(_) => {}
                        action => {
                            if let Some(id) = self.tab_tree.active_tab_id {
                                let state = self.tab_states.entry(id).or_default();
                                if let Some(content) = state.comment_contents.get_mut(&path) {
                                    content.perform(action);
                                }
                            }
                        }
                    }
                    Task::none()
                }
                BoardMessage::Scrolled(viewport) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        state.scroll_y = viewport.absolute_offset().y;
                        state.viewport_y = viewport.bounds().y;
                        state.viewport_height = viewport.bounds().height;
                        state.viewport_width = viewport.bounds().width;
                        state.content_height = viewport.content_bounds().height;
                    }
                    Task::none()
                }
                BoardMessage::NextPage => {
                    if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Board { board_code, page, site } = &tab.kind {
                            let next_page = *page + 1;
                            let b = board_code.clone();
                            let s = site.clone();
                            if let Some(active_id) = self.tab_tree.active_tab_id {
                                self.tab_tree.rename_tab(active_id, format!("/{}/ - Page {}", b, next_page));
                                if let Some(node) = self.tab_tree.get_node_mut(active_id) {
                                    node.kind = TabKind::Board {
                                        board_code: b.clone(),
                                        page: next_page,
                                        site: s,
                                    };
                                }
                                let state = self.tab_states.entry(active_id).or_default();
                                state.focused_idx = 0;
                                state.scroll_y = 0.0;
                                self.is_refreshing = true;
                                let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                let fetch_task = fetch_board(active_id, &b, next_page, self.settings.storage_directory.clone());
                                return Task::batch(vec![scroll_task, fetch_task]);
                            }
                        }
                    Task::none()
                }
                BoardMessage::PrevPage => {
                    if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Board { board_code, page, site } = &tab.kind
                            && *page > 1 {
                                let prev_page = *page - 1;
                                let b = board_code.clone();
                                let s = site.clone();
                                if let Some(active_id) = self.tab_tree.active_tab_id {
                                    let title = if prev_page == 1 {
                                        format!("/{}/ - Index", b)
                                    } else {
                                        format!("/{}/ - Page {}", b, prev_page)
                                    };
                                    self.tab_tree.rename_tab(active_id, title);
                                    if let Some(node) = self.tab_tree.get_node_mut(active_id) {
                                        node.kind = TabKind::Board {
                                            board_code: b.clone(),
                                            page: prev_page,
                                            site: s,
                                        };
                                    }
                                    let state = self.tab_states.entry(active_id).or_default();
                                    state.focused_idx = 0;
                                    state.scroll_y = 0.0;
                                    self.is_refreshing = true;
                                    let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                    let fetch_task = fetch_board(active_id, &b, prev_page, self.settings.storage_directory.clone());
                                    return Task::batch(vec![scroll_task, fetch_task]);
                                }
                            }
                    Task::none()
                }
                BoardMessage::Refresh => {
                    self.manual_refresh_active_tab()
                }
            },
            Message::Thread(thread_msg) => match thread_msg {
                ThreadMessage::ViewModeChanged(mode) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        let is_toggling_on_images_only = mode == ThreadViewMode::ImagesOnly;
                        state.view_mode = mode;
                        if let Some(thread) = &state.thread_data
                            && !thread.posts.is_empty() {
                                if is_toggling_on_images_only
                                    && !is_post_visible(
                                        &thread.posts.get(state.focused_idx).cloned().unwrap_or_default(),
                                        ThreadViewMode::ImagesOnly,
                                        &state.search_filter,
                                    )
                                        && let Some(first_vis) = (state.focused_idx..thread.posts.len())
                                            .chain(0..state.focused_idx)
                                            .find(|&i| is_post_visible(&thread.posts[i], ThreadViewMode::ImagesOnly, &state.search_filter))
                                        {
                                            state.focused_idx = first_vis;
                                        }
                                let post_no = thread.posts[state.focused_idx.min(thread.posts.len() - 1)].no;
                                let target_id = post_card_id(post_no);
                                return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                    Message::PostBoundsResolved {
                                        placement,
                                        is_nav_down: true,
                                        scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                    }
                                });
                            }
                    }
                    Task::none()
                }
                ThreadMessage::FilterChanged(q) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        state.search_filter = q;
                        if let Some(thread) = &state.thread_data
                            && !is_post_visible(&thread.posts.get(state.focused_idx).cloned().unwrap_or_default(), state.view_mode, &state.search_filter)
                                && let Some(first_vis) = (state.focused_idx..thread.posts.len())
                                    .chain(0..state.focused_idx)
                                    .find(|&i| is_post_visible(&thread.posts[i], state.view_mode, &state.search_filter))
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
                        if let Some(thread) = &state.thread_data
                            && idx + 1 >= thread.posts.len() {
                                state.unread_count = 0;
                                if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                                    node.unread_count = 0;
                                }
                            }
                    }
                    Task::none()
                }
                ThreadMessage::Scrolled(viewport) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        state.scroll_y = viewport.absolute_offset().y;
                        state.viewport_y = viewport.bounds().y;
                        state.viewport_height = viewport.bounds().height;
                        state.viewport_width = viewport.bounds().width;
                        state.content_height = viewport.content_bounds().height;

                        if state.content_height > 0.0
                            && state.scroll_y + state.viewport_height >= state.content_height - 60.0
                        {
                            state.unread_count = 0;
                            if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                                node.unread_count = 0;
                            }
                        }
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
                        return snap_to(
                            Id::new(THREAD_SCROLLABLE_ID),
                            RelativeOffset::END,
                        );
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
                            let check_path = path;
                            return Task::perform(
                                async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                move |_| Message::CheckMediaExpandedBounds(check_path),
                            );
                        } else {
                            state.expanded_media.push(path.clone());
                            let mut tasks = Vec::new();
                            let check_path = path;
                            tasks.push(Task::perform(
                                async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                move |_| Message::CheckMediaExpandedBounds(check_path),
                            ));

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
                            async move { (path.clone(), crate::iced_ui::gif::GifAnimation::load_from_file(&path)) },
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
                    }
                }
                ThreadMessage::CommentAction { path, post_no: _, action } => {
                    match action {
                        iced::widget::text_editor::Action::Click(_) => {
                            if let Some(id) = self.tab_tree.active_tab_id {
                                let state = self.tab_states.entry(id).or_default();
                                if let Some(top_no) = path.first()
                                    && let Some(thread) = &state.thread_data
                                        && let Some(idx) = thread.posts.iter().position(|p| p.no == *top_no) {
                                            state.focused_idx = idx;
                                        }
                                if let Some(content) = state.comment_contents.get_mut(&path) {
                                    content.perform(action);
                                    let cursor = content.cursor();
                                    if let Some(line) = content.line(cursor.position.line)
                                        && let Some(target) = crate::model::api::quote_target_at_col(&line.text, cursor.position.column) {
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
                                AbsoluteOffset { x: 0.0, y: delta },
                            );
                        }
                        iced::widget::text_editor::Action::Edit(_) => {}
                        action => {
                            if let Some(id) = self.tab_tree.active_tab_id {
                                let state = self.tab_states.entry(id).or_default();
                                if let Some(content) = state.comment_contents.get_mut(&path) {
                                    content.perform(action);
                                }
                            }
                        }
                    }
                    Task::none()
                }
                ThreadMessage::QuoteRightClicked { target } => {
                    match target {
                        QuoteTarget::Local(quoted_no) => {
                            if let Some(id) = self.tab_tree.active_tab_id {
                                let state = self.tab_states.entry(id).or_default();
                                if let Some(thread) = &state.thread_data
                                    && let Some(idx) = thread.posts.iter().position(|p| p.no == quoted_no) {
                                        state.focused_idx = idx;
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
                    }
                }
            },
            Message::Container(container_msg) => match container_msg {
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
                        self.tab_states.entry(id).or_default().focused_idx = idx;
                    }
                    Task::none()
                }
                ContainerMessage::ToggleExpandMedia(post_no) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let target = self.tab_states.get(&id).and_then(|state| {
                            state.merged_posts.iter().find(|i| i.post.no == post_no)
                                .map(|i| (i.post.clone(), i.thread_no, i.board_code.clone()))
                        });
                        if let Some((post, thread_no, board_code)) = target {
                            return self.toggle_media_for_post(id, post, thread_no, board_code);
                        }
                    }
                    Task::none()
                }
                ContainerMessage::RequestLoadGif(path) => {
                    if !self.gif_cache.contains_key(&path) {
                        return Task::perform(
                            async move { (path.clone(), crate::iced_ui::gif::GifAnimation::load_from_file(&path)) },
                            |(path, animation)| Message::GifLoaded { path, animation },
                        );
                    }
                    Task::none()
                }
                ContainerMessage::OpenThread { board_code, thread_no, post_no } => {
                    self.open_cross_thread_tab(board_code, thread_no, Some(post_no))
                }
            },
            Message::SearchBar(search_msg) => match search_msg {
                SearchBarMessage::QueryChanged(q) => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        self.tab_states.entry(id).or_default().in_page_search_query = q;
                    }
                    Task::none()
                }
                SearchBarMessage::Next => self.navigate_search_match(true),
                SearchBarMessage::Prev => self.navigate_search_match(false),
                SearchBarMessage::Submit => {
                    let nav_task = self.navigate_search_match(true);
                    let unfocus_task = iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus());
                    Task::batch(vec![nav_task, unfocus_task])
                }
                SearchBarMessage::ToggleHighlight => {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        state.in_page_search_highlight = !state.in_page_search_highlight;
                    }
                    Task::none()
                }
                SearchBarMessage::Close => {
                    self.is_search_open = false;
                    if let Some(id) = self.tab_tree.active_tab_id {
                        self.tab_states.entry(id).or_default().in_page_search_highlight = false;
                    }
                    Task::none()
                }
            },
        }
    }

    fn handle_command(&mut self, cmd: AppCommand) -> Task<Message> {
        let active_id = self.tab_tree.active_tab_id;
        match cmd {
            AppCommand::SelectNextTab => {
                self.tab_tree.select_next();
                return self.switch_to_active_tab();
            }
            AppCommand::SelectPrevTab => {
                self.tab_tree.select_prev();
                return self.switch_to_active_tab();
            }
            AppCommand::NewTab => {
                let parent_id = self.tab_tree.active_tab_id;
                let tab_id = self.tab_tree.add_tab(
                    parent_id,
                    "New Tab".to_string(),
                    TabKind::Blank,
                );
                self.tab_tree.select_tab(tab_id);
                self.sidebar_visible = true;
                return focus(Id::new(SIDEBAR_URL_INPUT_ID));
            }
            AppCommand::NewContainer => {
                let parent_id = self.tab_tree.active_tab_id;
                let tab_id = self.tab_tree.add_container(parent_id, "Container".to_string());
                self.tab_tree.select_tab(tab_id);
                self.renaming_tab = Some(tab_id);
                self.renaming_title = "Container".to_string();
                self.sidebar_visible = true;
                return focus(Id::new(TAB_RENAME_INPUT_ID));
            }
            AppCommand::CloseActiveTab => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let visible = self.tab_tree.flatten_visible();
                    let next_tab_id = if let Some(idx) = visible.iter().position(|t| t.id == id) {
                        if idx + 1 < visible.len() {
                            Some(visible[idx + 1].id)
                        } else if idx > 0 {
                            Some(visible[idx - 1].id)
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    self.tab_tree.remove_tab(id);
                    if let Some(next_id) = next_tab_id {
                        self.tab_tree.select_tab(next_id);
                        return self.switch_to_active_tab();
                    }
                }
            }
            AppCommand::ToggleSidebar => {
                self.sidebar_visible = !self.sidebar_visible;
            }
            AppCommand::MoveTabUp => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.move_up(id);
                }
            }
            AppCommand::MoveTabDown => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.move_down(id);
                }
            }
            AppCommand::IncreaseIndent => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.increase_indent(id);
                }
            }
            AppCommand::DecreaseIndent => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.decrease_indent(id);
                }
            }
            AppCommand::CollapseActiveTab => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.set_collapsed(id, true);
                }
            }
            AppCommand::ExpandActiveTab => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.set_collapsed(id, false);
                }
            }
            AppCommand::NavigateNext => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { .. } => {
                                if let Some(thread) = &state.thread_data
                                    && !thread.posts.is_empty() {
                                        let next_idx = ((state.focused_idx + 1)..thread.posts.len())
                                            .find(|&i| is_post_visible(&thread.posts[i], state.view_mode, &state.search_filter));

                                        if let Some(idx) = next_idx {
                                            state.focused_idx = idx;
                                            if idx + 1 >= thread.posts.len() {
                                                state.unread_count = 0;
                                                if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                                                    node.unread_count = 0;
                                                }
                                            }
                                            let post_no = thread.posts[idx].no;
                                            let target_id = post_card_id(post_no);
                                            return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                Message::PostBoundsResolved {
                                                    placement,
                                                    is_nav_down: true,
                                                    scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                                }
                                            });
                                        } else {
                                            state.unread_count = 0;
                                            if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                                                node.unread_count = 0;
                                            }
                                            return snap_to(Id::new(THREAD_SCROLLABLE_ID), RelativeOffset::END);
                                        }
                                    }
                            }
                            TabKind::Board { .. } => {
                                if let Some(index) = &state.board_data
                                    && !index.threads.is_empty() {
                                        let q = state.search_filter.trim().to_lowercase();
                                        let next_idx = ((state.focused_idx + 1)..index.threads.len())
                                            .find(|&i| {
                                                if q.is_empty() {
                                                    return true;
                                                }
                                                let t = &index.threads[i];
                                                if let Some(op) = t.op() {
                                                    let sub = op.clean_sub().unwrap_or_default();
                                                    let com = op.clean_com().unwrap_or_default();
                                                    let name = op.clean_name();
                                                    if sub.to_lowercase().contains(&q)
                                                        || com.to_lowercase().contains(&q)
                                                        || name.to_lowercase().contains(&q)
                                                        || op.no.to_string().contains(&q)
                                                    {
                                                        return true;
                                                    }
                                                }
                                                t.replies().iter().any(|r| {
                                                    r.clean_com().unwrap_or_default().to_lowercase().contains(&q)
                                                        || r.clean_name().to_lowercase().contains(&q)
                                                        || r.no.to_string().contains(&q)
                                                })
                                            });

                                        if let Some(idx) = next_idx {
                                            state.focused_idx = idx;
                                            if let Some(thread) = index.threads.get(idx)
                                                && let Some(op) = thread.op() {
                                                    let target_id = thread_card_id(op.no);
                                                    return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                        Message::PostBoundsResolved {
                                                            placement,
                                                            is_nav_down: true,
                                                            scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                                        }
                                                    });
                                                }
                                        } else {
                                            return snap_to(Id::new(BOARD_SCROLLABLE_ID), RelativeOffset::END);
                                        }
                                    }
                            }
                            TabKind::Container => {
                                if !state.merged_posts.is_empty() {
                                    let q = state.search_filter.trim().to_lowercase();
                                    let next_idx = ((state.focused_idx + 1)..state.merged_posts.len())
                                        .find(|&i| {
                                            if q.is_empty() {
                                                return true;
                                            }
                                            let item = &state.merged_posts[i];
                                            let sub = item.post.clean_sub().unwrap_or_default();
                                            let com = item.post.clean_com().unwrap_or_default();
                                            let name = item.post.clean_name();
                                            sub.to_lowercase().contains(&q)
                                                || com.to_lowercase().contains(&q)
                                                || name.to_lowercase().contains(&q)
                                                || item.post.no.to_string().contains(&q)
                                        });

                                    if let Some(idx) = next_idx {
                                        state.focused_idx = idx;
                                        let post_no = state.merged_posts[idx].post.no;
                                        let target_id = container_post_card_id(post_no);
                                        return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                            Message::PostBoundsResolved {
                                                placement,
                                                is_nav_down: true,
                                                scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                                            }
                                        });
                                    } else {
                                        return snap_to(Id::new(CONTAINER_SCROLLABLE_ID), RelativeOffset::END);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::NavigatePrev => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { .. } => {
                                if let Some(thread) = &state.thread_data
                                    && !thread.posts.is_empty() && state.focused_idx > 0 {
                                        let prev_idx = (0..state.focused_idx)
                                            .rfind(|&i| is_post_visible(&thread.posts[i], state.view_mode, &state.search_filter));

                                        if let Some(idx) = prev_idx {
                                            state.focused_idx = idx;
                                            let post_no = thread.posts[idx].no;
                                            let target_id = post_card_id(post_no);
                                            return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                Message::PostBoundsResolved {
                                                    placement,
                                                    is_nav_down: false,
                                                    scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                                }
                                            });
                                        } else {
                                            state.scroll_y = 0.0;
                                            return scroll_to(Id::new(THREAD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                        }
                                    } else {
                                        state.scroll_y = 0.0;
                                        return scroll_to(Id::new(THREAD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                    }
                            }
                            TabKind::Board { .. } => {
                                if let Some(index) = &state.board_data
                                    && !index.threads.is_empty() && state.focused_idx > 0 {
                                        let q = state.search_filter.trim().to_lowercase();
                                        let prev_idx = (0..state.focused_idx)
                                            .rfind(|&i| {
                                                if q.is_empty() {
                                                    return true;
                                                }
                                                let t = &index.threads[i];
                                                if let Some(op) = t.op() {
                                                    let sub = op.clean_sub().unwrap_or_default();
                                                    let com = op.clean_com().unwrap_or_default();
                                                    let name = op.clean_name();
                                                    if sub.to_lowercase().contains(&q)
                                                        || com.to_lowercase().contains(&q)
                                                        || name.to_lowercase().contains(&q)
                                                        || op.no.to_string().contains(&q)
                                                    {
                                                        return true;
                                                    }
                                                }
                                                t.replies().iter().any(|r| {
                                                    r.clean_com().unwrap_or_default().to_lowercase().contains(&q)
                                                        || r.clean_name().to_lowercase().contains(&q)
                                                        || r.no.to_string().contains(&q)
                                                })
                                            });

                                        if let Some(idx) = prev_idx {
                                            state.focused_idx = idx;
                                            if let Some(thread) = index.threads.get(idx)
                                                && let Some(op) = thread.op() {
                                                    let target_id = thread_card_id(op.no);
                                                    return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                        Message::PostBoundsResolved {
                                                            placement,
                                                            is_nav_down: false,
                                                            scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                                        }
                                                    });
                                                }
                                        } else {
                                            state.scroll_y = 0.0;
                                            return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                        }
                                    } else {
                                        state.scroll_y = 0.0;
                                        return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                    }
                            }
                            TabKind::Container => {
                                if !state.merged_posts.is_empty() && state.focused_idx > 0 {
                                    let q = state.search_filter.trim().to_lowercase();
                                    let prev_idx = (0..state.focused_idx)
                                        .rfind(|&i| {
                                            if q.is_empty() {
                                                return true;
                                            }
                                            let item = &state.merged_posts[i];
                                            let sub = item.post.clean_sub().unwrap_or_default();
                                            let com = item.post.clean_com().unwrap_or_default();
                                            let name = item.post.clean_name();
                                            sub.to_lowercase().contains(&q)
                                                || com.to_lowercase().contains(&q)
                                                || name.to_lowercase().contains(&q)
                                                || item.post.no.to_string().contains(&q)
                                        });

                                    if let Some(idx) = prev_idx {
                                        state.focused_idx = idx;
                                        let post_no = state.merged_posts[idx].post.no;
                                        let target_id = container_post_card_id(post_no);
                                        return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                            Message::PostBoundsResolved {
                                                placement,
                                                is_nav_down: false,
                                                scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                                            }
                                        });
                                    } else {
                                        state.scroll_y = 0.0;
                                        return scroll_to(Id::new(CONTAINER_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                    }
                                } else {
                                    state.scroll_y = 0.0;
                                    return scroll_to(Id::new(CONTAINER_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::NavigateTop => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.focused_idx = 0;
                    let scroller_id = if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { .. } => Id::new(THREAD_SCROLLABLE_ID),
                            TabKind::Board { .. } => Id::new(BOARD_SCROLLABLE_ID),
                            TabKind::Container => Id::new(CONTAINER_SCROLLABLE_ID),
                            _ => return Task::none(),
                        }
                    } else {
                        return Task::none();
                    };
                    return snap_to(scroller_id, RelativeOffset::START);
                }
            }
            AppCommand::NavigateBottom => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    let scroller_id = if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { .. } => {
                                if let Some(thread) = &state.thread_data {
                                    state.focused_idx = thread.posts.len().saturating_sub(1);
                                }
                                state.unread_count = 0;
                                if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                                    node.unread_count = 0;
                                }
                                Id::new(THREAD_SCROLLABLE_ID)
                            }
                            TabKind::Board { .. } => {
                                if let Some(index) = &state.board_data {
                                    state.focused_idx = index.threads.len().saturating_sub(1);
                                }
                                Id::new(BOARD_SCROLLABLE_ID)
                            }
                            TabKind::Container => {
                                if !state.merged_posts.is_empty() {
                                    state.focused_idx = state.merged_posts.len().saturating_sub(1);
                                }
                                Id::new(CONTAINER_SCROLLABLE_ID)
                            }
                            _ => return Task::none(),
                        }
                    } else {
                        return Task::none();
                    };
                    return snap_to(scroller_id, RelativeOffset::END);
                }
            }
            AppCommand::ScrollSelectedToTop => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { .. } => {
                                if let Some(thread) = &state.thread_data
                                    && let Some(post) = thread.posts.get(state.focused_idx) {
                                        let target_id = post_card_id(post.no);
                                        return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                            Message::ScrollSelectedToTopResolved {
                                                placement,
                                                scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                            }
                                        });
                                    }
                            }
                            TabKind::Board { .. } => {
                                if let Some(index) = &state.board_data
                                    && let Some(thread) = index.threads.get(state.focused_idx)
                                        && let Some(op) = thread.op() {
                                            let target_id = thread_card_id(op.no);
                                            return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                Message::ScrollSelectedToTopResolved {
                                                    placement,
                                                    scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                                }
                                            });
                                        }
                            }
                            TabKind::Container => {
                                if let Some(item) = state.merged_posts.get(state.focused_idx) {
                                    let target_id = container_post_card_id(item.post.no);
                                    return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                        Message::ScrollSelectedToTopResolved {
                                            placement,
                                            scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                                        }
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::ScrollSelectedToBottom => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { .. } => {
                                if let Some(thread) = &state.thread_data
                                    && let Some(post) = thread.posts.get(state.focused_idx) {
                                        let target_id = post_card_id(post.no);
                                        return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                            Message::ScrollSelectedToBottomResolved {
                                                placement,
                                                scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                            }
                                        });
                                    }
                            }
                            TabKind::Board { .. } => {
                                if let Some(index) = &state.board_data
                                    && let Some(thread) = index.threads.get(state.focused_idx)
                                        && let Some(op) = thread.op() {
                                            let target_id = thread_card_id(op.no);
                                            return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                Message::ScrollSelectedToBottomResolved {
                                                    placement,
                                                    scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                                }
                                            });
                                        }
                            }
                            TabKind::Container => {
                                if let Some(item) = state.merged_posts.get(state.focused_idx) {
                                    let target_id = container_post_card_id(item.post.no);
                                    return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                        Message::ScrollSelectedToBottomResolved {
                                            placement,
                                            scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                                        }
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::OpenSelected => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Board { board_code, .. } => {
                                if let Some(index) = &state.board_data
                                    && let Some(thread) = index.threads.get(state.focused_idx)
                                        && let Some(op) = thread.op() {
                                            let thread_no = op.no;
                                            let title = format!("/{}/ - {}", board_code, op.tab_title(36));
                                            let b_code = board_code.clone();
                                            return self.update(Message::Board(BoardMessage::OpenThread {
                                                board_code: b_code,
                                                thread_no,
                                                title,
                                            }));
                                        }
                            }
                            TabKind::Container => {
                                let target = state.merged_posts.get(state.focused_idx).map(|item| (item.board_code.clone(), item.thread_no, item.post.no));
                                if let Some((b_code, t_no, p_no)) = target {
                                    return self.open_cross_thread_tab(b_code, t_no, Some(p_no));
                                }
                            }
                            TabKind::Thread { board_code, thread_no, .. } => {
                                let target = state.thread_data.as_ref()
                                    .and_then(|t| t.posts.get(state.focused_idx))
                                    .map(|p| (p.clone(), *thread_no, board_code.clone()));
                                if let Some((p, t_no, b_code)) = target {
                                    return self.toggle_media_for_post(id, p, t_no, b_code);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::OpenImageExternal => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    let storage_dir = self.settings.storage_directory.clone();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { board_code, thread_no, .. } => {
                                if let Some(thread) = &state.thread_data
                                    && let Some(post) = thread.posts.get(state.focused_idx)
                                        && post.has_file() {
                                            let clean_board = board_code.trim_matches('/').to_lowercase();
                                            let tim = post.tim.unwrap_or(post.no);
                                            let ext = post.ext.as_deref().unwrap_or(".jpg");
                                            let clean_ext = if ext.starts_with('.') { ext.to_string() } else { format!(".{}", ext) };
                                            let filename = format!("{}{}", tim, clean_ext);
                                            let target = crate::model::api::client::thread_archive_dir(&storage_dir, &clean_board, *thread_no).join(&filename);
                                            if target.exists() && crate::model::api::client::is_real_media_file(&target) {
                                                let _ = crate::iced_ui::video::open_native_player(&target.to_string_lossy());
                                            } else {
                                                let b_code = board_code.clone();
                                                let t_no = *thread_no;
                                                let post_cloned = post.clone();
                                                return Task::perform(
                                                    download_thread_post_original(storage_dir, b_code, t_no, post_cloned),
                                                    move |(p_no, result)| {
                                                        if let Ok(p) = &result {
                                                            let _ = crate::iced_ui::video::open_native_player(&p.to_string_lossy());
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
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::OpenFileExplorer => {
                let storage_dir = self.settings.storage_directory.clone();
                let _ = std::fs::create_dir_all(&storage_dir);
                let _ = crate::iced_ui::video::open_native_player(&storage_dir.to_string_lossy());
            }
            AppCommand::ToggleImagesOnly => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    let new_mode = match state.view_mode {
                        ThreadViewMode::ImagesOnly => ThreadViewMode::All,
                        _ => ThreadViewMode::ImagesOnly,
                    };
                    return self.update(Message::Thread(ThreadMessage::ViewModeChanged(new_mode)));
                }
            }
            AppCommand::ToggleGallery => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.view_mode = match state.view_mode {
                        ThreadViewMode::Gallery => ThreadViewMode::All,
                        _ => ThreadViewMode::Gallery,
                    };
                }
            }
            AppCommand::ToggleInlineExpand => {
                if let Some(id) = active_id {
                    let target = if let Some(tab) = self.tab_tree.get_active_tab() {
                        let state = self.tab_states.entry(id).or_default();
                        if let TabKind::Thread { board_code, thread_no, .. } = &tab.kind {
                            state.thread_data.as_ref()
                                .and_then(|t| t.posts.get(state.focused_idx).or_else(|| t.posts.first()))
                                .map(|p| (p.clone(), *thread_no, board_code.clone()))
                        } else if let TabKind::Container = &tab.kind {
                            state.merged_posts.get(state.focused_idx)
                                .map(|item| (item.post.clone(), item.thread_no, item.board_code.clone()))
                        } else if let TabKind::Board { board_code, .. } = &tab.kind {
                            state.board_data.as_ref()
                                .and_then(|index| index.threads.get(state.focused_idx))
                                .and_then(|thread| thread.op())
                                .map(|op| (op.clone(), op.no, board_code.clone()))
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    if let Some((post, thread_no, board_code)) = target {
                        return self.toggle_media_for_post(id, post, thread_no, board_code);
                    }
                }
            }
            AppCommand::ToggleAllInlineExpand => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    let storage_dir = self.settings.storage_directory.clone();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { board_code, thread_no, .. } => {
                                let b_code = board_code.clone();
                                let t_no = *thread_no;
                                if let Some(t) = &state.thread_data {
                                    let all_images: Vec<u64> = t.posts.iter().filter(|p| p.has_file() && !p.is_video()).map(|p| p.no).collect();
                                    let all_already_expanded = !all_images.is_empty() && all_images.iter().all(|no| state.expanded_media.contains(&vec![*no]));
                                    let focused_post_no = t.posts.get(state.focused_idx).or_else(|| t.posts.first()).map(|p| p.no);

                                    if all_already_expanded {
                                        state.expanded_media.clear();
                                        if let Some(p_no) = focused_post_no {
                                            return Task::perform(
                                                async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                                move |_| Message::CheckMediaExpandedBounds(vec![p_no]),
                                            );
                                        }
                                    } else {
                                        let mut to_expand = Vec::new();
                                        let mut tasks = Vec::new();

                                        for p in &t.posts {
                                            if p.has_file() {
                                                if !p.is_video() {
                                                    to_expand.push(vec![p.no]);
                                                }
                                                let s_dir = storage_dir.clone();
                                                let b_code_cloned = b_code.clone();
                                                let post_cloned = p.clone();
                                                tasks.push(Task::perform(
                                                    download_thread_post_original(s_dir, b_code_cloned, t_no, post_cloned),
                                                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                        tab_id: id,
                                                        post_no: p_no,
                                                        result,
                                                    },
                                                ));
                                            }
                                        }

                                        state.expanded_media = to_expand;

                                        if let Some(p_no) = focused_post_no {
                                            tasks.push(Task::perform(
                                                async { tokio::time::sleep(std::time::Duration::from_millis(48)).await; },
                                                move |_| Message::CheckMediaExpandedBounds(vec![p_no]),
                                            ));
                                        }

                                        if !tasks.is_empty() {
                                            return Task::batch(tasks);
                                        }
                                    }
                                }
                            }
                            TabKind::Container => {
                                let all_images: Vec<u64> = state.merged_posts.iter().filter(|i| i.post.has_file() && !i.post.is_video()).map(|i| i.post.no).collect();
                                let all_already_expanded = !all_images.is_empty() && all_images.iter().all(|no| state.expanded_media.contains(&vec![*no]));

                                if all_already_expanded {
                                    state.expanded_media.clear();
                                } else {
                                    let mut to_expand = Vec::new();
                                    let mut tasks = Vec::new();

                                    for item in &state.merged_posts {
                                        if item.post.has_file() && !item.post.is_video() {
                                            to_expand.push(vec![item.post.no]);
                                            let s_dir = storage_dir.clone();
                                            let b_code = item.board_code.clone();
                                            let t_no = item.thread_no;
                                            let post_cloned = item.post.clone();
                                            tasks.push(Task::perform(
                                                download_thread_post_original(s_dir, b_code, t_no, post_cloned),
                                                move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                    tab_id: id,
                                                    post_no: p_no,
                                                    result,
                                                },
                                            ));
                                        }
                                    }

                                    state.expanded_media = to_expand;

                                    if !tasks.is_empty() {
                                        return Task::batch(tasks);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::ExpandImage => {
                return self.update(Message::CommandTriggered(AppCommand::ToggleInlineExpand));
            }
            AppCommand::ToggleVideoPlayback => {
                if let Some(player) = &self.video_player {
                    let _ = player.toggle_pause();
                }
            }
            AppCommand::ToggleVideoMute => {
                if let Some(player) = &self.video_player {
                    let _ = player.toggle_mute();
                }
            }
            AppCommand::RefreshView => {
                return self.manual_refresh_active_tab();
            }
            AppCommand::ToggleAutoUpdate => {
                self.settings.auto_update_threads = !self.settings.auto_update_threads;
                let _ = self.settings.save();
            }
            AppCommand::NextPage => {
                if let Some(active_id) = active_id
                    && let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Board { board_code, page, site } = &tab.kind {
                            let next_page = *page + 1;
                            let b = board_code.clone();
                            let s = site.clone();
                            self.tab_tree.rename_tab(active_id, format!("/{}/ - Page {}", b, next_page));
                            if let Some(node) = self.tab_tree.get_node_mut(active_id) {
                                node.kind = TabKind::Board {
                                    board_code: b.clone(),
                                    page: next_page,
                                    site: s,
                                };
                            }
                            {
                                let state = self.tab_states.entry(active_id).or_default();
                                state.focused_idx = 0;
                                state.scroll_y = 0.0;
                            }
                            self.is_refreshing = true;
                            if let Some(t_id) = self.tab_tree.active_tab_id {
                                let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                let fetch_task = fetch_board(t_id, &b, next_page, self.settings.storage_directory.clone());
                                return Task::batch(vec![scroll_task, fetch_task]);
                            }
                        }
            }
            AppCommand::PrevPage => {
                if let Some(active_id) = active_id
                    && let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Board { board_code, page, site } = &tab.kind
                            && *page > 1 {
                                let prev_page = *page - 1;
                                let b = board_code.clone();
                                let s = site.clone();
                                let title = if prev_page == 1 {
                                    format!("/{}/ - Index", b)
                                } else {
                                    format!("/{}/ - Page {}", b, prev_page)
                                };
                                self.tab_tree.rename_tab(active_id, title);
                                if let Some(node) = self.tab_tree.get_node_mut(active_id) {
                                    node.kind = TabKind::Board {
                                        board_code: b.clone(),
                                        page: prev_page,
                                        site: s,
                                    };
                                }
                                {
                                    let state = self.tab_states.entry(active_id).or_default();
                                    state.focused_idx = 0;
                                    state.scroll_y = 0.0;
                                }
                                self.is_refreshing = true;
                                if let Some(t_id) = self.tab_tree.active_tab_id {
                                    let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                                    let fetch_task = fetch_board(t_id, &b, prev_page, self.settings.storage_directory.clone());
                                    return Task::batch(vec![scroll_task, fetch_task]);
                                }
                            }
            }
            AppCommand::OpenSearch => {
                self.is_search_open = true;
                return focus(Id::new(BOTTOM_SEARCH_INPUT_ID));
            }
            AppCommand::FindNext => {
                return self.navigate_search_match(true);
            }
            AppCommand::FindPrev => {
                return self.navigate_search_match(false);
            }
            AppCommand::RenameActiveTab => {
                if let Some(id) = self.tab_tree.active_tab_id
                    && let Some(node) = self.tab_tree.get_node(id) {
                        self.renaming_tab = Some(id);
                        self.renaming_title = node.title.clone();
                        self.context_menu_tab = None;
                        return focus(Id::new(TAB_RENAME_INPUT_ID));
                    }
            }
            AppCommand::FocusUrlInput => {
                self.sidebar_visible = true;
                return focus(Id::new(SIDEBAR_URL_INPUT_ID));
            }
            AppCommand::FocusFilterInput => {
                self.is_search_open = false;
                return focus(Id::new(crate::iced_ui::components::toolbar::FILTER_POSTS_INPUT_ID));
            }
            AppCommand::OpenSettings => {
                self.is_settings_open = true;
                self.settings_storage_input = self.settings.storage_directory.to_string_lossy().to_string();
                self.settings_status_message = None;
                return Task::none();
            }
            AppCommand::CloseOverlay => {
                if self.is_settings_open {
                    self.is_settings_open = false;
                    self.settings_status_message = None;
                    return Task::none();
                }
                if self.renaming_tab.is_some() {
                    self.renaming_tab = None;
                    self.renaming_title.clear();
                    return Task::none();
                }
                if self.context_menu_tab.is_some() {
                    self.context_menu_tab = None;
                    return Task::none();
                }
                if self.dragged_tab.is_some() {
                    self.dragged_tab = None;
                    self.drop_target = None;
                    return Task::none();
                }
                let was_search_open = self.is_search_open;
                self.is_search_open = false;
                if let Some(player) = &self.video_player {
                    let _ = player.stop();
                }
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.in_page_search_highlight = false;
                    if !was_search_open {
                        state.expanded_media.clear();
                        if state.view_mode != ThreadViewMode::All {
                            state.view_mode = ThreadViewMode::All;
                        }
                    }
                }
            }
            AppCommand::IncreaseFontSize => {
                let cur = self.settings.post_font_scale;
                self.settings.post_font_scale = ((cur + 0.1).min(2.5) * 10.0).round() / 10.0;
                let _ = self.settings.save();
            }
            AppCommand::DecreaseFontSize => {
                let cur = self.settings.post_font_scale;
                self.settings.post_font_scale = ((cur - 0.1).max(0.6) * 10.0).round() / 10.0;
                let _ = self.settings.save();
            }
            AppCommand::ResetFontSize => {
                self.settings.post_font_scale = 1.0;
                let _ = self.settings.save();
            }
            AppCommand::TogglePostNesting => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { .. } => {
                                if let Some(thread) = &state.thread_data
                                    && let Some(post) = thread.posts.get(state.focused_idx) {
                                        let post_no = post.no;
                                        let has_nested = state.nested_quotes.iter().any(|(p, _)| p.first() == Some(&post_no));

                                        if has_nested {
                                            state.nested_quotes.retain(|(p, _)| p.first() != Some(&post_no));
                                            state.expanded_media.retain(|p| p == &vec![post_no] || p.first() != Some(&post_no));
                                            state.comment_contents.retain(|p, _| p == &vec![post_no] || p.first() != Some(&post_no));
                                        } else {
                                            let mut targets = Vec::new();

                                            for reply_no in thread.replies_to(post_no) {
                                                if reply_no != post_no && thread.find_post(reply_no).is_some() && !targets.contains(&reply_no) {
                                                    targets.push(reply_no);
                                                }
                                            }

                                            for target in post.extract_quote_targets() {
                                                if let QuoteTarget::Local(q_no) = target
                                                    && q_no != post_no && thread.find_post(q_no).is_some() && !targets.contains(&q_no) {
                                                        targets.push(q_no);
                                                    }
                                            }

                                            targets.sort_unstable();
                                            for target_no in targets {
                                                state.nested_quotes.push((vec![post_no], target_no));
                                            }
                                            state.ensure_comment_contents();
                                        }
                                    }
                            }
                            TabKind::Container => {
                                if let Some(item) = state.merged_posts.get(state.focused_idx) {
                                    let post_no = item.post.no;
                                    let has_nested = state.nested_quotes.iter().any(|(p, _)| p.first() == Some(&post_no));

                                    if has_nested {
                                        state.nested_quotes.retain(|(p, _)| p.first() != Some(&post_no));
                                        state.expanded_media.retain(|p| p == &vec![post_no] || p.first() != Some(&post_no));
                                        state.comment_contents.retain(|p, _| p == &vec![post_no] || p.first() != Some(&post_no));
                                    } else {
                                        let mut targets = Vec::new();

                                        for other in &state.merged_posts {
                                            for target in other.post.extract_quote_targets() {
                                                if let QuoteTarget::Local(q_no) = target
                                                    && q_no == post_no && other.post.no != post_no && !targets.contains(&other.post.no) {
                                                        targets.push(other.post.no);
                                                    }
                                            }
                                        }

                                        for target in item.post.extract_quote_targets() {
                                            if let QuoteTarget::Local(q_no) = target
                                                && q_no != post_no && !targets.contains(&q_no) {
                                                    targets.push(q_no);
                                                }
                                        }

                                        targets.sort_unstable();
                                        for target_no in targets {
                                            state.nested_quotes.push((vec![post_no], target_no));
                                        }
                                        state.ensure_comment_contents();
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::ScrollViewUp => {
                return self.scroll_active_view(-80.0);
            }
            AppCommand::ScrollViewDown => {
                return self.scroll_active_view(80.0);
            }
            AppCommand::ScrollViewPageUp => {
                let page_delta = if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    -(state.viewport_height * 0.85).max(200.0)
                } else {
                    -500.0
                };
                return self.scroll_active_view(page_delta);
            }
            AppCommand::ScrollViewPageDown => {
                let page_delta = if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    (state.viewport_height * 0.85).max(200.0)
                } else {
                    500.0
                };
                return self.scroll_active_view(page_delta);
            }
        }
        Task::none()
    }

    fn navigate_search_match(&mut self, is_forward: bool) -> Task<Message> {
        let active_id = match self.tab_tree.active_tab_id {
            Some(id) => id,
            None => return Task::none(),
        };
        let state = self.tab_states.entry(active_id).or_default();
        let matches = state.matching_visible_post_indices();
        if matches.is_empty() {
            return Task::none();
        }

        let curr_focused = state.focused_idx;
        let target_idx = if is_forward {
            matches.iter().copied().find(|&i| i > curr_focused).unwrap_or(matches[0])
        } else {
            matches.iter().copied().rfind(|&i| i < curr_focused).unwrap_or(*matches.last().unwrap())
        };

        state.focused_idx = target_idx;

        if let Some(tab) = self.tab_tree.get_active_tab() {
            match &tab.kind {
                TabKind::Thread { .. } => {
                    if let Some(thread) = &state.thread_data
                        && let Some(p) = thread.posts.get(target_idx) {
                            let target_id = post_card_id(p.no);
                            return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                                Message::PostBoundsResolved {
                                    placement,
                                    is_nav_down: is_forward,
                                    scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                }
                            });
                        }
                }
                TabKind::Container => {
                    if let Some(item) = state.merged_posts.get(target_idx) {
                        let target_id = container_post_card_id(item.post.no);
                        return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                            Message::PostBoundsResolved {
                                placement,
                                is_nav_down: is_forward,
                                scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                            }
                        });
                    }
                }
                TabKind::Board { .. } => {
                    if let Some(index) = &state.board_data
                        && let Some(thread) = index.threads.get(target_idx)
                            && let Some(op) = thread.op() {
                                let target_id = thread_card_id(op.no);
                                return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                                    Message::PostBoundsResolved {
                                        placement,
                                        is_nav_down: is_forward,
                                        scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                    }
                                });
                            }
                }
                _ => {}
            }
        }
        Task::none()
    }

    fn scroll_active_view(&mut self, delta: f32) -> Task<Message> {
        let active_id = match self.tab_tree.active_tab_id {
            Some(id) => id,
            None => return Task::none(),
        };
        let scroller_id = if let Some(tab) = self.tab_tree.get_active_tab() {
            match &tab.kind {
                TabKind::Thread { .. } => Id::new(THREAD_SCROLLABLE_ID),
                TabKind::Board { .. } => Id::new(BOARD_SCROLLABLE_ID),
                TabKind::Container => Id::new(CONTAINER_SCROLLABLE_ID),
                _ => return Task::none(),
            }
        } else {
            return Task::none();
        };

        let state = self.tab_states.entry(active_id).or_default();
        state.scroll_y = (state.scroll_y + delta).max(0.0);
        scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta })
    }

    /// Switches the active view to display the currently selected tab's content.
    /// Perfectly preserves all scroll, focus, view mode, search queries, and expanded media without reloading.
    fn switch_to_active_tab(&mut self) -> Task<Message> {
        let storage_dir = self.settings.storage_directory.clone();
        if let Some(tab) = self.tab_tree.get_active_tab() {
            let tab_id = tab.id;
            let state = self.tab_states.entry(tab_id).or_default();

            match &tab.kind {
                TabKind::Board { board_code, page, .. } => {
                    if state.board_data.is_some() {
                        self.is_refreshing = false;
                        return Task::none();
                    }
                    if let Some(cached_text) = load_cached_file(&storage_dir, board_code, &format!("index_page_{}.json", page))
                        && let Ok(index) = parse_index_page(&cached_text) {
                            state.board_data = Some(index);
                            state.ensure_comment_contents();
                            self.is_refreshing = false;
                            return Task::none();
                        }
                    self.is_refreshing = true;
                    return fetch_board(tab_id, board_code, *page, storage_dir);
                }
                TabKind::Thread { board_code, thread_no, .. } => {
                    if state.thread_data.is_some() {
                        self.is_refreshing = false;
                        return Task::none();
                    }
                    if let Some(cached_text) = load_thread_archive(&storage_dir, board_code, *thread_no)
                        && let Ok(thread) = parse_thread(&cached_text) {
                            state.thread_data = Some(thread);
                            state.ensure_comment_contents();
                            self.is_refreshing = false;
                            return Task::none();
                        }
                    self.is_refreshing = true;
                    return fetch_thread(tab_id, board_code, *thread_no, storage_dir);
                }
                TabKind::Container => {
                    if !state.merged_posts.is_empty() {
                        self.is_refreshing = false;
                        return Task::none();
                    }
                    self.is_refreshing = true;
                    return fetch_container(tab_id, &self.tab_tree, tab.id, storage_dir);
                }
                _ => {
                    self.is_refreshing = false;
                }
            }
        }
        Task::none()
    }

    fn open_cross_thread_tab(&mut self, board_code: String, thread_no: u64, post_no: Option<u64>) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let target_post = post_no.unwrap_or(thread_no);

        // Check if thread tab already exists
        let existing = self.tab_tree.nodes.iter().find_map(|(tid, node)| match &node.kind {
            TabKind::Thread { board_code: b, thread_no: t, .. } if b == &clean_board && *t == thread_no => Some(*tid),
            _ => None,
        });

        if let Some(existing_tab_id) = existing {
            self.tab_tree.select_tab(existing_tab_id);
            let state = self.tab_states.entry(existing_tab_id).or_default();
            if let Some(thread) = &state.thread_data {
                if let Some(idx) = thread.posts.iter().position(|p| p.no == target_post) {
                    state.focused_idx = idx;
                    let target_id = post_card_id(target_post);
                    return iced::advanced::widget::operate(find_bounds(target_id))
                        .map(|placement| Message::PostBoundsResolved {
                            placement,
                            is_nav_down: false,
                            scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                        });
                }
            } else {
                state.pending_target_post = Some(target_post);
            }
            return self.switch_to_active_tab();
        }

        // Open thread view of other thread as SIBLING tab in tree (same parent as current tab)
        let sibling_parent_id = self.tab_tree.get_active_tab().and_then(|t| t.parent_id);
        let title = format!("/{}/ - #{}", clean_board, thread_no);
        let tab_id = self.tab_tree.add_tab(
            sibling_parent_id,
            title,
            TabKind::thread(clean_board.clone(), thread_no, "".to_string(), "4chan".to_string()),
        );

        let state = self.tab_states.entry(tab_id).or_default();
        state.pending_target_post = Some(target_post);

        self.tab_tree.select_tab(tab_id);
        self.is_refreshing = true;
        fetch_thread(tab_id, &clean_board, thread_no, self.settings.storage_directory.clone())
    }

    fn open_cross_board_tab(&mut self, board_code: String) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let existing = self.tab_tree.nodes.iter().find_map(|(tid, node)| match &node.kind {
            TabKind::Board { board_code: b, .. } if b == &clean_board => Some(*tid),
            _ => None,
        });

        if let Some(existing_tab_id) = existing {
            self.tab_tree.select_tab(existing_tab_id);
            return self.switch_to_active_tab();
        }

        let sibling_parent_id = self.tab_tree.get_active_tab().and_then(|t| t.parent_id);
        let tab_id = self.tab_tree.add_tab(
            sibling_parent_id,
            format!("/{}/ - Board", clean_board),
            TabKind::board(clean_board.clone(), "4chan".to_string()),
        );
        self.tab_tree.select_tab(tab_id);
        self.is_refreshing = true;
        fetch_board(tab_id, &clean_board, 1, self.settings.storage_directory.clone())
    }

    /// Triggers an explicit manual refresh from the network for the active tab.
    fn manual_refresh_active_tab(&mut self) -> Task<Message> {
        let storage_dir = self.settings.storage_directory.clone();
        if let Some(tab) = self.tab_tree.get_active_tab() {
            let tab_id = tab.id;
            match &tab.kind {
                TabKind::Board { board_code, page, .. } => {
                    self.is_refreshing = true;
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.scroll_y = 0.0;
                    state.focused_idx = 0;
                    let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 });
                    let fetch_task = fetch_board(tab_id, board_code, *page, storage_dir);
                    return Task::batch(vec![scroll_task, fetch_task]);
                }
                TabKind::Thread { board_code, thread_no, .. } => {
                    self.is_refreshing = true;
                    return fetch_thread(tab_id, board_code, *thread_no, storage_dir);
                }
                TabKind::Container => {
                    self.is_refreshing = true;
                    return fetch_container(tab_id, &self.tab_tree, tab.id, storage_dir);
                }
                _ => {}
            }
        }
        Task::none()
    }
}
