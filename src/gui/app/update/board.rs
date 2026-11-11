use iced::widget::operation::scrollable::{scroll_by, scroll_to, AbsoluteOffset};
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::tasks::fetch_board;
use crate::gui::app::IcedApp;
use crate::gui::components::board_view::{BoardMessage, BOARD_SCROLLABLE_ID};
use crate::model::tab::TabKind;

impl IcedApp {
    pub(crate) fn handle_board_message(&mut self, msg: BoardMessage) -> Task<Message> {
        match msg {
            BoardMessage::OpenThread { board_code, thread_no, title } => {
                if self.current_modifiers.control() {
                    self.open_child_thread_tab_in_background(board_code, thread_no, title)
                } else {
                    self.open_child_thread_tab(board_code, thread_no, title)
                }
            }
            BoardMessage::OpenThreadBackground { board_code, thread_no, title } => {
                self.open_child_thread_tab_in_background(board_code, thread_no, title)
            }
            BoardMessage::OpenCatalog(board_code) => {
                self.update(Message::OpenCatalog { board_code })
            }
            BoardMessage::OpenArchive(board_code) => {
                self.update(Message::OpenArchive { board_code: Some(board_code) })
            }
            BoardMessage::FilterChanged(q) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_states.entry(id).or_default().search_filter = q;
                }
                Task::none()
            }
            BoardMessage::ThreadFocused(idx) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.focused_idx = idx;
                    state.ensure_comment_content_at(idx);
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
                                } else { t.replies().iter().find(|r| r.no == post_no).map(|reply| (reply.clone(), t.op().map(|o| o.no).unwrap_or(post_no), board_code.clone())) }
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
            BoardMessage::CommentAction { path, post_no, action } => {
                match action {
                    iced::widget::text_editor::Action::Click(_, kind) => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            if let Some(top_no) = path.first()
                                && let Some(index) = &state.board_data
                                && let Some(idx) = index.threads.iter().position(|t| t.op().map(|op| op.no == *top_no).unwrap_or(false)) {
                                    state.focused_idx = idx;
                                }
                            let clean_fallback = state.board_data.as_ref().and_then(|index| {
                                index.threads.iter().find_map(|t| {
                                    t.posts.iter().find(|p| p.no == post_no).and_then(|p| p.clean_com())
                                })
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
                            Id::new(BOARD_SCROLLABLE_ID),
                            AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                    }
                    iced::widget::text_editor::Action::Edit(_) => {}
                    action => {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            let clean_fallback = state.board_data.as_ref().and_then(|index| {
                                index.threads.iter().find_map(|t| {
                                    t.posts.iter().find(|p| p.no == post_no).and_then(|p| p.clean_com())
                                })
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
            BoardMessage::Scrolled(viewport) => {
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
                            state.scroll_y = 0.0;
                            self.ensure_focused_item_visible(active_id);
                            self.is_refreshing = true;
                            let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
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
                                state.scroll_y = 0.0;
                                self.ensure_focused_item_visible(active_id);
                                self.is_refreshing = true;
                                let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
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
