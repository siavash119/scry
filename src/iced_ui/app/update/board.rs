use iced::widget::operation::{scroll_by, scroll_to, AbsoluteOffset};
use iced::widget::Id;
use iced::Task;

use crate::iced_ui::app::message::Message;
use crate::iced_ui::app::tasks::{fetch_board, fetch_thread};
use crate::iced_ui::app::IcedApp;
use crate::iced_ui::components::board_view::{BoardMessage, BOARD_SCROLLABLE_ID};
use crate::model::tab::TabKind;

impl IcedApp {
    pub(crate) fn handle_board_message(&mut self, msg: BoardMessage) -> Task<Message> {
        match msg {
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
        }
    }
}
