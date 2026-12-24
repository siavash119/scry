//! Keyboard, mouse navigation, search-bar, and tab/history command handlers for `scry-iced`.

use super::*;

impl BrowserShell {
    pub(super) fn handle_search_bar_message(&mut self, smsg: SearchBarMessage) -> Task<ShellMessage> {
        self.handle_search_bar_message_in_window(None, smsg)
    }

    pub(super) fn handle_search_bar_message_in_window(
        &mut self,
        window_override: Option<RuntimeWindowId>,
        smsg: SearchBarMessage,
    ) -> Task<ShellMessage> {
        let Some(wid) =
            scry_runtime::resolve_target_window(self.core.workspace(), window_override)
        else {
            return Task::none();
        };
        match smsg {
            SearchBarMessage::QueryChanged(q) => self.dispatch_core(ShellAction::SearchQueryChanged {
                window_id: wid,
                query: q,
            }),
            SearchBarMessage::Next => self.dispatch_core(ShellAction::SearchStep {
                window_id: Some(wid),
                forward: true,
            }),
            SearchBarMessage::Prev => self.dispatch_core(ShellAction::SearchStep {
                window_id: Some(wid),
                forward: false,
            }),
            SearchBarMessage::Submit => {
                let forward = !self.core.current_modifiers().shift;
                let step_task = self.dispatch_core(ShellAction::SearchStep {
                    window_id: Some(wid),
                    forward,
                });
                let unfocus_task = iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::unfocus(),
                );
                Task::batch(vec![step_task, unfocus_task])
            }
            SearchBarMessage::ToggleHighlight => {
                self.dispatch_core(ShellAction::SearchToggleHighlight { window_id: wid })
            }
            SearchBarMessage::Close => self.dispatch_core(ShellAction::SearchClose { window_id: wid }),
        }
    }

    pub(super) fn handle_mouse_nav(
        &mut self,
        window_id: Option<iced::window::Id>,
        forward: bool,
    ) -> Task<ShellMessage> {
        let rid = window_id.and_then(|wid| self.to_runtime_wid(wid));
        self.dispatch_core(ShellAction::MouseNav {
            window_id: rid,
            forward,
        })
    }

    pub(super) fn handle_key_pressed(
        &mut self,
        window_id: Option<iced::window::Id>,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> Task<ShellMessage> {
        self.flush_dirty_panel_ui_to_core();
        self.current_modifiers = iced::keyboard::Modifiers::empty();
        if input.ctrl {
            self.current_modifiers |= iced::keyboard::Modifiers::CTRL;
        }
        if input.shift {
            self.current_modifiers |= iced::keyboard::Modifiers::SHIFT;
        }
        if input.alt {
            self.current_modifiers |= iced::keyboard::Modifiers::ALT;
        }
        if input.command {
            self.current_modifiers |= iced::keyboard::Modifiers::LOGO;
        }

        if let Some(wid) = window_id
            && self.settings_chrome.is_window(wid)
        {
            return self.dispatch_core(ShellAction::SettingsWindowKeyPressed {
                input,
                is_input_focused,
            });
        }
        if let Some(wid) = window_id
            && let Some((panel_id, _)) = self.find_detached_panel_by_window(wid)
        {
            let panel_id = panel_id.clone();
            return self.dispatch_core(ShellAction::DetachedPanelKeyPressed {
                panel_id,
                input,
                is_input_focused,
            });
        }

        let is_plain_escape = matches!(input.key, DomainKey::Named(DomainNamedKey::Escape))
            && !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command;
        if is_plain_escape
            && !self.core.settings().is_recording_keybind()
            && !self.core.has_pending_key_sequence()
        {
            if self.dragged_tab.is_some() || self.pending_drag_tab.is_some() {
                self.cancel_drag_state();
                return Task::none();
            }
            if self.pending_panel_interaction.is_some()
                || self.panel_ui.values().any(DockablePanelState::is_interacting)
            {
                self.handle_dockable_panel_pointer_released();
                return Task::none();
            }
        }

        let rid = window_id.and_then(|wid| self.to_runtime_wid(wid));
        self.dispatch_core(ShellAction::KeyPressed {
            window_id: rid,
            input,
            is_input_focused,
        })
    }

    pub fn navigate_back(&mut self) -> Task<ShellMessage> {
        self.navigate_back_in_window(None)
    }

    pub fn navigate_back_in_window(
        &mut self,
        window_override: Option<RuntimeWindowId>,
    ) -> Task<ShellMessage> {
        let Some(wid) =
            scry_runtime::resolve_target_window(self.core.workspace(), window_override)
        else {
            return Task::none();
        };
        let Some(active_id) = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
        else {
            return Task::none();
        };
        self.dispatch_core(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::StepHistory {
                tab_id: active_id,
                direction: HistoryDirection::Back,
            },
        })
    }

    pub fn navigate_forward(&mut self) -> Task<ShellMessage> {
        self.navigate_forward_in_window(None)
    }

    pub fn navigate_forward_in_window(
        &mut self,
        window_override: Option<RuntimeWindowId>,
    ) -> Task<ShellMessage> {
        let Some(wid) =
            scry_runtime::resolve_target_window(self.core.workspace(), window_override)
        else {
            return Task::none();
        };
        let Some(active_id) = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
        else {
            return Task::none();
        };
        self.dispatch_core(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::StepHistory {
                tab_id: active_id,
                direction: HistoryDirection::Forward,
            },
        })
    }

    pub fn close_tab_by_id(&mut self, id: TabId) -> Task<ShellMessage> {
        if self.dragged_tab == Some(id) {
            self.cancel_drag_state();
        }
        self.dispatch_core(ShellAction::CloseTab(id))
    }

    pub fn close_child_tabs_by_id(&mut self, id: TabId) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::CloseChildTabs(id))
    }

    pub fn close_subtree_dead_tabs_by_id(&mut self, id: TabId) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::CloseSubtreeDeadTabs(id))
    }

    pub fn close_window_dead_tabs_by_id(&mut self, wid: RuntimeWindowId) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::CloseWindowDeadTabs(wid))
    }

    pub fn execute_shell_command(
        &mut self,
        current_window: Option<iced::window::Id>,
        cmd: ShellCommand,
    ) -> Task<ShellMessage> {
        self.flush_dirty_panel_ui_to_core();
        if cmd == ShellCommand::CloseOverlay && !self.core.has_pending_key_sequence() {
            if self.dragged_tab.is_some() || self.pending_drag_tab.is_some() {
                self.cancel_drag_state();
                return Task::none();
            }
            if self.pending_panel_interaction.is_some()
                || self.panel_ui.values().any(DockablePanelState::is_interacting)
            {
                self.handle_dockable_panel_pointer_released();
                return Task::none();
            }
            if let Some(cur_wid) = current_window
                && let Some((det_panel_id, _)) = self.find_detached_panel_by_window(cur_wid)
            {
                let panel_id = det_panel_id.clone();
                return self.dispatch_core(ShellAction::PanelUi {
                    panel_id,
                    action: LogicalPanelUiAction::Close,
                });
            }
        }
        let rid = current_window.and_then(|w| self.to_runtime_wid(w));
        self.dispatch_core(ShellAction::Command {
            window_id: rid,
            command: cmd,
        })
    }

    pub fn move_tab_subtree_to_new_window(&mut self, id: TabId) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::MoveTabToNewWindow(id))
    }


}
