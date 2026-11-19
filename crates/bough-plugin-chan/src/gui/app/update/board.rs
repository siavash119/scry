use bough_core::PluginTabStore;
use iced::widget::Id;
use iced::widget::operation::scrollable::{AbsoluteOffset, scroll_by, scroll_to};
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::state::TabSession;
use crate::gui::app::{ChanOutcome, ChanPlugin, ChanTopology};
use crate::gui::components::board_view::{BOARD_SCROLLABLE_ID, BoardMessage};
use crate::model::tab::{ChanRoute, TabKind};

impl ChanPlugin {
    pub(crate) fn handle_board_message(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        media: &mut bough_iced::MediaCache,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        msg: BoardMessage,
    ) -> Task<Message> {
        match msg {
            BoardMessage::OpenThread {
                board_code,
                thread_no,
                title,
            } => {
                if self.current_modifiers.control() {
                    self.open_child_thread_tab_in_background(topo, out, board_code, thread_no, title)
                } else {
                    self.open_child_thread_tab(topo, out, board_code, thread_no, title)
                }
            }
            BoardMessage::OpenThreadBackground {
                board_code,
                thread_no,
                title,
            } => self.open_child_thread_tab_in_background(topo, out, board_code, thread_no, title),
            BoardMessage::OpenCatalog(board_code) => {
                self.update_inner(tabs, media, topo, out, Message::OpenCatalog { board_code })
            }
            BoardMessage::OpenArchive(board_code) => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::OpenArchive {
                    board_code: Some(board_code),
                },
            ),
            BoardMessage::FilterChanged(q) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private).search_filter = q;
                }
                Task::none()
            }
            BoardMessage::ThreadFocused(idx) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.focused_idx = idx;
                    state.set_focused_nested_path(None);
                    self.view_caches
                        .entry_mut(id, is_private)
                        .ensure_comment_content_at(state, idx);
                }
                Task::none()
            }
            BoardMessage::ReplyFocused { thread_idx, path } => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.focused_idx = thread_idx;
                    if let Some(&reply_no) = path.last() {
                        self.view_caches
                            .entry_mut(id, is_private)
                            .ensure_comment_content_for_post_no(state, reply_no);
                    }
                    state.set_focused_nested_path(Some(path));
                }
                Task::none()
            }
            BoardMessage::ToggleExpandMedia(post_no) => {
                if let Some((id, tab_kind)) = Self::active_tab_kind(topo) {
                    return self.toggle_media_at_path(tabs, topo, id, &tab_kind, vec![post_no], false);
                }
                Task::none()
            }
            BoardMessage::ToggleExpandComment(post_no) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.toggle_comment_expansion(post_no);
                    self.view_caches
                        .entry_mut(id, is_private)
                        .ensure_comment_content_for_post_no(state, post_no);
                }
                Task::none()
            }
            BoardMessage::CommentAction {
                path,
                post_no,
                action,
            } => {
                if let Some(id) = topo.active_tab {
                    let active_kind = Self::tab_kind(topo, id);
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let outcome = {
                        let state = tabs.entry_or_default(id, is_private);
                        self.view_caches.entry_mut(id, is_private).apply_comment_action(
                            state,
                            active_kind.as_ref(),
                            path,
                            post_no,
                            action,
                        )
                    };
                    match outcome {
                        crate::gui::app::state::CommentInteractionOutcome::QuoteClicked(
                            crate::model::api::post::QuoteTarget::Url(url),
                        ) => {
                            out.cross_url_actions.push(bough_iced::CrossUrlRequest {
                                source_tab: Some(id),
                                url,
                                mode: bough_iced::CrossUrlMode::OpenChild,
                            });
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
            BoardMessage::CommentBodyEvent {
                path,
                post_no,
                event,
            } => {
                if let Some(id) = topo.active_tab {
                    let active_kind = Self::tab_kind(topo, id);
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let outcome = {
                        let state = tabs.entry_or_default(id, is_private);
                        self.view_caches
                            .entry_mut(id, is_private)
                            .apply_comment_body_event(state, active_kind.as_ref(), path, post_no, event)
                    };
                    match outcome {
                        crate::gui::app::state::CommentInteractionOutcome::QuoteClicked(
                            crate::model::api::post::QuoteTarget::Url(url),
                        ) => {
                            out.cross_url_actions.push(bough_iced::CrossUrlRequest {
                                source_tab: Some(id),
                                url,
                                mode: bough_iced::CrossUrlMode::OpenChild,
                            });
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
                if let Some(id) = topo.active_tab {
                    let active_kind = Self::tab_kind(topo, id);
                    let font_scale = self.settings.post_font_scale;
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let (realign_nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_private);
                        let vcache = self.view_caches.entry_mut(id, is_private);
                        let new_y = viewport.absolute_offset().y;
                        let y_unchanged = (state.scroll_y - new_y).abs() < 0.5;
                        let suppress_clamp =
                            std::mem::take(&mut state.suppress_next_scroll_focus_clamp);
                        state.scroll_y = new_y;
                        state.viewport_y = viewport.bounds.y;
                        state.viewport_height = viewport.bounds.height;
                        state.viewport_width = viewport.bounds.width;
                        state.content_height = viewport.content.height;
                        let inserted = vcache.ensure_comment_contents_for_scroll(state);
                        let nav = state.take_pending_scroll_realign_nav().filter(|_| inserted);
                        if !suppress_clamp
                            && !y_unchanged
                            && nav.is_none()
                            && state.pending_scroll_realign.is_none()
                            && let Some(ref kind) = active_kind
                        {
                            vcache.clamp_focus_to_viewport_with_card_width(
                                state,
                                kind,
                                &self.compiled_filters,
                                font_scale,
                                self.settings.post_card_width_mode,
                                self.settings.effective_post_card_max_width(),
                            );
                        }
                        (nav, state.view_mode)
                    };
                    if let (Some(kind), Some(nav)) = (active_kind, realign_nav) {
                        return self.scroll_to_nav_target(tabs, topo, out, &kind, view_mode, nav);
                    }
                }
                Task::none()
            }
            BoardMessage::NextPage => {
                if let Some((
                    active_id,
                    TabKind::View(ChanRoute::Board {
                        board_code,
                        page,
                        site,
                    }),
                )) = Self::active_tab_kind(topo)
                {
                    let next_page = page + 1;
                    let new_title = format!("/{}/ - Page {}", board_code, next_page);
                    let new_route = ChanRoute::Board {
                        board_code,
                        page: next_page,
                        site,
                    };
                    out.route_updates.push(bough_iced::RouteInPlaceUpdate {
                        tab_id: active_id,
                        route: new_route,
                        new_title: Some(new_title),
                        record_history: true,
                    });
                    return scroll_to(
                        Id::new(BOARD_SCROLLABLE_ID),
                        AbsoluteOffset { x: 0.0, y: 0.0 },
                        iced::widget::operation::Animation::Instant,
                    );
                }
                Task::none()
            }
            BoardMessage::PrevPage => {
                if let Some((
                    active_id,
                    TabKind::View(ChanRoute::Board {
                        board_code,
                        page,
                        site,
                    }),
                )) = Self::active_tab_kind(topo)
                    && page > 1
                {
                    let prev_page = page - 1;
                    let title = if prev_page == 1 {
                        format!("/{}/ - Index", board_code)
                    } else {
                        format!("/{}/ - Page {}", board_code, prev_page)
                    };
                    let new_route = ChanRoute::Board {
                        board_code,
                        page: prev_page,
                        site,
                    };
                    out.route_updates.push(bough_iced::RouteInPlaceUpdate {
                        tab_id: active_id,
                        route: new_route,
                        new_title: Some(title),
                        record_history: true,
                    });
                    return scroll_to(
                        Id::new(BOARD_SCROLLABLE_ID),
                        AbsoluteOffset { x: 0.0, y: 0.0 },
                        iced::widget::operation::Animation::Instant,
                    );
                }
                Task::none()
            }
            BoardMessage::Refresh => self.manual_refresh_active_tab(tabs, topo),
            BoardMessage::ToggleQuickReply => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(crate::model::command::AppCommand::ToggleQuickReply),
            ),
            BoardMessage::QuotePost { thread_no, post_no } => {
                let board_code = Self::active_tab_kind(topo)
                    .and_then(|(_, kind)| match kind {
                        TabKind::View(ChanRoute::Board { board_code, .. }) => Some(board_code),
                        _ => None,
                    })
                    .unwrap_or_default();
                self.handle_quick_reply_message(
                    tabs,
                    topo,
                    out,
                    crate::gui::components::quick_reply::QuickReplyMessage::QuotePostWithContext {
                        board_code,
                        thread_no,
                        post_no,
                    },
                )
            }
            BoardMessage::TogglePostYou(post_no) => {
                if let Some(id) = topo.active_tab {
                    self.toggle_post_you_on_tab(tabs, topo, out, id, post_no);
                }
                Task::none()
            }
            BoardMessage::OpenDeletePost { post_no, .. } => self.handle_quick_reply_message(
                tabs,
                topo,
                out,
                crate::gui::components::quick_reply::QuickReplyMessage::OpenDeleteConfirm {
                    post_no,
                    board_code: String::new(),
                    has_file: false,
                },
            ),
            BoardMessage::QuickReply(qr_msg) => {
                self.handle_quick_reply_message(tabs, topo, out, qr_msg)
            }
        }
    }
}
