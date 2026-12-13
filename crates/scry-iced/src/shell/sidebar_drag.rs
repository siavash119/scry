use iced::Task;
use scry_core::{HistoryPruneOp, ShellCommand, SubtreeDropPos, TabModifyOp, TreeArrange};
use scry_runtime::ShellAction;

use crate::input_capture::focus_and_select_all;
use crate::router::RouterHeaderAction;
use crate::sidebar::{DropPosition, Sidebar, SidebarMessage, sidebar_url_input_id};
use crate::workspace::RuntimeWindowId;

use super::{BrowserShell, ShellMessage};

impl BrowserShell {
    pub(super) fn handle_sidebar_message(
        &mut self,
        msg: SidebarMessage<RouterHeaderAction>,
    ) -> Task<ShellMessage> {
        match msg {
            SidebarMessage::NavigateBack => self.navigate_back(),
            SidebarMessage::NavigateForward => self.navigate_forward(),
            SidebarMessage::TabSelected(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                    return self.dispatch_core(ShellAction::SelectTab {
                        window_id: Some(wid),
                        tab_id: id,
                    });
                }
                Task::none()
            }
            SidebarMessage::ToggleCollapse(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                    return self.dispatch_core(ShellAction::ModifyTab {
                        window_id: wid,
                        op: TabModifyOp::ToggleCollapse(id),
                    });
                }
                Task::none()
            }
            SidebarMessage::CloseTab(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                self.close_tab_by_id(id)
            }
            SidebarMessage::CloseChildTabs(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                self.close_child_tabs_by_id(id)
            }
            SidebarMessage::CloseSubtreeDeadTabs(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                self.close_subtree_dead_tabs_by_id(id)
            }
            SidebarMessage::UrlInputChanged(val) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::SetUrlInput {
                        window_id: wid,
                        text: val,
                    });
                }
                Task::none()
            }
            SidebarMessage::UrlSubmitted => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::SubmitUrl {
                        window_id: Some(wid),
                        url: None,
                    });
                }
                iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus())
            }
            SidebarMessage::HeaderAction(action) => self.dispatch_core(ShellAction::HeaderAction {
                window_id: self.core.workspace().focused_id(),
                action,
            }),
            SidebarMessage::ToggleHistory => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::ToggleHistoryPopover(wid));
                }
                Task::none()
            }
            SidebarMessage::NewTab(parent_opt) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                    if let Some(parent_id) = parent_opt {
                        self.core.window_chrome_mut(wid).sidebar_url_input.clear();
                        let mut ws_fx = self.core.workspace_mut().ensure_sidebar_visible(wid);
                        ws_fx.merge(self.core.workspace_mut().modify_tab(
                            wid,
                            TabModifyOp::AddBlankTab {
                                parent_id: Some(parent_id),
                                force_private: false,
                                select: true,
                            },
                        ));
                        let commit_task = self.commit(ws_fx);
                        return Task::batch(vec![
                            commit_task,
                            focus_and_select_all(sidebar_url_input_id(self.to_iced_wid(wid))),
                        ]);
                    }
                }
                self.execute_shell_command(self.focused_window_id(), ShellCommand::NewTab)
            }
            SidebarMessage::NewContainer(parent_opt) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                    if let Some(parent_id) = parent_opt {
                        let mut ws_fx = self.core.workspace_mut().ensure_sidebar_visible(wid);
                        let add_fx = self.core.workspace_mut().modify_tab(
                            wid,
                            TabModifyOp::AddContainer {
                                parent_id: Some(parent_id),
                                title: "Container".to_string(),
                                select: true,
                            },
                        );
                        let cid = add_fx.affected_tab;
                        ws_fx.merge(add_fx);
                        let commit_task = self.commit(ws_fx);
                        if let Some(cid) = cid {
                            let rename_task = self.dispatch_core(ShellAction::StartTabRename {
                                window_id: wid,
                                tab_id: cid,
                            });
                            return Task::batch(vec![commit_task, rename_task]);
                        }
                        return commit_task;
                    }
                }
                self.execute_shell_command(self.focused_window_id(), ShellCommand::NewContainer)
            }
            SidebarMessage::NewPrivateTab(parent_opt) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                    if let Some(parent_id) = parent_opt {
                        self.core.window_chrome_mut(wid).sidebar_url_input.clear();
                        let mut ws_fx = self.core.workspace_mut().ensure_sidebar_visible(wid);
                        ws_fx.merge(self.core.workspace_mut().modify_tab(
                            wid,
                            TabModifyOp::AddBlankTab {
                                parent_id: Some(parent_id),
                                force_private: true,
                                select: true,
                            },
                        ));
                        let commit_task = self.commit(ws_fx);
                        return Task::batch(vec![
                            commit_task,
                            focus_and_select_all(sidebar_url_input_id(self.to_iced_wid(wid))),
                        ]);
                    }
                }
                self.execute_shell_command(self.focused_window_id(), ShellCommand::NewPrivateTab)
            }
            SidebarMessage::NewPrivateWindow => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                self.execute_shell_command(
                    self.focused_window_id(),
                    ShellCommand::NewPrivateWindow,
                )
            }
            SidebarMessage::ReopenClosedTab(idx) => {
                self.dispatch_core(ShellAction::ReopenClosedEntry {
                    window_id: self.core.workspace().focused_id(),
                    index: idx,
                })
            }
            SidebarMessage::DeleteClosedTab(idx) => {
                self.dispatch_core(ShellAction::PruneClosedHistory {
                    window_id: self.core.workspace().focused_id(),
                    op: HistoryPruneOp::DeleteClosedTab(idx),
                })
            }
            SidebarMessage::ClearClosedTabs => {
                self.dispatch_core(ShellAction::PruneClosedHistory {
                    window_id: self.core.workspace().focused_id(),
                    op: HistoryPruneOp::ClearClosedTabs,
                })
            }
            SidebarMessage::ReopenClosedWindow(idx) => {
                let focused_wid = self.core.workspace().focused_id();
                let ws_fx = self.core.workspace_mut().reopen_closed_window(
                    focused_wid,
                    Some(idx),
                    RuntimeWindowId::unique,
                );
                self.commit(ws_fx)
            }
            SidebarMessage::DeleteClosedWindow(idx) => {
                self.dispatch_core(ShellAction::PruneClosedHistory {
                    window_id: self.core.workspace().focused_id(),
                    op: HistoryPruneOp::DeleteClosedWindow(idx),
                })
            }
            SidebarMessage::ClearClosedWindows => {
                self.dispatch_core(ShellAction::PruneClosedHistory {
                    window_id: self.core.workspace().focused_id(),
                    op: HistoryPruneOp::ClearClosedWindows,
                })
            }
            SidebarMessage::ClearAllHistory => {
                self.dispatch_core(ShellAction::PruneClosedHistory {
                    window_id: self.core.workspace().focused_id(),
                    op: HistoryPruneOp::ClearAll,
                })
            }
            SidebarMessage::MoveTabToNewWindow(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                self.cancel_drag_state();
                self.move_tab_subtree_to_new_window(id)
            }
            SidebarMessage::TabPressed(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                self.pending_drag_tab = Some(id);
                self.pending_drag_origin = None;
                self.dragged_tab = None;
                self.dragged_source_window = self
                    .window_owning_tab(id)
                    .or_else(|| self.focused_window_id());
                self.drop_target = None;
                self.drop_target_window = None;
                self.drag_outside_sidebar = false;
                Task::none()
            }
            SidebarMessage::DragStarted(id) => {
                self.pending_drag_tab = None;
                self.pending_drag_origin = None;
                self.dragged_tab = Some(id);
                self.dragged_source_window = self
                    .window_owning_tab(id)
                    .or_else(|| self.focused_window_id());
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
                    self.drop_target_window = self.focused_window_id();
                    self.drag_outside_sidebar = false;
                }
                Task::none()
            }
            SidebarMessage::DragLeave => {
                self.drop_target = None;
                Task::none()
            }
            SidebarMessage::Drop => self.finish_drag(),
            SidebarMessage::CancelDrag => {
                self.cancel_drag_state();
                Task::none()
            }
            SidebarMessage::TabContextMenu(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    let ch = self.core.window_chrome_mut(wid);
                    ch.context_menu_tab = if ch.context_menu_tab == Some(id) {
                        None
                    } else {
                        Some(id)
                    };
                }
                Task::none()
            }
            SidebarMessage::CloseContextMenu => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                Task::none()
            }
            SidebarMessage::StartRename(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                    return self.dispatch_core(ShellAction::StartTabRename {
                        window_id: wid,
                        tab_id: id,
                    });
                }
                Task::none()
            }
            SidebarMessage::RenameInputChanged(val) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::SetTabRenameTitle {
                        window_id: wid,
                        title: val,
                    });
                }
                Task::none()
            }
            SidebarMessage::RenameSubmitted => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::CommitTabRename { window_id: wid });
                }
                Task::none()
            }
            SidebarMessage::CancelRename => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    return self.dispatch_core(ShellAction::CancelTabRename { window_id: wid });
                }
                Task::none()
            }
            SidebarMessage::MoveTabUp(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                let (_, task) =
                    self.modify_focused_tab(TabModifyOp::Arrange(TreeArrange::MoveUp(id)));
                task
            }
            SidebarMessage::MoveTabDown(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                let (_, task) =
                    self.modify_focused_tab(TabModifyOp::Arrange(TreeArrange::MoveDown(id)));
                task
            }
            SidebarMessage::IncreaseIndent(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                let (_, task) =
                    self.modify_focused_tab(TabModifyOp::Arrange(TreeArrange::IncreaseIndent(id)));
                task
            }
            SidebarMessage::DecreaseIndent(id) => {
                if let Some(wid) = self.core.workspace().focused_id() {
                    self.core.window_chrome_mut(wid).context_menu_tab = None;
                }
                let (_, task) =
                    self.modify_focused_tab(TabModifyOp::Arrange(TreeArrange::DecreaseIndent(id)));
                task
            }
        }
    }

    pub(super) fn cancel_drag_state(&mut self) {
        self.pending_drag_tab = None;
        self.pending_drag_origin = None;
        self.dragged_tab = None;
        self.dragged_source_window = None;
        self.drop_target = None;
        self.drop_target_window = None;
        self.drag_outside_sidebar = false;
    }

    pub(super) fn handle_drag_cursor_moved(
        &mut self,
        window_id: iced::window::Id,
        position: iced::Point,
    ) -> Task<ShellMessage> {
        let mut promotion_task = Task::none();
        if self.dragged_tab.is_none()
            && let Some(pending_id) = self.pending_drag_tab
            && self.is_app_window(window_id)
        {
            if let Some(origin) = self.pending_drag_origin {
                let dx = position.x - origin.x;
                let dy = position.y - origin.y;
                if (dx * dx + dy * dy).sqrt() >= 6.0 {
                    self.pending_drag_tab = None;
                    self.pending_drag_origin = None;
                    self.dragged_tab = Some(pending_id);
                    self.drop_target = None;
                    self.drop_target_window = None;
                    self.drag_outside_sidebar = false;
                    promotion_task = self.query_all_app_window_positions();
                }
            } else {
                self.pending_drag_origin = Some(position);
            }
        }

        if let Some(dragged_id) = self.dragged_tab
            && self.is_app_window(window_id)
        {
            let configured_w = if self.core.settings().sidebar_width < 100.0 {
                250.0
            } else {
                self.core.settings().sidebar_width
            };
            let (sidebar_vis, win_w, win_h, src_win_pos) = self
                .window_geometry(window_id)
                .unwrap_or((true, 1280.0, 800.0, None));
            let sidebar_w = if sidebar_vis { configured_w } else { 0.0 };
            let in_window = position.x >= 0.0
                && position.y >= 0.0
                && position.x <= win_w
                && position.y <= win_h;
            let in_own_sidebar = sidebar_vis && in_window && position.x <= sidebar_w + 16.0;

            let mut resolved_sidebar: Option<(iced::window::Id, iced::Point, bool)> =
                if in_own_sidebar {
                    Some((window_id, position, false))
                } else {
                    None
                };

            if resolved_sidebar.is_none()
                && let Some(src_pos) = src_win_pos
            {
                for &other_id in self.window_ids() {
                    if other_id == window_id {
                        continue;
                    }
                    if let Some((other_vis, other_w, other_h, Some(other_pos))) =
                        self.window_geometry(other_id)
                    {
                        let local_pos = iced::Point::new(
                            position.x + (src_pos.x - other_pos.x),
                            position.y + (src_pos.y - other_pos.y),
                        );
                        let in_other_win = local_pos.x >= 0.0
                            && local_pos.y >= 0.0
                            && local_pos.x <= other_w
                            && local_pos.y <= other_h;
                        let other_sidebar_w = if other_vis { configured_w } else { 0.0 };
                        if other_vis && in_other_win && local_pos.x <= other_sidebar_w + 16.0 {
                            resolved_sidebar = Some((other_id, local_pos, true));
                            break;
                        }
                    }
                }
            }

            if let Some((target_win_id, local_pos, is_mapped_cross_window)) = resolved_sidebar {
                self.drag_outside_sidebar = false;
                let switched_window = self.drop_target_window != Some(target_win_id);
                self.drop_target_window = Some(target_win_id);
                if (is_mapped_cross_window || switched_window || self.drop_target.is_none())
                    && let Some(target_tree) = self.tab_tree_for_window(target_win_id)
                {
                    self.drop_target = Sidebar::hit_test_drop_target(
                        target_tree,
                        dragged_id,
                        local_pos.y,
                        self.core.settings().tab_font_size,
                    );
                }
            } else {
                let target_has_screen_pos = self
                    .drop_target_window
                    .and_then(|tw| self.window_geometry(tw))
                    .and_then(|(_, _, _, pos)| pos)
                    .is_some();
                if self.drop_target_window.is_none()
                    || self.drop_target_window == Some(window_id)
                    || (src_win_pos.is_some() && target_has_screen_pos)
                {
                    self.drop_target = None;
                    self.drop_target_window = None;
                    self.drag_outside_sidebar = true;
                }
            }
        }
        promotion_task
    }

    pub(super) fn finish_drag(&mut self) -> Task<ShellMessage> {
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
                && self.focused_window_id() != Some(src_win)
            {
                self.focus_app_window(src_win);
            }
            return self.handle_sidebar_message(SidebarMessage::TabSelected(pending_id));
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
            let target_rid = target_win_id
                .and_then(|iid| self.to_runtime_wid(iid))
                .or_else(|| self.core.workspace().focused_id());

            let Some(target_wid) = target_rid else {
                return Task::none();
            };

            let pos = match drop_target.position {
                DropPosition::Before => SubtreeDropPos::Before(drop_target.target_id),
                DropPosition::Into => SubtreeDropPos::Into(drop_target.target_id),
                DropPosition::After => SubtreeDropPos::After(drop_target.target_id),
                DropPosition::RootEnd => SubtreeDropPos::RootEnd,
            };
            return self.dispatch_core(ShellAction::MoveSubtree {
                tab_id: dragged_id,
                target_window: target_wid,
                pos,
            });
        }

        if outside_sidebar {
            return self.move_tab_subtree_to_new_window(dragged_id);
        }
        Task::none()
    }
}
