use iced::widget::operation::focus;
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::tasks::{fetch_archive_threads, fetch_board, fetch_catalog, fetch_thread};
use crate::gui::app::IcedApp;
use crate::gui::components::sidebar::{DropPosition, SidebarMessage, TAB_RENAME_INPUT_ID};
use crate::model::api::endpoint::{parse_target_url, ParsedTarget};
use crate::model::tab::TabKind;

impl IcedApp {
    pub(crate) fn handle_sidebar_message(&mut self, msg: SidebarMessage) -> Task<Message> {
        match msg {
            SidebarMessage::TabSelected(tab_id) => {
                self.tab_tree.select_tab(tab_id);
                self.switch_to_active_tab()
            }
            SidebarMessage::UrlInputChanged(val) => {
                self.sidebar_url_input = val;
                Task::none()
            }
            SidebarMessage::UrlSubmitted => {
                let unfocus_task = iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::unfocus(),
                );
                let target_opt = parse_target_url(&self.sidebar_url_input);
                if let Some(target) = target_opt {
                    self.sidebar_url_input.clear();
                    let parent_id = self.tab_tree.active_tab_id;
                    let nav_or_fetch_task = match target {
                        ParsedTarget::Board { board_code } => {
                            let (tab_id, was_existing) =
                                self.tab_tree.open_or_select_board(parent_id, &board_code, "4chan");
                            if was_existing {
                                if let Some(pid) = parent_id
                                    && pid != tab_id
                                    && !self.tab_tree.nodes.contains_key(&pid)
                                {
                                    self.tab_states_reset_for_replaced_tab(pid);
                                }
                                self.trigger_tab_blink(tab_id);
                                self.switch_to_active_tab()
                            } else {
                                self.tab_states_reset_for_replaced_tab(tab_id);
                                self.is_refreshing = true;
                                let fetch_dir = self.fetch_storage_dir_for_tab(tab_id);
                                fetch_board(tab_id, &board_code, 1, fetch_dir)
                            }
                        }
                        ParsedTarget::Catalog { board_code } => {
                            let (tab_id, was_existing) =
                                self.tab_tree.open_or_select_catalog(parent_id, &board_code, "4chan");
                            if was_existing {
                                if let Some(pid) = parent_id
                                    && pid != tab_id
                                    && !self.tab_tree.nodes.contains_key(&pid)
                                {
                                    self.tab_states_reset_for_replaced_tab(pid);
                                }
                                self.trigger_tab_blink(tab_id);
                                self.switch_to_active_tab()
                            } else {
                                self.tab_states_reset_for_replaced_tab(tab_id);
                                self.is_refreshing = true;
                                let fetch_dir = self.fetch_storage_dir_for_tab(tab_id);
                                fetch_catalog(tab_id, &board_code, fetch_dir)
                            }
                        }
                        ParsedTarget::Thread { board_code, thread_no } => {
                            let (tab_id, was_existing) = self.tab_tree.open_or_select_thread(
                                parent_id,
                                &board_code,
                                thread_no,
                                format!("/{}/ - #{}", board_code, thread_no),
                                "4chan",
                                true,
                            );
                            if was_existing {
                                if let Some(pid) = parent_id
                                    && pid != tab_id
                                    && !self.tab_tree.nodes.contains_key(&pid)
                                {
                                    self.tab_states_reset_for_replaced_tab(pid);
                                }
                                self.trigger_tab_blink(tab_id);
                                self.switch_to_active_tab()
                            } else {
                                self.tab_states_reset_for_replaced_tab(tab_id);
                                self.is_refreshing = true;
                                let fetch_dir = self.fetch_storage_dir_for_tab(tab_id);
                                fetch_thread(tab_id, &board_code, thread_no, fetch_dir)
                            }
                        }
                        ParsedTarget::Archive { board_code } => {
                            let clean = board_code.as_deref().map(|b| b.trim_matches('/').to_lowercase());
                            let (tab_id, was_existing) =
                                self.tab_tree.open_or_select_archive(parent_id, clean.as_deref());
                            if was_existing {
                                if let Some(pid) = parent_id
                                    && pid != tab_id
                                    && !self.tab_tree.nodes.contains_key(&pid)
                                {
                                    self.tab_states_reset_for_replaced_tab(pid);
                                }
                                self.trigger_tab_blink(tab_id);
                                self.switch_to_active_tab()
                            } else {
                                self.tab_states_reset_for_replaced_tab(tab_id);
                                self.is_refreshing = true;
                                fetch_archive_threads(tab_id, clean, self.settings.storage_directory.clone())
                            }
                        }
                    };
                    return Task::batch([nav_or_fetch_task, unfocus_task]);
                }
                unfocus_task
            }
            SidebarMessage::OpenArchives => {
                self.update(Message::OpenArchive { board_code: None })
            }
            SidebarMessage::OpenSettings => self.open_settings(),
            SidebarMessage::ToggleHistory => {
                self.is_history_open = !self.is_history_open;
                Task::none()
            }
            SidebarMessage::NewPrivateTab(parent_opt) => {
                self.context_menu_tab = None;
                let parent_id = parent_opt.or(self.tab_tree.active_tab_id);
                let tab_id = self.tab_tree.add_private_tab(
                    parent_id,
                    "New Tab".to_string(),
                    TabKind::Blank,
                );
                self.tab_tree.select_tab(tab_id);
                self.sidebar_visible = true;
                self.sync_and_save_session();
                focus(Id::new(crate::gui::components::sidebar::SIDEBAR_URL_INPUT_ID))
            }
            SidebarMessage::NewPrivateWindow => {
                self.context_menu_tab = None;
                self.handle_command(crate::model::command::AppCommand::NewPrivateWindow)
            }
            SidebarMessage::ReopenClosedTab(index) => {
                let entry_opt = if self.is_active_context_private() {
                    self.tab_tree.remove_private_closed_tab_at(index)
                } else {
                    self.tab_tree.remove_closed_tab_at(index)
                };
                if let Some(entry) = entry_opt {
                    return self.restore_closed_tab_entry(entry);
                }
                Task::none()
            }
            SidebarMessage::DeleteClosedTab(index) => {
                let removed = if self.is_active_context_private() {
                    self.tab_tree.remove_private_closed_tab_at(index).is_some()
                } else {
                    self.tab_tree.remove_closed_tab_at(index).is_some()
                };
                if removed {
                    self.prune_closed_tab_sessions();
                    self.sync_and_save_session();
                }
                Task::none()
            }
            SidebarMessage::ClearClosedTabs => {
                if self.is_active_context_private() {
                    self.tab_tree.clear_private_closed_tabs();
                } else {
                    self.tab_tree.clear_closed_tabs();
                }
                self.prune_closed_tab_sessions();
                self.sync_and_save_session();
                Task::none()
            }
            SidebarMessage::ReopenClosedWindow(index) => {
                let entry_opt = if self.is_active_context_private() {
                    self.tab_tree.remove_private_closed_window_at(index)
                } else {
                    self.tab_tree.remove_closed_window_at(index)
                };
                if let Some(entry) = entry_opt {
                    return self.restore_closed_window_entry(entry);
                }
                Task::none()
            }
            SidebarMessage::DeleteClosedWindow(index) => {
                let removed = if self.is_active_context_private() {
                    self.tab_tree.remove_private_closed_window_at(index).is_some()
                } else {
                    self.tab_tree.remove_closed_window_at(index).is_some()
                };
                if removed {
                    self.prune_closed_tab_sessions();
                    self.sync_and_save_session();
                }
                Task::none()
            }
            SidebarMessage::ClearClosedWindows => {
                if self.is_active_context_private() {
                    self.tab_tree.clear_private_closed_windows();
                } else {
                    self.tab_tree.clear_closed_windows();
                }
                self.prune_closed_tab_sessions();
                self.sync_and_save_session();
                Task::none()
            }
            SidebarMessage::ClearAllHistory => {
                if self.is_active_context_private() {
                    self.tab_tree.clear_all_private_closed_history();
                } else {
                    self.tab_tree.clear_all_closed_history();
                }
                self.prune_closed_tab_sessions();
                self.sync_and_save_session();
                Task::none()
            }
            SidebarMessage::MoveTabToNewWindow(id) => {
                self.context_menu_tab = None;
                self.pending_drag_tab = None;
                self.pending_drag_origin = None;
                self.dragged_tab = None;
                self.dragged_source_window = None;
                self.drop_target = None;
                self.drop_target_window = None;
                self.drag_outside_sidebar = false;
                self.move_tab_subtree_to_new_window(id)
            }
            SidebarMessage::TabPressed(id) => {
                self.pending_drag_tab = Some(id);
                self.pending_drag_origin = None;
                self.dragged_tab = None;
                self.dragged_source_window = self.window_owning_tab(id).or(self.main_window_id);
                self.drop_target = None;
                self.drop_target_window = None;
                self.drag_outside_sidebar = false;
                Task::none()
            }
            SidebarMessage::DragStarted(id) => {
                self.pending_drag_tab = None;
                self.pending_drag_origin = None;
                self.dragged_tab = Some(id);
                self.dragged_source_window = self.window_owning_tab(id).or(self.main_window_id);
                self.drop_target = None;
                self.drop_target_window = None;
                self.drag_outside_sidebar = false;
                self.query_all_app_window_positions()
            }
            SidebarMessage::DragOver(target) => {
                if let Some(dragged_id) = self.dragged_tab
                    && (target.position == DropPosition::RootEnd || dragged_id != target.target_id)
                {
                    self.drop_target = Some(target);
                    self.drop_target_window = self.main_window_id;
                    self.drag_outside_sidebar = false;
                }
                Task::none()
            }
            SidebarMessage::DragLeave => {
                self.drop_target = None;
                Task::none()
            }
            SidebarMessage::Drop => {
                let pending_opt = self.pending_drag_tab.take();
                self.pending_drag_origin = None;
                let dragged_opt = self.dragged_tab.take();
                let dragged_src_win = self.dragged_source_window.take();
                let drop_target_opt = self.drop_target.take();
                let drop_target_win = self.drop_target_window.take();
                let outside_sidebar = std::mem::replace(&mut self.drag_outside_sidebar, false);

                if let Some(pending_id) = pending_opt
                    && dragged_opt.is_none()
                {
                    if let Some(src_win) = dragged_src_win
                        && self.is_app_window(src_win)
                        && self.main_window_id != Some(src_win)
                    {
                        self.focus_app_window(src_win);
                    }
                    return self.update(Message::Sidebar(SidebarMessage::TabSelected(pending_id)));
                }

                let Some(dragged_id) = dragged_opt else {
                    return Task::none();
                };

                if let Some(drop_target) = drop_target_opt {
                    let target_win_id = if drop_target.position == DropPosition::RootEnd {
                        drop_target_win
                    } else {
                        self.window_owning_tab(drop_target.target_id)
                            .or(drop_target_win)
                    };
                    if let Some(target_win) = target_win_id
                        && self.is_app_window(target_win)
                        && self.main_window_id != Some(target_win)
                    {
                        self.focus_app_window(target_win);
                    }

                    if self.tab_tree.nodes.contains_key(&dragged_id) {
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
                        self.invalidate_all_container_caches();
                        self.sync_and_save_session();
                        return Task::none();
                    }

                    // Cross-window drop: extract subtree from source window and splice into self.tab_tree
                    let source_win_id = self
                        .app_windows
                        .iter()
                        .find_map(|(&wid, w)| w.tab_tree.nodes.contains_key(&dragged_id).then_some(wid));
                    if let Some(src_wid) = source_win_id
                        && let Some(src_win) = self.app_windows.get_mut(&src_wid)
                        && let Some(subtree) = src_win.tab_tree.extract_subtree(dragged_id)
                    {
                        let src_empty = src_win.tab_tree.nodes.is_empty();
                        self.tab_tree.insert_subtree(subtree, None, None);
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
                        self.tab_tree.select_tab(dragged_id);
                        let mut tasks = Vec::new();
                        if src_empty {
                            self.app_windows.remove(&src_wid);
                            self.app_window_order.retain(|&w| w != src_wid);
                            self.cleanup_private_history_if_last_private_window_closed();
                            tasks.push(iced::window::close(src_wid));
                        }
                        self.invalidate_all_container_caches();
                        self.sync_and_save_session();
                        tasks.push(self.switch_to_active_tab());
                        return Task::batch(tasks);
                    }
                    return Task::none();
                }

                if outside_sidebar {
                    return self.move_tab_subtree_to_new_window(dragged_id);
                }

                Task::none()
            }
            SidebarMessage::CancelDrag => {
                self.pending_drag_tab = None;
                self.pending_drag_origin = None;
                self.dragged_tab = None;
                self.dragged_source_window = None;
                self.drop_target = None;
                self.drop_target_window = None;
                self.drag_outside_sidebar = false;
                Task::none()
            }
            SidebarMessage::MoveTabUp(id) => {
                self.context_menu_tab = None;
                self.tab_tree.move_up(id);
                self.sync_and_save_session();
                Task::none()
            }
            SidebarMessage::MoveTabDown(id) => {
                self.context_menu_tab = None;
                self.tab_tree.move_down(id);
                self.sync_and_save_session();
                Task::none()
            }
            SidebarMessage::IncreaseIndent(id) => {
                self.context_menu_tab = None;
                self.tab_tree.increase_indent(id);
                self.invalidate_all_container_caches();
                self.sync_and_save_session();
                Task::none()
            }
            SidebarMessage::DecreaseIndent(id) => {
                self.context_menu_tab = None;
                self.tab_tree.decrease_indent(id);
                self.invalidate_all_container_caches();
                self.sync_and_save_session();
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
                    self.dragged_source_window = None;
                    self.drop_target = None;
                    self.drop_target_window = None;
                    self.drag_outside_sidebar = false;
                }
                let prev_active = self.tab_tree.active_tab_id;
                self.remove_tab_and_sessions(id);
                if self.tab_tree.nodes.is_empty() && !self.app_windows.is_empty() {
                    return self.close_current_window_if_empty();
                }
                self.sync_and_save_session();
                if self.tab_tree.active_tab_id != prev_active
                    && self.tab_tree.active_tab_id.is_some()
                {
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
                        self.sync_and_save_session();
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
        }
    }

