use scry_core::PluginTabStore;
use scry_plugin_sdk::{
    MediaStore, PluginTask, RouteInPlaceUpdate, ScrollIntent, ScrollOp, StreamScrollerKind,
};

use crate::core::geometry::clamp_focus_to_viewport_headless;
use crate::core::message::{BoardMessage, Message, QuickReplyMessage};
use crate::core::{ChanCore, ChanOutcome, ChanTopology, TabSession};
use crate::model::command::ChanCommand;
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
                if self.current_modifiers.command() {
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
            BoardMessage::OpenArchive(board_code) => {
                let site_slug = Self::active_tab_kind(topo)
                    .and_then(|(_, kind)| match kind {
                        TabKind::View(r) => r.effective_site_id(),
                        _ => None,
                    })
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_else(|| {
                        self.settings.site_registry.default_site.as_str().to_string()
                    });
                let clean_board = crate::model::ChanRepository::clean_board(&board_code);
                let url = if clean_board.is_empty() {
                    format!("scry://archive/chan?site={site_slug}")
                } else {
                    format!("scry://archive/chan?site={site_slug}&container={clean_board}")
                };
                out.cross_url_actions.push(scry_plugin_sdk::CrossUrlRequest {
                    source_tab: topo.active_tab,
                    url,
                    mode: scry_plugin_sdk::CrossUrlMode::OpenChild,
                });
                PluginTask::none()
            }
            BoardMessage::FilterChanged(q) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private).set_search_filter(q);
                }
                PluginTask::none()
            }
            BoardMessage::ThreadFocused(idx) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private).focus_item(idx);
                }
                PluginTask::none()
            }
            BoardMessage::ReplyFocused { thread_idx, path } => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .focus_reply_item(thread_idx, path);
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
            BoardMessage::ToggleExpandAttachment {
                post_no,
                attachment_idx,
            } => {
                if let Some((id, tab_kind)) = Self::active_tab_kind(topo) {
                    return self.toggle_attachment_at_path(
                        tabs,
                        topo,
                        id,
                        &tab_kind,
                        vec![post_no],
                        attachment_idx,
                        false,
                    );
                }
                PluginTask::none()
            }
            BoardMessage::SelectAttachment {
                post_no,
                attachment_idx,
            } => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .set_active_attachment_at_path(vec![post_no], attachment_idx);
                }
                PluginTask::none()
            }
            BoardMessage::ToggleExpandComment(post_no) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .toggle_comment_expansion(post_no);
                }
                PluginTask::none()
            }
            BoardMessage::ToggleFilterStub(post_no) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .toggle_filter_stub_expanded(post_no);
                }
                PluginTask::none()
            }
            BoardMessage::Scrolled(vp) => {
                if let Some(id) = topo.active_tab {
                    let active_kind = Self::tab_kind(topo, id);
                    let font_scale = self.settings.effective_post_font_scale();
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let realign_tr = {
                        let state = tabs.entry_or_default(id, is_private);
                        state.set_grid_inner_width(vp.grid_inner_width);
                        let info = state.record_scrolled_viewport(
                            vp.scroll_y,
                            vp.viewport_y,
                            vp.viewport_width,
                            vp.viewport_height,
                            vp.content_height,
                            vp.suppress_focus_clamp,
                        );
                        let tr = active_kind.as_ref().and_then(|kind| {
                            state.resolve_scroll_realign_after_hydration(kind, !info.suppress_clamp)
                        });
                        if !info.suppress_clamp
                            && !info.y_unchanged
                            && tr.is_none()
                            && state.pending_scroll_realign().is_none()
                        {
                            if let Some(resolved_idx) = vp.clamped_focused_idx {
                                state.focus_item(resolved_idx);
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
                        tr
                    };
                    if let (Some(kind), Some(tr)) = (active_kind, realign_tr) {
                        return self.apply_session_transition(tabs, topo, out, &kind, tr);
                    }
                }
                PluginTask::none()
            }
            BoardMessage::NextPage => {
                if let Some((
                    active_id,
                    TabKind::View(
                        ref cur_route @ ChanRoute::Board {
                            ref board_code,
                            page,
                            ..
                        },
                    ),
                )) = Self::active_tab_kind(topo)
                {
                    let site_id = self.route_site_id(cur_route);
                    let next_page = page + 1;
                    let new_title = self.format_site_tab_title(
                        &site_id,
                        &format!("/{}/ - Page {}", board_code, next_page),
                    );
                    let new_route = ChanRoute::Board {
                        board_code: board_code.clone(),
                        page: next_page,
                        site: site_id.as_str().to_string(),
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
                    TabKind::View(
                        ref cur_route @ ChanRoute::Board {
                            ref board_code,
                            page,
                            ..
                        },
                    ),
                )) = Self::active_tab_kind(topo)
                    && page > 1
                {
                    let site_id = self.route_site_id(cur_route);
                    let prev_page = page - 1;
                    let base_title = if prev_page == 1 {
                        format!("/{}/ - Index", board_code)
                    } else {
                        format!("/{}/ - Page {}", board_code, prev_page)
                    };
                    let title = self.format_site_tab_title(&site_id, &base_title);
                    let new_route = ChanRoute::Board {
                        board_code: board_code.clone(),
                        page: prev_page,
                        site: site_id.as_str().to_string(),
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
                Message::CommandTriggered(ChanCommand::ToggleQuickReply),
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
                    return self.toggle_post_you_on_tab(tabs, topo, out, id, post_no);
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
