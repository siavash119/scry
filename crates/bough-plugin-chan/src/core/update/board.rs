use bough_core::PluginTabStore;
use bough_runtime::{
    MediaStore, PluginTask, RouteInPlaceUpdate, ScrollIntent, ScrollOp, StreamScrollerKind,
};

use crate::core::geometry::clamp_focus_to_viewport_headless;
use crate::core::message::{BoardMessage, Message, QuickReplyMessage};
use crate::core::{ChanCore, ChanOutcome, ChanTopology, TabSession, ViewSyncHint};
use crate::model::command::AppCommand;
use crate::model::tab::{ChanRoute, TabKind};

impl ChanCore {
    pub(crate) fn handle_board_message(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        media: &mut MediaStore,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        msg: BoardMessage,
    ) -> PluginTask<Message> {
        match msg {
            BoardMessage::OpenThread {
                board_code,
                thread_no,
                title,
            } => {
                if self.current_modifiers.ctrl {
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
                PluginTask::none()
            }
            BoardMessage::ThreadFocused(idx) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.focused_idx = idx;
                    state.set_focused_nested_path(None);
                    self.push_view_hint(ViewSyncHint::EnsurePostAt {
                        tab_id: id,
                        is_private,
                        idx,
                    });
                }
                PluginTask::none()
            }
            BoardMessage::ReplyFocused { thread_idx, path } => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.focused_idx = thread_idx;
                    if let Some(&reply_no) = path.last() {
                        self.push_view_hint(ViewSyncHint::EnsurePostNo {
                            tab_id: id,
                            is_private,
                            post_no: reply_no,
                        });
                    }
                    state.set_focused_nested_path(Some(path));
                }
                PluginTask::none()
            }
            BoardMessage::ToggleExpandMedia(post_no) => {
                if let Some((id, tab_kind)) = Self::active_tab_kind(topo) {
                    return self.toggle_media_at_path(
                        tabs,
                        topo,
                        id,
                        &tab_kind,
                        vec![post_no],
                        false,
                    );
                }
                PluginTask::none()
            }
            BoardMessage::ToggleExpandComment(post_no) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.toggle_comment_expansion(post_no);
                    self.push_view_hint(ViewSyncHint::EnsurePostNo {
                        tab_id: id,
                        is_private,
                        post_no,
                    });
                }
                PluginTask::none()
            }
            BoardMessage::Scrolled(vp) => {
                if let Some(id) = topo.active_tab {
                    let active_kind = Self::tab_kind(topo, id);
                    let font_scale = self.settings.effective_post_font_scale();
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let (realign_nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_private);
                        let new_y = vp.scroll_y;
                        let y_unchanged = (state.scroll_y - new_y).abs() < 0.5;
                        let suppress_clamp =
                            std::mem::take(&mut state.suppress_next_scroll_focus_clamp)
                                || vp.suppress_focus_clamp;
                        state.scroll_y = new_y;
                        state.viewport_y = vp.viewport_y;
                        state.viewport_height = vp.viewport_height;
                        state.viewport_width = vp.viewport_width;
                        state.content_height = vp.content_height;
                        let nav = state
                            .take_pending_scroll_realign_nav()
                            .filter(|_| !suppress_clamp);
                        if !suppress_clamp
                            && !y_unchanged
                            && nav.is_none()
                            && state.pending_scroll_realign.is_none()
                        {
                            if let Some(resolved_idx) = vp.clamped_focused_idx {
                                if resolved_idx != state.focused_idx {
                                    state.focused_idx = resolved_idx;
                                    state.set_focused_nested_path(None);
                                }
                            } else if let Some(ref kind) = active_kind {
                                clamp_focus_to_viewport_headless(
                                    state,
                                    kind,
                                    &self.compiled_filters,
                                    font_scale,
                                    self.settings.post_card_width_mode,
                                    self.settings.effective_post_card_max_width(),
                                );
                            }
                        }
                        (nav, state.view_mode)
                    };
                    self.push_view_hint(ViewSyncHint::EnsureTab {
                        tab_id: id,
                        is_private,
                    });
                    if let (Some(kind), Some(nav)) = (active_kind, realign_nav) {
                        return self.scroll_to_nav_target(tabs, topo, out, &kind, view_mode, nav);
                    }
                }
                PluginTask::none()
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
                    out.route_updates.push(RouteInPlaceUpdate {
                        tab_id: active_id,
                        route: new_route,
                        new_title: Some(new_title),
                        record_history: true,
                    });
                    out.scroll_intents.push(ScrollIntent {
                        tab_id: active_id,
                        scroller: StreamScrollerKind::Board,
                        op: ScrollOp::ScrollToY(0.0),
                    });
                }
                PluginTask::none()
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
                    out.route_updates.push(RouteInPlaceUpdate {
                        tab_id: active_id,
                        route: new_route,
                        new_title: Some(title),
                        record_history: true,
                    });
                    out.scroll_intents.push(ScrollIntent {
                        tab_id: active_id,
                        scroller: StreamScrollerKind::Board,
                        op: ScrollOp::ScrollToY(0.0),
                    });
                }
                PluginTask::none()
            }
            BoardMessage::Refresh => self.manual_refresh_active_tab(tabs, topo, out),
            BoardMessage::ToggleQuickReply => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(AppCommand::ToggleQuickReply),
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
                    QuickReplyMessage::QuotePostWithContext {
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
                PluginTask::none()
            }
            BoardMessage::OpenDeletePost { post_no, .. } => self.handle_quick_reply_message(
                tabs,
                topo,
                out,
                QuickReplyMessage::OpenDeleteConfirm {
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
