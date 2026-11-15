use iced::widget::operation::scrollable::{scroll_by, scroll_to, AbsoluteOffset};
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::tasks::fetch_board;
use crate::gui::app::IcedApp;
use crate::gui::components::board_view::{BoardMessage, BOARD_SCROLLABLE_ID};
use crate::model::tab::{ChanRoute, TabKind};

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
                    state.focused_nested_path = None;
                    state.ensure_comment_content_at(idx);
                }
                Task::none()
            }
            BoardMessage::ReplyFocused { thread_idx, path } => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.focused_idx = thread_idx;
                    if let Some(&reply_no) = path.last() {
                        state.ensure_comment_content_for_post_no(reply_no);
                    }
                    state.focused_nested_path = Some(path);
                }
                Task::none()
            }
            BoardMessage::ToggleExpandMedia(post_no) => {
                if let Some(id) = self.tab_tree.active_tab_id
                    && let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone())
                {
                    return self.toggle_media_at_path(id, &tab_kind, vec![post_no], false);
                }
                Task::none()
            }
            BoardMessage::ToggleExpandComment(post_no) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.toggle_comment_expansion(post_no);
                    state.ensure_comment_content_for_post_no(post_no);
                }
                Task::none()
            }
            BoardMessage::CommentAction { path, post_no, action } => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let active_kind = self.tab_tree.get_active_tab().map(|t| t.kind.clone());
                    let outcome = {
                        let state = self.tab_states.entry(id).or_default();
                        state.apply_comment_action(active_kind.as_ref(), path, post_no, action)
                    };
                    match outcome {
                        crate::gui::app::state::CommentInteractionOutcome::QuoteClicked(
                            crate::model::api::post::QuoteTarget::Url(url),
                        ) => {
                            if self.plugin_ctx.is_some() {
                                self.pending_outcome
                                    .cross_url_actions
                                    .push(bough_iced::CrossUrlRequest {
                                        source_tab: Some(id),
                                        url,
                                        mode: bough_iced::CrossUrlMode::OpenChild,
                                    });
                            } else {
                                let _ = crate::gui::video::open_native_player(&url);
                            }
                        }
                        crate::gui::app::state::CommentInteractionOutcome::ScrollDelta(delta) => {
                            return scroll_by(
                                Id::new(BOARD_SCROLLABLE_ID),
                                AbsoluteOffset { x: 0.0, y: delta },
                                iced::widget::operation::Animation::Instant,
                            );
                        }
                        _ => {}
                    }
                }
                Task::none()
            }
            BoardMessage::Scrolled(viewport) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let active_kind = self.tab_tree.get_active_tab().map(|t| t.kind.clone());
                    let font_scale = self.settings.post_font_scale;
                    let (realign_nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let new_y = viewport.absolute_offset().y;
                        let y_unchanged = (state.scroll_y - new_y).abs() < 0.5;
                        let suppress_clamp =
                            std::mem::take(&mut state.suppress_next_scroll_focus_clamp);
                        state.scroll_y = new_y;
                        state.viewport_y = viewport.bounds.y;
                        state.viewport_height = viewport.bounds.height;
                        state.viewport_width = viewport.bounds.width;
                        state.content_height = viewport.content.height;
                        let inserted = state.ensure_comment_contents_for_scroll();
                        let nav = state.pending_scroll_realign.take().filter(|_| inserted);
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
                        (nav, state.view_mode)
                    };
                    if let (Some(kind), Some(nav)) = (active_kind, realign_nav) {
                        return self.scroll_to_nav_target(&kind, view_mode, nav);
                    }
                }
                Task::none()
            }
            BoardMessage::NextPage => {
                if let Some(tab) = self.tab_tree.get_active_tab()
                    && let TabKind::View(ChanRoute::Board { board_code, page, site }) = &tab.kind {
                        let next_page = *page + 1;
                        let b = board_code.clone();
                        let s = site.clone();
                        if let Some(active_id) = self.tab_tree.active_tab_id {
                            let new_title = format!("/{}/ - Page {}", b, next_page);
                            let new_route = ChanRoute::Board {
                                board_code: b.clone(),
                                page: next_page,
                                site: s,
                            };
                            self.tab_tree.navigate_tab_in_place(
                                active_id,
                                new_title.clone(),
                                TabKind::View(new_route.clone()),
                            );
                            self.last_activated_route.insert(active_id, new_route.clone());
                            if self.plugin_ctx.is_some() {
                                self.pending_outcome.route_updates.push(
                                    bough_iced::RouteInPlaceUpdate {
                                        tab_id: active_id,
                                        route: new_route,
                                        new_title: Some(new_title),
                                        record_history: true,
                                    },
                                );
                            }
                            let state = self.tab_states.entry(active_id).or_default();
                            state.scroll_y = 0.0;
                            self.ensure_focused_item_visible(active_id);
                            self.is_refreshing = true;
                            let fetch_dir = self.fetch_storage_dir_for_tab(active_id);
                            let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                            let fetch_task = fetch_board(active_id, &b, next_page, fetch_dir);
                            return Task::batch(vec![scroll_task, fetch_task]);
                        }
                    }
                Task::none()
            }
            BoardMessage::PrevPage => {
                if let Some(tab) = self.tab_tree.get_active_tab()
                    && let TabKind::View(ChanRoute::Board { board_code, page, site }) = &tab.kind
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
                                let new_route = ChanRoute::Board {
                                    board_code: b.clone(),
                                    page: prev_page,
                                    site: s,
                                };
                                self.tab_tree.navigate_tab_in_place(
                                    active_id,
                                    title.clone(),
                                    TabKind::View(new_route.clone()),
                                );
                                self.last_activated_route.insert(active_id, new_route.clone());
                                if self.plugin_ctx.is_some() {
                                    self.pending_outcome.route_updates.push(
                                        bough_iced::RouteInPlaceUpdate {
                                            tab_id: active_id,
                                            route: new_route,
                                            new_title: Some(title),
                                            record_history: true,
                                        },
                                    );
                                }
                                let state = self.tab_states.entry(active_id).or_default();
                                state.scroll_y = 0.0;
                                self.ensure_focused_item_visible(active_id);
                                self.is_refreshing = true;
                                let fetch_dir = self.fetch_storage_dir_for_tab(active_id);
                                let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                                let fetch_task = fetch_board(active_id, &b, prev_page, fetch_dir);
                                return Task::batch(vec![scroll_task, fetch_task]);
                            }
                        }
                Task::none()
            }
            BoardMessage::Refresh => {
                self.manual_refresh_active_tab()
            }
            BoardMessage::ToggleQuickReply => {
                self.update(Message::CommandTriggered(
                    crate::model::command::AppCommand::ToggleQuickReply,
                ))
            }
            BoardMessage::QuotePost { post_no, .. } => {
                self.handle_quick_reply_message(
                    crate::gui::components::quick_reply::QuickReplyMessage::QuotePost(post_no),
                )
            }
            BoardMessage::TogglePostYou(post_no) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.toggle_post_you_on_tab(id, post_no);
                }
                Task::none()
            }
            BoardMessage::OpenDeletePost { post_no, .. } => {
                self.handle_quick_reply_message(
                    crate::gui::components::quick_reply::QuickReplyMessage::OpenDeleteConfirm {
                        post_no,
                        board_code: String::new(),
                        has_file: false,
                    },
                )
            }
            BoardMessage::QuickReply(qr_msg) => self.handle_quick_reply_message(qr_msg),
        }
    }
}