    pub(crate) fn tab_states_reset_for_replaced_tab(&mut self, tab_id: crate::model::tab::TabId) {
        self.tab_states.remove(&tab_id);
    }

    pub(crate) fn invalidate_all_container_caches(&mut self) {
        for state in self.tab_states.values_mut() {
            state.merged_container_thread_ids.clear();
        }
    }

    pub(crate) fn close_current_window_if_empty(&mut self) -> Task<Message> {
        if !self.tab_tree.nodes.is_empty() || self.app_windows.is_empty() {
            return Task::none();
        }
        let closing_id = self.main_window_id;
        let next_win_id = self
            .app_window_order
            .iter()
            .copied()
            .find(|wid| Some(*wid) != closing_id && self.app_windows.contains_key(wid))
            .or_else(|| self.app_windows.keys().next().copied());

        if let Some(next_id) = next_win_id {
            self.focus_app_window(next_id);
            if let Some(cid) = closing_id {
                self.app_windows.remove(&cid);
                self.app_window_order.retain(|&w| w != cid);
                self.cleanup_private_history_if_last_private_window_closed();
                self.sync_and_save_session();
                return iced::window::close(cid);
            }
        }
        Task::none()
    }

    pub(crate) fn move_tab_subtree_to_new_window(
        &mut self,
        id: crate::model::tab::TabId,
    ) -> Task<Message> {
        if !self.can_move_tab_to_new_window_any_window(id) {
            return Task::none();
        }

        let mut src_is_private_win = false;
        let subtree_opt = if self.tab_tree.nodes.contains_key(&id) {
            src_is_private_win = self.tab_tree.is_private_window;
            self.tab_tree.extract_subtree(id)
        } else {
            let src_wid = self
                .app_windows
                .iter()
                .find_map(|(&wid, w)| w.tab_tree.nodes.contains_key(&id).then_some(wid));
            src_wid
                .and_then(|wid| self.app_windows.get_mut(&wid))
                .and_then(|w| {
                    src_is_private_win = w.tab_tree.is_private_window;
                    w.tab_tree.extract_subtree(id)
                })
        };

        let Some(subtree) = subtree_opt else {
            return Task::none();
        };

        let make_private_win = src_is_private_win || subtree.is_private();
        self.invalidate_all_container_caches();
        let next_id = self.max_next_tab_id();
        let mut new_tree = if make_private_win {
            crate::model::tab::TabTree::new_private_window()
        } else {
            crate::model::tab::TabTree::new()
        };
        new_tree.bump_next_id(next_id);
        new_tree.insert_subtree(subtree, None, None);
        new_tree.select_tab(id);

        let w = self.window_width;
        let h = self.window_height;
        let sidebar_vis = self.sidebar_visible;
        let (_win_id, open_task) = self.spawn_new_window_with_tree(new_tree, w, h, sidebar_vis);
        let switch_task = self.switch_to_active_tab();
        Task::batch([open_task, switch_task])
    }

