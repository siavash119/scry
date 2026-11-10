use iced::widget::operation::focus;
use iced::widget::Id;
use iced::Task;

use crate::iced_ui::app::message::Message;
use crate::iced_ui::app::tasks::{fetch_archive_threads, fetch_board, fetch_catalog, fetch_thread};
use crate::iced_ui::app::IcedApp;
use crate::iced_ui::components::sidebar::{DropPosition, SidebarMessage, TAB_RENAME_INPUT_ID};
use crate::model::api::client::list_archived_threads;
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
                        ParsedTarget::Catalog { board_code } => {
                            let tab_id = self.tab_tree.add_tab(
                                parent_id,
                                format!("/{}/ - Catalog", board_code),
                                TabKind::Catalog {
                                    board_code: board_code.clone(),
                                    site: "4chan".to_string(),
                                },
                            );
                            self.tab_tree.select_tab(tab_id);
                            self.is_refreshing = true;
                            return fetch_catalog(tab_id, &board_code, self.settings.storage_directory.clone());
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
                        ParsedTarget::Archive { board_code } => {
                            let clean = board_code.as_deref().map(|b| b.trim_matches('/').to_lowercase());
                            let title = if let Some(ref b) = clean {
                                format!("/{}/ - Archive", b)
                            } else {
                                "Local Archive".to_string()
                            };
                            let tab_id = self.tab_tree.add_tab(
                                parent_id,
                                title,
                                TabKind::Archive { board_code: clean.clone() },
                            );
                            self.tab_tree.select_tab(tab_id);
                            self.is_refreshing = true;
                            return fetch_archive_threads(tab_id, clean, self.settings.storage_directory.clone());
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
        }
    }
}
