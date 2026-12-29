use scry_core::{
    DomainKey, DomainKeyCode, DomainNamedKey, HistoryDirection, HistoryPruneOp, KeyPressInput,
    KeySequenceScope, KeySequenceState, STREAM_ACTION_SCREENSHOT_SAVE_AS,
    STREAM_ACTION_SCREENSHOT_SELECTED, STREAM_ACTION_SCREENSHOT_STREAM, ScreenshotCaptureScope,
    SequenceMatchOutcome, ShellCommand, ShellTabKind, TabId, TabModifyOp, TabStep, TabTree,
    TreeArrange, UI_SCALE_STEP, WindowGeometry,
};

use crate::plugin::{PluginEvent, PluginInputEvent};
use crate::router::RuntimeRouter;
use crate::workspace::RuntimeWindowId;

use super::{
    HostEffects, LogicalPanelId, ShellCore, ShellFocusRequest, ViewLifecycleStep,
    resolve_target_window,
};

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + crate::settings_controller::SettingsPluginHost,
{
    pub(super) fn execute_shell_command_internal(
        &mut self,
        current_window: Option<RuntimeWindowId>,
        cmd: ShellCommand,
    ) -> HostEffects {
        let eff_wid = resolve_target_window(&self.workspace, current_window);
        let mut fx = HostEffects::none();

        match cmd {
            ShellCommand::CloseOverlay => return self.execute_close_overlay_internal(eff_wid, false),
            ShellCommand::OpenSettings => return self.open_settings_internal(None),
            ShellCommand::OpenArchive => return self.open_archive_tab_internal(current_window, None),
            ShellCommand::OpenQuickSwitcher => {
                return self.open_quick_switcher_internal(current_window);
            }
            ShellCommand::SearchOpenTabs => {
                return self.open_tabs_search_internal(current_window);
            }
            ShellCommand::EnterHintMode => {
                return self.enter_hint_mode(current_window);
            }
            ShellCommand::ToggleKeybindHelp => {
                return self.toggle_keybind_help_internal(current_window);
            }
            ShellCommand::ToggleBookmark => {
                return self.toggle_bookmark_active_tab_internal(current_window);
            }
            ShellCommand::ToggleWatchTab => {
                if let Some(tid) = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .and_then(|w| w.active_tab_id())
                {
                    return self.toggle_watch_tab_internal(tid);
                }
            }
            ShellCommand::NextUnreadTab => {
                return self.jump_to_next_unread_tab_internal(current_window);
            }
            ShellCommand::QuitApplication => {
                return self.quit_application_internal();
            }
            ShellCommand::IncreaseUiScale => {
                self.settings.step_ui_scale(UI_SCALE_STEP);
            }
            ShellCommand::DecreaseUiScale => {
                self.settings.step_ui_scale(-UI_SCALE_STEP);
            }
            ShellCommand::ResetUiScale => {
                self.settings.reset_ui_scale();
            }
            ShellCommand::NewTab => {
                if let Some(wid) = eff_wid {
                    let (active_id, sibling_parent) = self
                        .workspace
                        .window(wid)
                        .map(|w| {
                            let aid = w.active_tab_id();
                            let pid = aid
                                .and_then(|id| w.tab_tree().nodes.get(&id))
                                .and_then(|n| n.parent_id);
                            (aid, pid)
                        })
                        .unwrap_or((None, None));
                    let mut ws_fx = self.workspace.ensure_sidebar_visible(wid);
                    let add_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::AddBlankTab {
                            parent_id: sibling_parent,
                            force_private: false,
                            select: true,
                        },
                    );
                    let new_id = add_fx.affected_tab;
                    ws_fx.merge(add_fx);
                    if let (Some(nid), Some(aid)) = (new_id, active_id) {
                        let _ = self.workspace.place_sibling_after(wid, nid, aid);
                    }
                    let ch = self.chrome.entry(wid).or_default();
                    ch.sidebar_url_input.clear();
                    ch.pending_focus_url = true;
                    fx.merge(self.commit_workspace_effects(ws_fx));
                    fx.focus_requests
                        .push(ShellFocusRequest::SidebarUrlInput(wid));
                }
            }
            ShellCommand::NewContainer => {
                if let Some(wid) = eff_wid {
                    let (active_id, sibling_parent) = self
                        .workspace
                        .window(wid)
                        .map(|w| {
                            let aid = w.active_tab_id();
                            let pid = aid
                                .and_then(|id| w.tab_tree().nodes.get(&id))
                                .and_then(|n| n.parent_id);
                            (aid, pid)
                        })
                        .unwrap_or((None, None));
                    let mut ws_fx = self.workspace.ensure_sidebar_visible(wid);
                    let add_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::AddContainer {
                            parent_id: sibling_parent,
                            title: "Container".to_string(),
                            select: true,
                        },
                    );
                    let new_id = add_fx.affected_tab;
                    if let Some(cid) = new_id {
                        let ch = self.chrome.entry(wid).or_default();
                        ch.renaming_tab = Some(cid);
                        ch.renaming_title = "Container".to_string();
                        ch.pending_focus_rename = true;
                    }
                    ws_fx.merge(add_fx);
                    if let (Some(cid), Some(aid)) = (new_id, active_id) {
                        let _ = self.workspace.place_sibling_after(wid, cid, aid);
                    }
                    fx.merge(self.commit_workspace_effects(ws_fx));
                    fx.focus_requests
                        .push(ShellFocusRequest::TabRenameInput(wid));
                }
            }
            ShellCommand::NewPrivateTab => {
                if let Some(wid) = eff_wid {
                    let (active_id, sibling_parent) = self
                        .workspace
                        .window(wid)
                        .map(|w| {
                            let aid = w.active_tab_id();
                            let pid = aid
                                .and_then(|id| w.tab_tree().nodes.get(&id))
                                .and_then(|n| n.parent_id);
                            (aid, pid)
                        })
                        .unwrap_or((None, None));
                    let mut ws_fx = self.workspace.ensure_sidebar_visible(wid);
                    let add_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::AddBlankTab {
                            parent_id: sibling_parent,
                            force_private: true,
                            select: true,
                        },
                    );
                    let new_id = add_fx.affected_tab;
                    ws_fx.merge(add_fx);
                    if let (Some(nid), Some(aid)) = (new_id, active_id) {
                        let _ = self.workspace.place_sibling_after(wid, nid, aid);
                    }
                    let ch = self.chrome.entry(wid).or_default();
                    ch.sidebar_url_input.clear();
                    ch.pending_focus_url = true;
                    fx.merge(self.commit_workspace_effects(ws_fx));
                    fx.focus_requests
                        .push(ShellFocusRequest::SidebarUrlInput(wid));
                }
            }
            ShellCommand::NewWindow => {
                if !self.capabilities.multi_window {
                    return self.execute_shell_command_internal(eff_wid, ShellCommand::NewTab);
                }
                let geom = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .map(|win| WindowGeometry {
                        width: win.geometry.width.max(480.0),
                        height: win.geometry.height.max(360.0),
                        sidebar_visible: true,
                    })
                    .unwrap_or_else(|| self.default_window_geometry());
                let mut tree = TabTree::new();
                tree.bump_next_id(self.workspace.next_tab_id());
                tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                let new_wid = RuntimeWindowId::unique();
                let ws_fx = self.workspace.open_window(new_wid, tree, geom, true);
                fx.merge(self.commit_workspace_effects(ws_fx));
                self.chrome.entry(new_wid).or_default().pending_focus_url = true;
                fx.focus_requests
                    .push(ShellFocusRequest::SidebarUrlInput(new_wid));
            }
            ShellCommand::NewPrivateWindow => {
                if !self.capabilities.multi_window {
                    return self
                        .execute_shell_command_internal(eff_wid, ShellCommand::NewPrivateTab);
                }
                let geom = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .map(|win| WindowGeometry {
                        width: win.geometry.width.max(480.0),
                        height: win.geometry.height.max(360.0),
                        sidebar_visible: true,
                    })
                    .unwrap_or_else(|| self.default_window_geometry());
                let mut tree = TabTree::new_private_window();
                tree.bump_next_id(self.workspace.next_tab_id());
                tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                let new_wid = RuntimeWindowId::unique();
                let ws_fx = self.workspace.open_window(new_wid, tree, geom, true);
                fx.merge(self.commit_workspace_effects(ws_fx));
                self.chrome.entry(new_wid).or_default().pending_focus_url = true;
                fx.focus_requests
                    .push(ShellFocusRequest::SidebarUrlInput(new_wid));
            }
            ShellCommand::MoveTabToNewWindow => {
                if self.capabilities.multi_window
                    && let Some(wid) = eff_wid
                    && let Some(win) = self.workspace.window(wid)
                    && let Some(active_id) = win.active_tab_id()
                {
                    let targets = win.tab_tree().effective_target_tabs(active_id);
                    let ws_fx = if targets.len() > 1 {
                        self.workspace
                            .tear_off_subtrees(&targets, RuntimeWindowId::unique)
                    } else {
                        let target = targets.first().copied().unwrap_or(active_id);
                        self.workspace
                            .tear_off_subtree(target, RuntimeWindowId::unique)
                    };
                    if !ws_fx.opened_windows.is_empty() {
                        fx.merge(self.commit_workspace_effects(ws_fx));
                    }
                }
            }
            ShellCommand::CloseActiveTab => {
                if let Some(wid) = eff_wid
                    && let Some(win) = self.workspace.window(wid)
                    && let Some(active_id) = win.active_tab_id()
                {
                    let targets = win.tab_tree().effective_target_tabs(active_id);
                    let ws_fx = if targets.len() > 1 {
                        self.workspace.close_tabs(&targets)
                    } else {
                        let target = targets.first().copied().unwrap_or(active_id);
                        self.workspace.close_tab(target)
                    };
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::CloseChildTabs => {
                if let Some(active_id) = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self.workspace.close_child_tabs(active_id);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::CloseSubtreeDeadTabs => {
                if let Some(active_id) = eff_wid
                    .and_then(|w| self.workspace.window(w))
                    .and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self.workspace.close_subtree_dead_tabs(active_id);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::CloseWindowDeadTabs => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self.workspace.close_window_dead_tabs(wid);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::ReopenClosedTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self.workspace.reopen_closed_tab(wid, None);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::ReopenClosedWindow => {
                if self.capabilities.multi_window {
                    let ws_fx = self.workspace.reopen_closed_window(
                        eff_wid,
                        None,
                        RuntimeWindowId::unique,
                    );
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::ClearClosedHistory => {
                let ws_fx = self
                    .workspace
                    .prune_closed_history(eff_wid, HistoryPruneOp::ClearAll);
                fx.merge(self.commit_workspace_effects(ws_fx));
            }
            ShellCommand::SelectNextTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::NextVisible));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::SelectPrevTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::PrevVisible));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::TabJumpBack => {
                fx.merge(self.step_tab_jump_list_internal(eff_wid, HistoryDirection::Back, 1));
            }
            ShellCommand::TabJumpForward => {
                fx.merge(self.step_tab_jump_list_internal(eff_wid, HistoryDirection::Forward, 1));
            }
            ShellCommand::SwitchLastActiveTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::SwitchLastActiveTab);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::SwitchParentTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::Parent));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::SwitchChildTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::FirstChild));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::SwitchPrevSiblingTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::PrevSibling));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::SwitchNextSiblingTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Step(TabStep::NextSibling));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::MoveTabUp => {
                if let Some(wid) = eff_wid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::MoveUp(id)));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::MoveTabDown => {
                if let Some(wid) = eff_wid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::MoveDown(id)));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::IncreaseIndent => {
                if let Some(wid) = eff_wid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::IncreaseIndent(id)));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::DecreaseIndent => {
                if let Some(wid) = eff_wid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::DecreaseIndent(id)));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::PromoteChildTabs => {
                if let Some(wid) = eff_wid
                    && let Some(id) = self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::Arrange(TreeArrange::PromoteChildren(id)));
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::ToggleTabSelection => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::ToggleActiveTabSelection);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::SelectNextTabExtend => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::StepExtendSelection(TabStep::NextVisible),
                    );
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::SelectPrevTabExtend => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::StepExtendSelection(TabStep::PrevVisible),
                    );
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::SelectAllTabs => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::SelectAllVisibleTabs);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::ClearTabSelection => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::ClearTabSelection);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::CollapseActiveTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::CollapseOrSelectParent);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::ExpandActiveTab => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self
                        .workspace
                        .modify_tab(wid, TabModifyOp::ExpandOrSelectChild);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                }
            }
            ShellCommand::ToggleSidebar => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self.workspace.toggle_sidebar(wid);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                    fx.merge(self.notify_window_content_resized(wid));
                }
            }
            ShellCommand::ToggleContextSidebar => {
                return self.handle_context_sidebar_action(
                    eff_wid,
                    scry_core::ContextSidebarAction::ToggleOpen,
                );
            }
            ShellCommand::ToggleMinimap => {
                return self.handle_context_sidebar_action(
                    eff_wid,
                    scry_core::ContextSidebarAction::ToggleSlimRail,
                );
            }
            ShellCommand::FocusUrlInput => {
                if let Some(wid) = eff_wid {
                    let ws_fx = self.workspace.ensure_sidebar_visible(wid);
                    fx.merge(self.commit_workspace_effects(ws_fx));
                    self.chrome.entry(wid).or_default().pending_focus_url = true;
                    fx.focus_requests
                        .push(ShellFocusRequest::SidebarUrlInput(wid));
                }
            }
            ShellCommand::OpenSearch => {
                if let Some(wid) = eff_wid {
                    let active_route = self
                        .workspace
                        .window(wid)
                        .and_then(|w| w.active_tab())
                        .and_then(|t| match &t.kind {
                            ShellTabKind::View(r) => Some(r),
                            _ => None,
                        });
                    if active_route.is_some_and(|r| r.is_settings()) {
                        fx.focus_requests
                            .push(ShellFocusRequest::SettingsSearchInput { is_window: false });
                    } else if active_route.is_some_and(|r| r.is_archive()) {
                        fx.focus_requests.push(ShellFocusRequest::ArchiveSearchInput);
                    } else {
                        let ch = self.chrome.entry(wid).or_default();
                        ch.is_search_open = true;
                        ch.pending_focus_search = true;
                        fx.focus_requests
                            .push(ShellFocusRequest::BottomSearchInput(wid));
                    }
                }
            }
            ShellCommand::FindNext => return self.step_search_internal(eff_wid, true),
            ShellCommand::FindPrev => return self.step_search_internal(eff_wid, false),
            ShellCommand::RenameActiveTab => {
                if let Some(wid) = eff_wid
                    && let Some((tid, title)) = self
                        .workspace
                        .window(wid)
                        .and_then(|w| w.active_tab())
                        .map(|t| (t.id, t.title.clone()))
                {
                    let ch = self.chrome.entry(wid).or_default();
                    ch.renaming_tab = Some(tid);
                    ch.renaming_title = title;
                    ch.pending_focus_rename = true;
                    fx.focus_requests
                        .push(ShellFocusRequest::TabRenameInput(wid));
                }
            }
            ShellCommand::NavigateBack => {
                if let Some(wid) = eff_wid
                    && let Some(active_id) =
                        self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    fx.merge(self.step_tab_route_history(wid, active_id, HistoryDirection::Back));
                }
            }
            ShellCommand::NavigateForward => {
                if let Some(wid) = eff_wid
                    && let Some(active_id) =
                        self.workspace.window(wid).and_then(|w| w.active_tab_id())
                {
                    fx.merge(self.step_tab_route_history(
                        wid,
                        active_id,
                        HistoryDirection::Forward,
                    ));
                }
            }
        }
        fx
    }

    pub(super) fn toggle_watch_tab_internal(&mut self, tab_id: TabId) -> HostEffects {
        let Some((wid, _, is_priv)) = self.workspace.get_tab_with_window(tab_id) else {
            return HostEffects::none();
        };
        let Some(now_watched) = self.workspace.toggle_tab_watched(tab_id) else {
            return HostEffects::none();
        };
        let mut fx = HostEffects::none();
        if !is_priv && let Some(json) = self.workspace.to_session_json() {
            self.settings.persist_session_json(&json);
            fx.session_saved = true;
        }
        let message = if now_watched {
            if is_priv {
                "Watching tab (private tabs never emit OS notifications)"
            } else {
                "Watching tab for notifications"
            }
        } else {
            "Stopped watching tab"
        };
        let toast_tab_id = self
            .workspace
            .window(wid)
            .and_then(|w| w.active_tab_id())
            .unwrap_or(tab_id);
        self.push_tab_toast(
            toast_tab_id,
            scry_core::TabToast::info(message).with_icon(scry_core::IconId::Bell),
            Some(std::time::Duration::from_secs(2)),
        );
        fx
    }

    pub(super) fn capture_tab_kind_and_scroll(
        &mut self,
        tab_id: TabId,
    ) -> Option<(ShellTabKind<crate::route::PluginRoute>, f32)> {
        let kind = self.workspace.get_tab(tab_id)?.kind.clone();
        let scroll_y = self
            .router
            .as_mut()
            .tab_scroll_restore_y(&self.workspace, tab_id, &mut self.media)
            .unwrap_or(0.0);
        Some((kind, scroll_y))
    }

    pub(super) fn stamp_back_history_scroll_if_kind_changed(
        &mut self,
        wid: RuntimeWindowId,
        tab_id: TabId,
        prev: Option<(ShellTabKind<crate::route::PluginRoute>, f32)>,
    ) {
        if let Some((prev_kind, prev_y)) = prev
            && prev_y > 0.0
            && self
                .workspace
                .get_tab(tab_id)
                .is_some_and(|n| n.kind != prev_kind)
        {
            self.workspace
                .set_latest_history_scroll_y(wid, tab_id, false, prev_y);
        }
    }

    pub(super) fn step_tab_route_history(
        &mut self,
        wid: RuntimeWindowId,
        active_id: TabId,
        direction: HistoryDirection,
    ) -> HostEffects {
        let prev_scroll_y = self
            .router
            .as_mut()
            .tab_scroll_restore_y(&self.workspace, active_id, &mut self.media)
            .unwrap_or(0.0);
        let ws_fx = self.workspace.modify_tab(
            wid,
            TabModifyOp::StepHistory {
                tab_id: active_id,
                direction,
            },
        );
        if !ws_fx.activated_tabs.is_empty() && prev_scroll_y > 0.0 {
            self.workspace.set_latest_history_scroll_y(
                wid,
                active_id,
                direction == HistoryDirection::Back,
                prev_scroll_y,
            );
        }
        self.commit_workspace_effects(ws_fx)
    }

    /// Jumps to the next tab with unread activity, prioritizing `highlight_count > 0` before
    /// `primary_count > 0` and wrapping cleanly after the currently active tab.
    /// Strictly respects the normal vs. `PrivateWindow` privacy boundary.
    fn step_tab_jump_list_internal(
        &mut self,
        target_wid: Option<RuntimeWindowId>,
        direction: HistoryDirection,
        steps: usize,
    ) -> HostEffects {
        let Some(wid) = target_wid else {
            return HostEffects::none();
        };
        let ws_fx = self
            .workspace
            .modify_tab(wid, TabModifyOp::StepTabJumpList { direction, steps });
        self.commit_workspace_effects(ws_fx)
    }

    pub(super) fn jump_to_next_unread_tab_internal(
        &mut self,
        current_window: Option<RuntimeWindowId>,
    ) -> HostEffects {
        let cur_wid = current_window
            .or_else(|| self.workspace.focused_id())
            .or_else(|| self.workspace.window_ids().first().copied());
        let Some(cur_wid) = cur_wid else {
            return HostEffects::none();
        };
        let cur_win_is_private = self
            .workspace
            .window(cur_wid)
            .is_some_and(|w| w.is_private_window());
        let cur_active_tid = self
            .workspace
            .window(cur_wid)
            .and_then(|w| w.tab_tree().active_tab_id);

        let mut all_tabs: Vec<(RuntimeWindowId, TabId, bool, bool)> = Vec::new();
        for &wid in self.workspace.window_ids() {
            let Some(win) = self.workspace.window(wid) else {
                continue;
            };
            if win.is_private_window() != cur_win_is_private {
                continue;
            }
            let tree = win.tab_tree();
            let mut stack: Vec<TabId> = tree.root_tabs.iter().rev().copied().collect();
            while let Some(tid) = stack.pop() {
                let Some(node) = tree.nodes.get(&tid) else {
                    continue;
                };
                for &cid in node.children.iter().rev() {
                    stack.push(cid);
                }
                if !matches!(node.kind, ShellTabKind::View(_)) {
                    continue;
                }
                if !cur_win_is_private && node.is_private && wid != cur_wid {
                    continue;
                }
                let has_highlight = node.badge.highlight_count > 0;
                let has_unread = node.badge.primary_count > 0;
                all_tabs.push((wid, tid, has_highlight, has_unread));
            }
        }

        let pick_from = |want_highlight_only: bool| -> Option<(RuntimeWindowId, TabId)> {
            let matching: Vec<(RuntimeWindowId, TabId)> = all_tabs
                .iter()
                .filter(|&&(_, _, hl, un)| if want_highlight_only { hl } else { hl || un })
                .map(|&(w, t, _, _)| (w, t))
                .collect();
            if matching.is_empty() {
                return None;
            }
            if let Some(active_tid) = cur_active_tid
                && let Some(cur_pos) = all_tabs
                    .iter()
                    .position(|&(w, t, _, _)| w == cur_wid && t == active_tid)
            {
                // First matching tab strictly after current position in window/tree order.
                for &(w, t, hl, un) in all_tabs.iter().skip(cur_pos + 1) {
                    if (want_highlight_only && hl) || (!want_highlight_only && (hl || un)) {
                        return Some((w, t));
                    }
                }
                // Wrap around to the earliest matching tab (skipping current if another exists).
                for &(w, t) in &matching {
                    if w != cur_wid || t != active_tid {
                        return Some((w, t));
                    }
                }
                // Only matching tab is the already-active tab: return None so the highlight pass
                // falls through to general unread tabs instead of stalling on the current tab.
                return None;
            }
            matching.first().copied()
        };

        let Some((target_wid, target_tid)) = pick_from(true).or_else(|| pick_from(false)) else {
            return HostEffects::none();
        };
        let mut ws_fx = scry_core::WorkspaceEffects::default();
        ws_fx.merge(self.workspace.focus_window(target_wid));
        ws_fx.merge(
            self.workspace
                .modify_tab(target_wid, TabModifyOp::Select(target_tid)),
        );
        self.commit_workspace_effects(ws_fx)
    }

    pub(super) fn execute_close_overlay_internal(
        &mut self,
        target_wid: Option<RuntimeWindowId>,
        is_input_focused: bool,
    ) -> HostEffects {
        if self.settings.has_pending_key_sequence() || !self.key_seq_state.pending.is_empty() {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            return HostEffects::none();
        }
        if target_wid.map_or(self.active_modal.is_open(), |wid| {
            self.active_modal.window_id() == Some(wid)
        }) {
            return self.close_active_modal_internal();
        }
        if let Some(wid) = target_wid
            && let Some(ch) = self.chrome.get_mut(&wid)
        {
            if ch.renaming_tab.is_some() {
                ch.renaming_tab = None;
                ch.renaming_title.clear();
                return HostEffects::none();
            }
            if ch.context_menu_tab.is_some() {
                ch.context_menu_tab = None;
                return HostEffects::none();
            }
            if ch.is_history_open {
                ch.is_history_open = false;
                return HostEffects::none();
            }
            if ch.is_search_open {
                return self.close_search_internal(wid);
            }
        }
        if let Some(wid) = target_wid.or_else(|| self.workspace.focused_id())
            && self
                .workspace
                .window(wid)
                .is_some_and(|win| win.tab_tree().has_tab_selection())
        {
            let ws_fx = self
                .workspace
                .modify_tab(wid, TabModifyOp::ClearTabSelection);
            return self.commit_workspace_effects(ws_fx);
        }
        let is_archive_tab = target_wid
            .and_then(|w| self.workspace.window(w))
            .or_else(|| self.workspace.focused_window())
            .and_then(|w| w.active_tab())
            .is_some_and(|t| matches!(&t.kind, ShellTabKind::View(r) if r.is_archive()));
        if is_archive_tab && self.archive_explorer.pending_delete.is_some() {
            self.archive_explorer.pending_delete = None;
            return HostEffects::none();
        }
        let is_settings_tab = target_wid
            .and_then(|w| self.workspace.window(w))
            .or_else(|| self.workspace.focused_window())
            .and_then(|w| w.active_tab())
            .is_some_and(|t| matches!(&t.kind, ShellTabKind::View(r) if r.is_settings()));
        if is_settings_tab && self.settings.handle_settings_escape(false) {
            let mut fx = HostEffects::none();
            if is_input_focused {
                fx.focus_requests.push(ShellFocusRequest::Unfocus);
            }
            return fx;
        }
        if !is_settings_tab && self.settings.cancel_pending_reset() {
            return HostEffects::none();
        }

        let is_standalone = self.settings.profile().is_standalone;
        let active_tab = target_wid
            .and_then(|w| self.workspace.window(w))
            .or_else(|| self.workspace.focused_window())
            .and_then(|w| w.active_tab_id());

        if !is_input_focused {
            let is_focused_win = target_wid == self.workspace.focused_id();
            let target_tree = target_wid
                .and_then(|w| self.workspace.window(w).map(|win| win.tab_tree()))
                .or_else(|| self.workspace.focused_window().map(|w| w.tab_tree()));
            let can_detach = self.can_detach_panels();
            let mut candidates: Vec<LogicalPanelId> = self
                .dockable_panels
                .iter()
                .filter(|(id, st)| {
                    if !st.is_open || (st.is_detached && can_detach) {
                        return false;
                    }
                    let visible_here = if let Some(tid) = id.tab_id {
                        active_tab == Some(tid)
                    } else if let Some(ptid) = st.pinned_tab_id {
                        target_tree.is_some_and(|t| t.nodes.contains_key(&ptid))
                    } else {
                        is_focused_win
                    };
                    visible_here
                        && self.router.as_ref().is_plugin_panel_active(
                            &self.workspace,
                            &id.plugin_id,
                            &id.panel_key,
                            id.tab_id.or(st.pinned_tab_id).or(active_tab),
                            &self.media,
                            &self.settings,
                            is_standalone,
                        )
                })
                .map(|(id, _)| id.clone())
                .collect();
            candidates.sort_by(|a, b| {
                (&a.plugin_id, &a.panel_key, a.tab_id).cmp(&(&b.plugin_id, &b.panel_key, b.tab_id))
            });
            if let Some(panel_id) = candidates.pop() {
                return self.close_dockable_panel_internal(&panel_id, true);
            }
        }

        let ctx = self.make_plugin_update_ctx(target_wid);
        let active_pid = target_wid
            .and_then(|w| self.workspace.window(w))
            .or_else(|| self.workspace.focused_window())
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
            .map(str::to_string);
        if let Some(ref pid) = active_pid
            && let Some(pout) = self.router.as_mut().dispatch_input(
                &self.workspace,
                pid,
                ctx,
                &mut self.media,
                PluginInputEvent::CloseOverlay { is_input_focused },
            )
        {
            let mut fx = HostEffects::none();
            fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                plugin_id: pid.clone(),
                ctx,
                scroll_intents: pout.scroll_intents.clone(),
            });
            fx.merge(self.apply_plugin_outcome_internal(Some(pid), pout));
            return fx;
        }
        let pids: Vec<&'static str> = self.router.as_ref().registered_ids();
        for reg_pid in pids {
            if active_pid.as_deref() == Some(reg_pid) {
                continue;
            }
            if !self
                .router
                .as_ref()
                .is_plugin_enabled(reg_pid, &self.settings, is_standalone)
            {
                continue;
            }
            if let Some(pout) = self.router.as_mut().dispatch_input(
                &self.workspace,
                reg_pid,
                ctx,
                &mut self.media,
                PluginInputEvent::CloseOverlay { is_input_focused },
            ) {
                let mut fx = HostEffects::none();
                fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                    plugin_id: reg_pid.to_string(),
                    ctx,
                    scroll_intents: pout.scroll_intents.clone(),
                });
                fx.merge(self.apply_plugin_outcome_internal(Some(reg_pid), pout));
                return fx;
            }
        }
        let mut fx = HostEffects::none();
        fx.focus_requests.push(ShellFocusRequest::Unfocus);
        fx
    }

    /// Handles Pre-Stage-1 keyboard input for the currently active exclusive modal overlay
    /// (`ActiveModal::MediaLightbox` or `ActiveModal::QuickSwitcher`), strictly scoped to
    /// the modal's owning window. Resolves user-configured `SavedMedia` chords from
    /// `SettingsController::compiled_stream_keybinds()` instead of hardcoding them.
    fn handle_active_modal_key_pressed(
        &mut self,
        eff_wid: Option<RuntimeWindowId>,
        input: &KeyPressInput,
    ) -> Option<HostEffects> {
        use crate::shell_core::{ActiveModal, MediaLightboxAction, QuickSwitcherAction};
        use scry_core::{
            CardMediaTileKind, DomainKey, DomainNamedKey, KeySequenceScope, KeySequenceState,
            STREAM_ACTION_SAVE_FOCUSED_MEDIA, STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS,
            SequenceMatchOutcome,
        };

        match self.active_modal {
            ActiveModal::None => None,
            ActiveModal::MediaLightbox(mwid) if eff_wid == Some(mwid) => {
                let mut fx = HostEffects::none();
                let mods = input.modifiers();
                let is_video = self
                    .media_lightbox
                    .current_item()
                    .is_some_and(|it| it.kind == CardMediaTileKind::Video);

                // First check user-configured SavedMedia keybinds from SharedKeybind registry.
                let mut scratch_seq = KeySequenceState::default();
                let stream_match = self
                    .settings
                    .compiled_stream_keybinds()
                    .match_input_scoped(&KeySequenceScope::SharedStream, input, false, &mut scratch_seq);
                let action = match stream_match {
                    SequenceMatchOutcome::Matched(ref id)
                        if id == STREAM_ACTION_SAVE_FOCUSED_MEDIA =>
                    {
                        Some(MediaLightboxAction::SaveQuick)
                    }
                    SequenceMatchOutcome::Matched(ref id)
                        if id == STREAM_ACTION_SAVE_FOCUSED_MEDIA_AS =>
                    {
                        Some(MediaLightboxAction::SaveAs)
                    }
                    SequenceMatchOutcome::Matched(ref id)
                        if id == scry_core::STREAM_ACTION_OPEN_LIGHTBOX =>
                    {
                        Some(MediaLightboxAction::Close)
                    }
                    SequenceMatchOutcome::Matched(ref id)
                        if id == scry_core::STREAM_ACTION_COPY_URL =>
                    {
                        if let Some(url) = self
                            .media_lightbox
                            .current_item()
                            .and_then(|it| it.external_url.clone())
                        {
                            fx.clipboard_writes.push(crate::ClipboardPayload::Text(url));
                            self.media_lightbox.status =
                                Some(crate::LightboxStatus::success("Copied URL"));
                            if let Some(tid) = self
                                .media_lightbox
                                .window_id
                                .and_then(|w| self.workspace.window(w))
                                .and_then(|w| w.active_tab_id())
                            {
                                self.push_tab_toast(
                                    tid,
                                    scry_core::TabToast::success("Copied URL"),
                                    Some(std::time::Duration::from_secs(2)),
                                );
                            }
                        } else {
                            self.media_lightbox.status =
                                Some(crate::LightboxStatus::info("No URL to copy"));
                        }
                        None
                    }
                    SequenceMatchOutcome::Matched(ref id)
                        if id == scry_core::STREAM_ACTION_COPY_MEDIA =>
                    {
                        if let Some(item) = self.media_lightbox.current_item().cloned() {
                            let active_tid = self
                                .media_lightbox
                                .window_id
                                .and_then(|w| self.workspace.window(w))
                                .and_then(|w| w.active_tab_id());
                            match &item.media_key {
                                scry_core::MediaKey::Disk(p) => {
                                    fx.clipboard_writes
                                        .push(crate::ClipboardPayload::Files(vec![p.clone()]));
                                    self.media_lightbox.status =
                                        Some(crate::LightboxStatus::success("Copied media"));
                                    if let Some(tid) = active_tid {
                                        self.push_tab_toast(
                                            tid,
                                            scry_core::TabToast::success("Copied media"),
                                            Some(std::time::Duration::from_secs(2)),
                                        );
                                    }
                                }
                                scry_core::MediaKey::Ephemeral(_) => {
                                    if let Some(url) = item.external_url.clone() {
                                        fx.clipboard_writes
                                            .push(crate::ClipboardPayload::Text(url));
                                        self.media_lightbox.status = Some(
                                            crate::LightboxStatus::success("Copied media URL"),
                                        );
                                        if let Some(tid) = active_tid {
                                            self.push_tab_toast(
                                                tid,
                                                scry_core::TabToast::success("Copied media URL"),
                                                Some(std::time::Duration::from_secs(2)),
                                            );
                                        }
                                    } else {
                                        self.media_lightbox.status =
                                            Some(crate::LightboxStatus::info("No media to copy"));
                                    }
                                }
                            }
                        }
                        None
                    }
                    _ => match &input.key {
                        DomainKey::Named(DomainNamedKey::Escape) => {
                            Some(MediaLightboxAction::Close)
                        }
                        DomainKey::Named(DomainNamedKey::ArrowRight) => {
                            Some(MediaLightboxAction::Next)
                        }
                        DomainKey::Named(DomainNamedKey::ArrowLeft) => {
                            Some(MediaLightboxAction::Prev)
                        }
                        DomainKey::Named(DomainNamedKey::Enter) if is_video => {
                            Some(MediaLightboxAction::OpenExternalVideo)
                        }
                        DomainKey::Character(c)
                            if !mods.ctrl && !mods.alt && !mods.command() =>
                        {
                            match (c.as_str(), mods.shift) {
                                ("l" | "j", false) | ("}", _) | ("]", true) => {
                                    Some(MediaLightboxAction::Next)
                                }
                                ("h" | "k", false) | ("{", _) | ("[", true) => {
                                    Some(MediaLightboxAction::Prev)
                                }
                                ("z", false) => Some(MediaLightboxAction::ToggleZoom),
                                ("+" | "=", _) => Some(MediaLightboxAction::ZoomIn),
                                ("-", false) => Some(MediaLightboxAction::ZoomOut),
                                ("0", false) => Some(MediaLightboxAction::ResetZoom),
                                ("f", false) if self.media_lightbox.len() > 1 => {
                                    Some(MediaLightboxAction::ToggleFilmstrip)
                                }
                                ("O", _) | ("o", true) if is_video => {
                                    Some(MediaLightboxAction::OpenExternalVideo)
                                }
                                _ => None,
                            }
                        }
                        _ => None,
                    },
                };
                if let Some(act) = action {
                    fx.merge(self.handle_media_lightbox_action(eff_wid, act));
                }
                fx.key_consumed = true;
                Some(fx)
            }
            ActiveModal::QuickSwitcher(qwid) if eff_wid == Some(qwid) => {
                let mut fx = HostEffects::none();
                let handled = match &input.key {
                    DomainKey::Named(DomainNamedKey::Escape) => {
                        fx.merge(self.close_quick_switcher_internal());
                        true
                    }
                    DomainKey::Named(DomainNamedKey::ArrowDown) => {
                        fx.merge(self.handle_quick_switcher_action(
                            eff_wid,
                            QuickSwitcherAction::StepNext,
                        ));
                        true
                    }
                    DomainKey::Named(DomainNamedKey::ArrowUp) => {
                        fx.merge(self.handle_quick_switcher_action(
                            eff_wid,
                            QuickSwitcherAction::StepPrev,
                        ));
                        true
                    }
                    DomainKey::Named(DomainNamedKey::PageDown) => {
                        fx.merge(self.handle_quick_switcher_action(
                            eff_wid,
                            QuickSwitcherAction::PageDown,
                        ));
                        true
                    }
                    DomainKey::Named(DomainNamedKey::PageUp) => {
                        fx.merge(self.handle_quick_switcher_action(
                            eff_wid,
                            QuickSwitcherAction::PageUp,
                        ));
                        true
                    }
                    DomainKey::Named(DomainNamedKey::Enter) => {
                        fx.merge(self.handle_quick_switcher_action(
                            eff_wid,
                            QuickSwitcherAction::Activate(None),
                        ));
                        true
                    }
                    DomainKey::Character(c) if input.modifiers().ctrl && !input.modifiers().alt => {
                        if c.eq_ignore_ascii_case("n") {
                            fx.merge(self.handle_quick_switcher_action(
                                eff_wid,
                                QuickSwitcherAction::StepNext,
                            ));
                            true
                        } else if c.eq_ignore_ascii_case("p") {
                            fx.merge(self.handle_quick_switcher_action(
                                eff_wid,
                                QuickSwitcherAction::StepPrev,
                            ));
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                };
                if handled {
                    fx.key_consumed = true;
                }
                // Always return Some(fx) for the modal's owning window so typed text reaches the
                // focused QuickSwitcher TextEdit without leaking to plugins.
                Some(fx)
            }
            ActiveModal::OpenTabsSearch(owid) if eff_wid == Some(owid) => {
                let mut fx = HostEffects::none();
                let handled = match &input.key {
                    DomainKey::Named(DomainNamedKey::Escape) => {
                        fx.merge(self.close_open_tabs_search_internal());
                        true
                    }
                    DomainKey::Named(DomainNamedKey::ArrowDown) => {
                        fx.merge(self.handle_open_tabs_search_action(
                            eff_wid,
                            crate::shell_core::OpenTabsSearchAction::StepNext,
                        ));
                        true
                    }
                    DomainKey::Named(DomainNamedKey::ArrowUp) => {
                        fx.merge(self.handle_open_tabs_search_action(
                            eff_wid,
                            crate::shell_core::OpenTabsSearchAction::StepPrev,
                        ));
                        true
                    }
                    DomainKey::Named(DomainNamedKey::PageDown) => {
                        fx.merge(self.handle_open_tabs_search_action(
                            eff_wid,
                            crate::shell_core::OpenTabsSearchAction::PageDown,
                        ));
                        true
                    }
                    DomainKey::Named(DomainNamedKey::PageUp) => {
                        fx.merge(self.handle_open_tabs_search_action(
                            eff_wid,
                            crate::shell_core::OpenTabsSearchAction::PageUp,
                        ));
                        true
                    }
                    DomainKey::Named(DomainNamedKey::Enter) => {
                        fx.merge(self.handle_open_tabs_search_action(
                            eff_wid,
                            crate::shell_core::OpenTabsSearchAction::Activate(None),
                        ));
                        true
                    }
                    DomainKey::Character(c) if input.modifiers().ctrl && !input.modifiers().alt => {
                        if c.eq_ignore_ascii_case("n") {
                            fx.merge(self.handle_open_tabs_search_action(
                                eff_wid,
                                crate::shell_core::OpenTabsSearchAction::StepNext,
                            ));
                            true
                        } else if c.eq_ignore_ascii_case("p") {
                            fx.merge(self.handle_open_tabs_search_action(
                                eff_wid,
                                crate::shell_core::OpenTabsSearchAction::StepPrev,
                            ));
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                };
                if handled {
                    fx.key_consumed = true;
                }
                Some(fx)
            }
            ActiveModal::KeybindHelp(kwid) if eff_wid == Some(kwid) => {
                let mut fx = HostEffects::none();
                let is_escape = matches!(&input.key, DomainKey::Named(DomainNamedKey::Escape));
                let is_rebound_toggle = !is_escape && {
                    let mut scratch_seq = scry_core::KeySequenceState::default();
                    matches!(
                        self.settings
                            .compiled_keybinds()
                            .match_input(input, true, &mut scratch_seq),
                        scry_core::SequenceMatchOutcome::Matched(ShellCommand::ToggleKeybindHelp)
                    )
                };
                if is_escape || is_rebound_toggle {
                    fx.merge(self.close_keybind_help_internal());
                    fx.key_consumed = true;
                }
                // Always return Some(fx) for the modal's owning window so typed filter text
                // reaches the focused search input without leaking to plugins.
                Some(fx)
            }
            ActiveModal::HintMode(hwid) if eff_wid == Some(hwid) => {
                Some(self.handle_hint_mode_key_pressed(eff_wid, input))
            }
            // Key pressed in a different window: do not hijack non-modal windows.
            _ => None,
        }
    }

    pub(super) fn handle_key_pressed_internal(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        self.current_modifiers = input.modifiers();

        if let Some(wid) = window_id
            && self.workspace.contains_window(wid)
            && self.workspace.focused_id() != Some(wid)
        {
            let ws_fx = self.workspace.focus_window(wid);
            fx.merge(self.commit_workspace_effects(ws_fx));
        }

        if self.settings.is_recording_keybind() {
            let sout = self
                .settings
                .handle_recording_key_input(input, &mut self.router);
            fx.merge(self.apply_settings_outcome_internal(sout));
            fx.key_consumed = true;
            return fx;
        }

        let eff_wid = resolve_target_window(&self.workspace, window_id);
        let is_settings_tab = eff_wid
            .and_then(|w| self.workspace.window(w))
            .and_then(|w| w.active_tab())
            .is_some_and(|t| matches!(&t.kind, ShellTabKind::View(r) if r.is_settings()));
        let is_f = matches!(&input.key, DomainKey::Character(s) if s.eq_ignore_ascii_case("f"))
            || input.code == DomainKeyCode::KeyF;
        if is_settings_tab && (input.ctrl || input.command) && !input.alt && !input.shift && is_f {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            self.count_prefix.clear();
            fx.focus_requests
                .push(ShellFocusRequest::SettingsSearchInput { is_window: false });
            fx.key_consumed = true;
            return fx;
        }
        let ctx = self.make_plugin_update_ctx(eff_wid);

        let active_pid = eff_wid
            .and_then(|w| self.workspace.window(w))
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
            .map(str::to_string);
        let open_panel_pids = self.docked_panel_plugin_ids_in_window(eff_wid, active_pid.as_deref());
        let custom_control_focused = active_pid.as_deref().is_some_and(|pid| {
            self.router.as_ref().has_focused_custom_control(
                &self.workspace,
                pid,
                ctx.active_tab,
                &self.media,
            )
        }) || open_panel_pids.iter().any(|pid| {
            self.router.as_ref().has_focused_custom_control(
                &self.workspace,
                pid,
                ctx.active_tab,
                &self.media,
            )
        });

        // Pre-Stage-1 exclusive modal overlay key interception (MediaLightbox / QuickSwitcher),
        // strictly scoped to the modal's owning window so other windows are never hijacked.
        if let Some(modal_fx) = self.handle_active_modal_key_pressed(eff_wid, &input) {
            self.count_prefix.clear();
            fx.merge(modal_fx);
            return fx;
        }

        let input_blocks_count = is_input_focused || custom_control_focused;
        if input_blocks_count {
            self.count_prefix.clear();
        } else if !self.settings.has_pending_key_sequence()
            && self.key_seq_state.pending.is_empty()
            && !eff_wid.and_then(|w| self.chrome.get(&w)).is_some_and(|c| {
                c.renaming_tab.is_some() || c.context_menu_tab.is_some() || c.is_history_open
            })
            && self.count_prefix.try_consume_key(&input)
        {
            fx.key_consumed = true;
            return fx;
        }

        // Stage 1: Global ShellCommand evaluation (evaluated BEFORE plugin RawKeyPress)
        let (had_shell_prefix, shell_match) = self
            .settings
            .match_shell_input(&input, input_blocks_count);
        match shell_match {
            SequenceMatchOutcome::Matched(cmd) => {
                if matches!(cmd, ShellCommand::CloseOverlay) {
                    if had_shell_prefix
                        || !self.key_seq_state.pending.is_empty()
                        || !self.count_prefix.is_empty()
                    {
                        self.settings.clear_key_sequence();
                        self.key_seq_state.clear();
                        self.count_prefix.clear();
                        fx.key_consumed = true;
                        return fx;
                    }
                    self.settings.clear_key_sequence();
                    self.key_seq_state.clear();
                    self.count_prefix.clear();
                    fx.merge(self.execute_close_overlay_internal(
                        eff_wid,
                        input_blocks_count,
                    ));
                } else {
                    self.settings.clear_key_sequence();
                    self.key_seq_state.clear();
                    let count = self.count_prefix.take().unwrap_or(1).max(1);
                    if matches!(cmd, ShellCommand::TabJumpBack | ShellCommand::TabJumpForward) {
                        let direction = if cmd == ShellCommand::TabJumpBack {
                            HistoryDirection::Back
                        } else {
                            HistoryDirection::Forward
                        };
                        fx.merge(self.step_tab_jump_list_internal(
                            eff_wid,
                            direction,
                            count as usize,
                        ));
                    } else if matches!(
                        cmd,
                        ShellCommand::SelectNextTab
                            | ShellCommand::SelectPrevTab
                            | ShellCommand::SwitchNextSiblingTab
                            | ShellCommand::SwitchPrevSiblingTab
                            | ShellCommand::FindNext
                            | ShellCommand::FindPrev
                    ) {
                        let bounded = count.min(1_000);
                        for _ in 0..bounded {
                            fx.merge(self.execute_shell_command_internal(eff_wid, cmd));
                        }
                    } else {
                        fx.merge(self.execute_shell_command_internal(eff_wid, cmd));
                    }
                }
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::PendingPrefix => {
                self.key_seq_state.clear();
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::None => {}
        }

        // Stage 2: Modal / Composer RawKeyPress arbitration
        if let Some(ref pid) = active_pid
            && let Some(pout) = self.router.as_mut().dispatch_input(
                &self.workspace,
                pid,
                ctx,
                &mut self.media,
                PluginInputEvent::RawKeyPress {
                    input: input.clone(),
                    is_input_focused,
                },
            )
        {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            self.count_prefix.clear();
            fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                plugin_id: pid.clone(),
                ctx,
                scroll_intents: pout.scroll_intents.clone(),
            });
            fx.merge(self.apply_plugin_outcome_internal(Some(pid), pout));
            fx.key_consumed = true;
            return fx;
        }

        for panel_pid in &open_panel_pids {
            if let Some(pout) = self.router.as_mut().dispatch_input(
                &self.workspace,
                panel_pid,
                ctx,
                &mut self.media,
                PluginInputEvent::RawKeyPress {
                    input: input.clone(),
                    is_input_focused,
                },
            ) {
                self.settings.clear_key_sequence();
                self.key_seq_state.clear();
                self.count_prefix.clear();
                fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                    plugin_id: panel_pid.clone(),
                    ctx,
                    scroll_intents: pout.scroll_intents.clone(),
                });
                fx.merge(self.apply_plugin_outcome_internal(Some(panel_pid), pout));
                fx.key_consumed = true;
                return fx;
            }
        }

        let has_modal = eff_wid.and_then(|w| self.chrome.get(&w)).is_some_and(|c| {
            c.renaming_tab.is_some() || c.context_menu_tab.is_some() || c.is_history_open
        });

        #[derive(Clone)]
        enum DispatchStage {
            PanelSpecific { plugin_id: String, panel_key: String },
            SharedAnyPanel { plugin_id: String },
            UnifiedFeed { container_id: TabId },
            ArchiveTab,
            PluginTab { plugin_id: String },
            SharedStreamTab { plugin_id: String },
        }

        impl DispatchStage {
            fn sequence_scope(&self) -> KeySequenceScope {
                match self {
                    Self::PanelSpecific {
                        plugin_id,
                        panel_key,
                    } => KeySequenceScope::PluginPanel {
                        plugin_id: plugin_id.clone(),
                        panel_key: panel_key.clone(),
                        detached: false,
                    },
                    Self::SharedAnyPanel { .. } => KeySequenceScope::SharedPanel,
                    Self::UnifiedFeed { .. } | Self::ArchiveTab => KeySequenceScope::UnifiedFeed,
                    Self::PluginTab { plugin_id } => KeySequenceScope::PluginTab(plugin_id.clone()),
                    Self::SharedStreamTab { .. } => KeySequenceScope::SharedStream,
                }
            }
        }

        let mut stages: Vec<DispatchStage> = Vec::new();
        let open_panels = self.docked_open_panels_in_window(eff_wid, active_pid.as_deref());
        // Stage 3: Open DockablePanel PanelKeybinds (`Panel(panel_key)` then `AnyOpenPanel`)
        for (panel_pid, panel_key) in &open_panels {
            stages.push(DispatchStage::PanelSpecific {
                plugin_id: panel_pid.clone(),
                panel_key: panel_key.clone(),
            });
        }
        if let Some((shared_panel_pid, _)) = open_panels.iter().find(|(pid, _)| {
            self.router
                .as_ref()
                .plugin_supports_shared_stream_keybinds(pid)
        }) {
            stages.push(DispatchStage::SharedAnyPanel {
                plugin_id: shared_panel_pid.clone(),
            });
        }
        // Stage 4: Active Tab Surface (`UnifiedFeed`, `ArchiveTab`, OR active plugin `Tab` -> `SharedKeybind` `Tab`)
        let active_is_archive = eff_wid
            .and_then(|w| self.workspace.window(w))
            .and_then(|w| w.active_tab())
            .is_some_and(|n| matches!(&n.kind, ShellTabKind::View(r) if r.is_archive()));
        if active_is_archive && !has_modal {
            stages.push(DispatchStage::ArchiveTab);
        } else if active_pid.is_none()
            && !has_modal
            && let Some(cid) = self.active_unified_feed_container(eff_wid)
        {
            stages.push(DispatchStage::UnifiedFeed { container_id: cid });
        } else if let Some(ref pid) = active_pid {
            stages.push(DispatchStage::PluginTab {
                plugin_id: pid.clone(),
            });
            if self
                .router
                .as_ref()
                .plugin_supports_shared_stream_keybinds(pid)
            {
                stages.push(DispatchStage::SharedStreamTab {
                    plugin_id: pid.clone(),
                });
            }
        }

        let eval_stage = |this: &Self,
                          stage: &DispatchStage,
                          seq_state: &mut KeySequenceState|
         -> SequenceMatchOutcome {
            let scope = stage.sequence_scope();
            match stage {
                DispatchStage::PanelSpecific {
                    plugin_id,
                    panel_key,
                } => this
                    .router
                    .as_ref()
                    .compiled_panel_keybinds_for(plugin_id, panel_key)
                    .map_or(SequenceMatchOutcome::None, |c| {
                        c.match_input_scoped(&scope, &input, is_input_focused, seq_state)
                    }),
                DispatchStage::SharedAnyPanel { .. } => this
                    .settings
                    .compiled_shared_panel_keybinds()
                    .match_input_scoped(&scope, &input, is_input_focused, seq_state),
                DispatchStage::UnifiedFeed { .. }
                | DispatchStage::ArchiveTab
                | DispatchStage::SharedStreamTab { .. } => this
                    .settings
                    .compiled_stream_keybinds()
                    .match_input_scoped(&scope, &input, is_input_focused, seq_state),
                DispatchStage::PluginTab { plugin_id } => this
                    .router
                    .as_ref()
                    .compiled_tab_keybinds_for(plugin_id)
                    .map_or(SequenceMatchOutcome::None, |c| {
                        c.match_input_scoped(&scope, &input, is_input_focused, seq_state)
                    }),
            }
        };

        let execute_matched = |this: &mut Self,
                               stage: &DispatchStage,
                               action_id: String,
                               count: Option<u32>|
         -> HostEffects {
            match stage {
                DispatchStage::UnifiedFeed { container_id } => this
                    .handle_unified_feed_stream_action_with_count_internal(
                        *container_id,
                        &action_id,
                        count,
                    ),
                DispatchStage::ArchiveTab => this
                    .handle_archive_explorer_stream_action_with_count(eff_wid, &action_id, count),
                DispatchStage::SharedAnyPanel { plugin_id }
                | DispatchStage::SharedStreamTab { plugin_id }
                    if matches!(
                        action_id.as_str(),
                        STREAM_ACTION_SCREENSHOT_SELECTED
                            | STREAM_ACTION_SCREENSHOT_STREAM
                            | STREAM_ACTION_SCREENSHOT_SAVE_AS
                    ) =>
                {
                    let Some(tid) = ctx.active_tab else {
                        return HostEffects::none();
                    };
                    match action_id.as_str() {
                        STREAM_ACTION_SCREENSHOT_SELECTED => this.start_tab_screenshot_internal(
                            tid,
                            ScreenshotCaptureScope::SelectedOrFocused,
                            None,
                            Some(plugin_id),
                        ),
                        STREAM_ACTION_SCREENSHOT_STREAM => this.start_tab_screenshot_internal(
                            tid,
                            ScreenshotCaptureScope::FullStream,
                            None,
                            Some(plugin_id),
                        ),
                        STREAM_ACTION_SCREENSHOT_SAVE_AS => {
                            this.start_save_screenshot_as_internal(tid, Some(plugin_id))
                        }
                        _ => HostEffects::none(),
                    }
                }
                DispatchStage::PanelSpecific { plugin_id, .. }
                | DispatchStage::SharedAnyPanel { plugin_id }
                | DispatchStage::PluginTab { plugin_id }
                | DispatchStage::SharedStreamTab { plugin_id } => {
                    let event = match count {
                        Some(n) => PluginEvent::CountedKeybindAction {
                            action_id,
                            count: n,
                        },
                        None => PluginEvent::KeybindAction(action_id),
                    };
                    this.dispatch_plugin_event_and_record(plugin_id, ctx, event)
                }
            }
        };

        // Continue any active multi-chord prefix in its originating stage first
        if !self.key_seq_state.pending.is_empty() {
            let pending_scope = self.key_seq_state.scope.clone();
            if let Some(pending_stage) = stages
                .iter()
                .find(|s| Some(s.sequence_scope()) == pending_scope)
                .cloned()
            {
                let mut seq_copy = self.key_seq_state.clone();
                let outcome = eval_stage(self, &pending_stage, &mut seq_copy);
                self.key_seq_state = seq_copy;
                match outcome {
                    SequenceMatchOutcome::Matched(action_id) => {
                        self.key_seq_state.clear();
                        let count = self.count_prefix.take();
                        fx.merge(execute_matched(self, &pending_stage, action_id, count));
                        fx.key_consumed = true;
                        return fx;
                    }
                    SequenceMatchOutcome::PendingPrefix => {
                        fx.key_consumed = true;
                        return fx;
                    }
                    SequenceMatchOutcome::None => {
                        self.key_seq_state.clear();
                    }
                }
            } else {
                self.key_seq_state.clear();
            }
        }

        for stage in &stages {
            let mut local_seq = KeySequenceState::default();
            match eval_stage(self, stage, &mut local_seq) {
                SequenceMatchOutcome::Matched(action_id) => {
                    self.key_seq_state.clear();
                    let count = self.count_prefix.take();
                    fx.merge(execute_matched(self, stage, action_id, count));
                    fx.key_consumed = true;
                    return fx;
                }
                SequenceMatchOutcome::PendingPrefix => {
                    self.key_seq_state = local_seq;
                    fx.key_consumed = true;
                    return fx;
                }
                SequenceMatchOutcome::None => {}
            }
        }

        if !is_input_focused && !has_modal {
            let mods = input.modifiers();
            if active_is_archive {
                let archive_act: Option<Vec<crate::ArchiveExplorerAction>> =
                    match (&input.key, mods.ctrl, mods.alt, mods.shift, mods.command()) {
                        (DomainKey::Character(c), false, false, false, false)
                            if c == "[" || c == "]" =>
                        {
                            self.archive_explorer
                                .cycle_plugin_filter(c == "]")
                                .map(|next| vec![crate::ArchiveExplorerAction::SetPluginFilter(next)])
                        }
                        (DomainKey::Character(c), false, false, false, false) if c == "v" => {
                            Some(vec![crate::ArchiveExplorerAction::ToggleSearchBodies])
                        }
                        (DomainKey::Character(c), false, false, false, false) if c == "s" => {
                            Some(vec![crate::ArchiveExplorerAction::CycleSortOrder])
                        }
                        (DomainKey::Character(c), false, false, true, false)
                            if c == "{" || c == "}" =>
                        {
                            self.archive_explorer
                                .cycle_site_filter(c == "}")
                                .map(|next| vec![crate::ArchiveExplorerAction::SetSiteFilter(next)])
                        }
                        (DomainKey::Character(c), false, true, false, false)
                            if c == "[" || c == "]" =>
                        {
                            self.archive_explorer
                                .cycle_container_filter(c == "]")
                                .map(|next| {
                                    vec![crate::ArchiveExplorerAction::SetContainerFilter(next)]
                                })
                        }
                        (DomainKey::Character(c), false, true, false, false)
                            if c.eq_ignore_ascii_case("r") =>
                        {
                            Some(
                                self.archive_explorer
                                    .rescan_target_plugins()
                                    .into_iter()
                                    .map(|pid| crate::ArchiveExplorerAction::RescanPlugin {
                                        plugin_id: pid,
                                        clean_rebuild: false,
                                    })
                                    .collect(),
                            )
                        }
                        _ => None,
                    };
                if let Some(actions) = archive_act {
                    for act in actions {
                        fx.merge(self.handle_archive_explorer_action(eff_wid, act));
                    }
                    self.count_prefix.clear();
                    fx.key_consumed = true;
                    return fx;
                }
            } else if let Some(wid) = eff_wid
                && let Some((container_id, current_mode)) = self
                    .workspace
                    .window(wid)
                    .and_then(|w| w.active_tab())
                    .filter(|t| matches!(t.kind, ShellTabKind::Container))
                    .map(|t| (t.id, t.container_view_mode))
            {
                match (&input.key, mods.ctrl, mods.alt, mods.shift, mods.command()) {
                    (DomainKey::Character(c), false, false, false, false) if c == "v" => {
                        let next_mode = match current_mode {
                            scry_core::ContainerViewMode::Auto => {
                                scry_core::ContainerViewMode::PluginMerged
                            }
                            scry_core::ContainerViewMode::PluginMerged => {
                                scry_core::ContainerViewMode::UnifiedFeed
                            }
                            scry_core::ContainerViewMode::UnifiedFeed => {
                                scry_core::ContainerViewMode::FolderOverview
                            }
                            scry_core::ContainerViewMode::FolderOverview => {
                                scry_core::ContainerViewMode::Auto
                            }
                        };
                        fx.merge(self.dispatch(crate::ShellAction::SetContainerViewMode {
                            container_id,
                            mode: next_mode,
                        }));
                        self.count_prefix.clear();
                        fx.key_consumed = true;
                        return fx;
                    }
                    (DomainKey::Character(c), false, false, false, false)
                        if c == "s" && self.active_unified_feed_container(eff_wid).is_some() =>
                    {
                        let _ = self.settings.toggle_feed_sort_order();
                        self.count_prefix.clear();
                        fx.key_consumed = true;
                        return fx;
                    }
                    _ => {}
                }
            }
        }

        if stages.is_empty() {
            self.key_seq_state.clear();
        }
        self.count_prefix.clear();

        fx
    }

    pub(super) fn handle_detached_panel_key_internal(
        &mut self,
        panel_id: LogicalPanelId,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        self.current_modifiers = input.modifiers();

        if self.settings.is_recording_keybind() {
            let sout = self
                .settings
                .handle_recording_key_input(input, &mut self.router);
            fx.merge(self.apply_settings_outcome_internal(sout));
            fx.key_consumed = true;
            return fx;
        }

        let is_w = matches!(&input.key, DomainKey::Character(s) if s.eq_ignore_ascii_case("w"))
            || input.code == DomainKeyCode::KeyW;
        if (input.ctrl || input.command) && !input.alt && !input.shift && is_w {
            let mut close_fx = self.close_dockable_panel_internal(&panel_id, true);
            close_fx.key_consumed = true;
            return close_fx;
        }

        if !self.router.as_ref().is_plugin_enabled(
            &panel_id.plugin_id,
            &self.settings,
            self.settings.profile().is_standalone,
        ) {
            return fx;
        }

        let target_tab = panel_id
            .tab_id
            .or_else(|| {
                self.dockable_panels
                    .get(&panel_id)
                    .and_then(|s| s.pinned_tab_id)
            })
            .or_else(|| {
                self.workspace
                    .focused_window()
                    .and_then(|w| w.active_tab_id())
            });
        let owner_wid = target_tab.and_then(|tid| self.workspace.window_containing_tab(tid));
        let mut ctx = self.make_plugin_update_ctx(owner_wid);
        if let Some(tid) = target_tab {
            ctx.active_tab = Some(tid);
        }
        ctx.is_private = self.is_panel_private(&panel_id);

        if let Some(pout) = self.router.as_mut().dispatch_input(
            &self.workspace,
            &panel_id.plugin_id,
            ctx,
            &mut self.media,
            PluginInputEvent::RawKeyPress {
                input: input.clone(),
                is_input_focused,
            },
        ) {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                plugin_id: panel_id.plugin_id.clone(),
                ctx,
                scroll_intents: pout.scroll_intents.clone(),
            });
            fx.merge(self.apply_plugin_outcome_internal(Some(&panel_id.plugin_id), pout));
            fx.key_consumed = true;
            return fx;
        }

        let is_plain_escape = !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command
            && (input.code == DomainKeyCode::Escape
                || matches!(input.key, DomainKey::Named(DomainNamedKey::Escape)));
        let (_, shell_match) = self.settings.match_shell_input(&input, is_input_focused);
        self.settings.clear_key_sequence();
        match shell_match {
            SequenceMatchOutcome::Matched(ShellCommand::IncreaseUiScale) => {
                self.key_seq_state.clear();
                self.settings.step_ui_scale(UI_SCALE_STEP);
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::Matched(ShellCommand::DecreaseUiScale) => {
                self.key_seq_state.clear();
                self.settings.step_ui_scale(-UI_SCALE_STEP);
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::Matched(ShellCommand::ResetUiScale) => {
                self.key_seq_state.clear();
                self.settings.reset_ui_scale();
                fx.key_consumed = true;
                return fx;
            }
            _ => {}
        }

        let is_close_overlay = is_plain_escape
            || matches!(
                shell_match,
                SequenceMatchOutcome::Matched(ShellCommand::CloseOverlay)
            );
        if is_close_overlay {
            if !self.key_seq_state.pending.is_empty() {
                self.key_seq_state.clear();
                fx.key_consumed = true;
                return fx;
            }
            if let Some(pout) = self.router.as_mut().dispatch_input(
                &self.workspace,
                &panel_id.plugin_id,
                ctx,
                &mut self.media,
                PluginInputEvent::CloseOverlay { is_input_focused },
            ) {
                fx.view_events.push(ViewLifecycleStep::PluginUpdated {
                    plugin_id: panel_id.plugin_id.clone(),
                    ctx,
                    scroll_intents: pout.scroll_intents.clone(),
                });
                fx.merge(self.apply_plugin_outcome_internal(Some(&panel_id.plugin_id), pout));
                fx.key_consumed = true;
                return fx;
            }
            if is_input_focused {
                fx.focus_requests.push(ShellFocusRequest::Unfocus);
                fx.key_consumed = true;
                return fx;
            }
            let mut close_fx = self.close_dockable_panel_internal(&panel_id, true);
            close_fx.key_consumed = true;
            return close_fx;
        }

        let panel_scope = KeySequenceScope::PluginPanel {
            plugin_id: panel_id.plugin_id.clone(),
            panel_key: panel_id.panel_key.clone(),
            detached: true,
        };
        let detached_panel_compiled = self
            .router
            .as_ref()
            .compiled_panel_keybinds_for(&panel_id.plugin_id, &panel_id.panel_key);
        if let Some(compiled) = detached_panel_compiled {
            let mut local_seq = if self.key_seq_state.matches_scope(&panel_scope) {
                self.key_seq_state.clone()
            } else {
                KeySequenceState::default()
            };
            match compiled.match_input_scoped(&panel_scope, &input, is_input_focused, &mut local_seq) {
                SequenceMatchOutcome::Matched(action_id) => {
                    self.key_seq_state.clear();
                    fx.merge(self.dispatch_plugin_event_and_record(
                        &panel_id.plugin_id,
                        ctx,
                        PluginEvent::KeybindAction(action_id),
                    ));
                    fx.key_consumed = true;
                    return fx;
                }
                SequenceMatchOutcome::PendingPrefix => {
                    self.key_seq_state = local_seq;
                    fx.key_consumed = true;
                    return fx;
                }
                SequenceMatchOutcome::None => {
                    if self.key_seq_state.matches_scope(&panel_scope) {
                        self.key_seq_state.clear();
                    }
                }
            }
        }

        if self
            .router
            .as_ref()
            .plugin_supports_shared_stream_keybinds(&panel_id.plugin_id)
        {
            let shared_scope = KeySequenceScope::DetachedSharedPanel(panel_id.plugin_id.clone());
            let mut local_seq = if self.key_seq_state.matches_scope(&shared_scope) {
                self.key_seq_state.clone()
            } else {
                KeySequenceState::default()
            };
            match self.settings.compiled_shared_panel_keybinds().match_input_scoped(
                &shared_scope,
                &input,
                is_input_focused,
                &mut local_seq,
            ) {
                SequenceMatchOutcome::Matched(action_id) => {
                    self.key_seq_state.clear();
                    fx.merge(self.dispatch_plugin_event_and_record(
                        &panel_id.plugin_id,
                        ctx,
                        PluginEvent::KeybindAction(action_id),
                    ));
                    fx.key_consumed = true;
                    return fx;
                }
                SequenceMatchOutcome::PendingPrefix => {
                    self.key_seq_state = local_seq;
                    fx.key_consumed = true;
                    return fx;
                }
                SequenceMatchOutcome::None => {
                    if self.key_seq_state.matches_scope(&shared_scope) {
                        self.key_seq_state.clear();
                    }
                }
            }
        }

        fx
    }

    pub(super) fn handle_settings_window_key_internal(
        &mut self,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        self.current_modifiers = input.modifiers();
        if self.settings.is_recording_keybind() {
            let sout = self
                .settings
                .handle_recording_key_input(input, &mut self.router);
            fx.merge(self.apply_settings_outcome_internal(sout));
            fx.key_consumed = true;
            return fx;
        }
        let is_w = matches!(&input.key, DomainKey::Character(s) if s.eq_ignore_ascii_case("w"))
            || input.code == DomainKeyCode::KeyW;
        if (input.ctrl || input.command) && !input.alt && !input.shift && is_w {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            self.settings.mark_window_closed();
            fx.close_settings_window = true;
            fx.key_consumed = true;
            return fx;
        }
        let is_tab = input.code == DomainKeyCode::Tab
            || matches!(input.key, DomainKey::Named(DomainNamedKey::Tab));
        let is_page_down = input.code == DomainKeyCode::PageDown
            || matches!(input.key, DomainKey::Named(DomainNamedKey::PageDown));
        let is_page_up = input.code == DomainKeyCode::PageUp
            || matches!(input.key, DomainKey::Named(DomainNamedKey::PageUp));
        if input.ctrl && !input.alt && !input.command && (is_tab || is_page_down || is_page_up) {
            if (is_page_down || is_page_up) && input.shift {
                // Shift+PageUp/PageDown is not a section-cycle chord.
            } else {
                self.settings.clear_key_sequence();
                self.key_seq_state.clear();
                let forward = if is_page_up {
                    false
                } else if is_page_down {
                    true
                } else {
                    !input.shift
                };
                self.settings.cycle_window_section(forward, &self.router);
                fx.key_consumed = true;
                return fx;
            }
        }
        let is_f = matches!(&input.key, DomainKey::Character(s) if s.eq_ignore_ascii_case("f"))
            || input.code == DomainKeyCode::KeyF;
        let is_slash = matches!(&input.key, DomainKey::Character(s) if s == "/")
            || input.code == DomainKeyCode::Slash;
        if ((input.ctrl || input.command) && !input.alt && !input.shift && is_f)
            || (!is_input_focused
                && !input.ctrl
                && !input.alt
                && !input.shift
                && !input.command
                && is_slash)
        {
            self.settings.clear_key_sequence();
            self.key_seq_state.clear();
            fx.focus_requests
                .push(ShellFocusRequest::SettingsSearchInput { is_window: true });
            fx.key_consumed = true;
            return fx;
        }
        let is_plain_escape = !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command
            && (input.code == DomainKeyCode::Escape
                || matches!(input.key, DomainKey::Named(DomainNamedKey::Escape)));
        let (_, shell_match) = self.settings.match_shell_input(&input, is_input_focused);
        self.settings.clear_key_sequence();
        self.key_seq_state.clear();
        match shell_match {
            SequenceMatchOutcome::Matched(ShellCommand::IncreaseUiScale) => {
                self.settings.step_ui_scale(UI_SCALE_STEP);
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::Matched(ShellCommand::DecreaseUiScale) => {
                self.settings.step_ui_scale(-UI_SCALE_STEP);
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::Matched(ShellCommand::ResetUiScale) => {
                self.settings.reset_ui_scale();
                fx.key_consumed = true;
                return fx;
            }
            SequenceMatchOutcome::Matched(ShellCommand::OpenSearch) => {
                fx.focus_requests
                    .push(ShellFocusRequest::SettingsSearchInput { is_window: true });
                fx.key_consumed = true;
                return fx;
            }
            _ => {}
        }
        if is_plain_escape
            || matches!(
                shell_match,
                SequenceMatchOutcome::Matched(ShellCommand::CloseOverlay)
            )
        {
            if self.settings.handle_settings_escape(true) {
                if is_input_focused {
                    fx.focus_requests.push(ShellFocusRequest::Unfocus);
                }
                fx.key_consumed = true;
                return fx;
            }
            if is_input_focused {
                fx.focus_requests.push(ShellFocusRequest::Unfocus);
            } else {
                self.settings.mark_window_closed();
                fx.close_settings_window = true;
            }
            fx.key_consumed = true;
        }
        fx
    }
}