    pub(crate) fn restore_closed_tab_entry(
        &mut self,
        entry: crate::model::tab::ClosedTabEntry,
    ) -> Task<Message> {
        for node in &entry.subtree.nodes {
            if let Some(session) = self.closed_tab_sessions.remove(&node.id) {
                self.tab_states.insert(node.id, session);
            }
        }
        let _restored_root = self.tab_tree.restore_closed_tab_entry(entry);
        self.invalidate_all_container_caches();
        self.sync_and_save_session();
        self.switch_to_active_tab()
    }

    pub(crate) fn restore_closed_window_entry(
        &mut self,
        entry: crate::model::tab::ClosedWindowEntry,
    ) -> Task<Message> {
        let w = (entry.window.width as f32).max(480.0);
        let h = (entry.window.height as f32).max(360.0);
        let sidebar_vis = entry.window.sidebar_visible;
        for (&id, node) in &entry.window.nodes {
            if let Some(session) = self.closed_tab_sessions.remove(&id) {
                self.tab_states.insert(id, session);
            } else if node.unread_count > 0 || node.unread_you_count > 0 || node.is_dead {
                self.tab_states.insert(
                    id,
                    crate::gui::app::TabSession {
                        unread_count: node.unread_count,
                        unread_you_count: node.unread_you_count,
                        is_dead: node.is_dead,
                        viewport_width: (w - 250.0).max(400.0),
                        viewport_height: (h - 80.0).max(300.0),
                        ..Default::default()
                    },
                );
            }
        }
        let next_id = self.max_next_tab_id();
        let tree = crate::model::tab::TabTree::from_window_snapshot(entry.window, next_id);
        let (_win_id, open_task) = self.spawn_new_window_with_tree(tree, w, h, sidebar_vis);
        let switch_task = self.switch_to_active_tab();
        Task::batch([open_task, switch_task])
    }
}
