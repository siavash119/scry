use iced::Task;
use scry_core::TabId;
use scry_runtime::{LogicalPanelId, LogicalPanelUiAction, ShellAction};

use crate::dockable_panel::{DockableDragOutcome, DockablePanelAction, DockablePanelId, DockablePanelState};

use super::{BrowserShell, ShellMessage};

impl BrowserShell {
    pub fn dockable_panel(&self, plugin_id: &str, panel_key: &str) -> Option<&DockablePanelState> {
        let ws_id = DockablePanelId::new(plugin_id, panel_key);
        if let Some(st) = self.panel_ui.get(&ws_id) {
            return Some(st);
        }
        let active_tid = self.focused_tree().and_then(|t| t.active_tab_id)?;
        self.panel_ui
            .get(&DockablePanelId::for_tab(plugin_id, panel_key, active_tid))
    }

    pub fn dockable_panel_mut(
        &mut self,
        plugin_id: &str,
        panel_key: &str,
    ) -> Option<&mut DockablePanelState> {
        self.panel_ui_dirty = true;
        let ws_id = DockablePanelId::new(plugin_id, panel_key);
        if self.panel_ui.contains_key(&ws_id) {
            return self.panel_ui.get_mut(&ws_id);
        }
        let active_tid = self.focused_tree().and_then(|t| t.active_tab_id)?;
        self.panel_ui
            .get_mut(&DockablePanelId::for_tab(plugin_id, panel_key, active_tid))
    }

    pub fn dockable_panel_for_tab(
        &self,
        plugin_id: &str,
        panel_key: &str,
        tab_id: TabId,
    ) -> Option<&DockablePanelState> {
        self.panel_ui
            .get(&DockablePanelId::for_tab(plugin_id, panel_key, tab_id))
    }

    pub fn dockable_panel_for_tab_mut(
        &mut self,
        plugin_id: &str,
        panel_key: &str,
        tab_id: TabId,
    ) -> Option<&mut DockablePanelState> {
        self.panel_ui_dirty = true;
        self.panel_ui
            .get_mut(&DockablePanelId::for_tab(plugin_id, panel_key, tab_id))
    }

    pub fn is_panel_open(&self, plugin_id: &str, panel_key: &str) -> bool {
        self.dockable_panel(plugin_id, panel_key)
            .is_some_and(|st| st.is_open)
    }

    pub fn is_tab_panel_open(&self, plugin_id: &str, panel_key: &str, tab_id: TabId) -> bool {
        self.dockable_panel_for_tab(plugin_id, panel_key, tab_id)
            .is_some_and(|st| st.is_open)
    }

    pub fn panel_pinned_tab(&self, plugin_id: &str, panel_key: &str) -> Option<TabId> {
        self.dockable_panel(plugin_id, panel_key)
            .filter(|st| st.is_open)
            .and_then(|st| st.pinned_tab_id)
    }

    pub(super) fn flush_dirty_panel_ui_to_core(&mut self) {
        if !self.panel_ui_dirty {
            return;
        }
        self.panel_ui_dirty = false;
        for (pid, ui_st) in &self.panel_ui {
            let entry = self.core.dockable_panels_mut().entry(pid.clone()).or_default();
            ui_st.sync_to_logical(entry);
        }
    }

    pub(super) fn sync_panel_ui_from_core(
        &mut self,
        opened_auxiliary_panels: &[LogicalPanelId],
    ) -> Task<ShellMessage> {
        let mut tasks = Vec::new();
        let can_detach = self.can_detach_panels();

        let existing_keys: Vec<DockablePanelId> = self.panel_ui.keys().cloned().collect();
        for pid in existing_keys {
            if !self.core.dockable_panels().contains_key(&pid)
                && let Some(mut removed) = self.panel_ui.remove(&pid)
                && let Some(wid) = removed.detached_window_id.take()
            {
                tasks.push(iced::window::close(wid));
            }
        }

        let core_ids: Vec<LogicalPanelId> = self.core.dockable_panels().keys().cloned().collect();
        for pid in core_ids {
            let Some(logical_st) = self.core.dockable_panels().get(&pid).cloned() else {
                continue;
            };
            let focus_existing = opened_auxiliary_panels.contains(&pid);
            let ui_st = self
                .panel_ui
                .entry(pid.clone())
                .or_insert_with(|| DockablePanelState::from_logical(&logical_st));
            let is_interacting = ui_st.is_interacting();
            if !is_interacting {
                ui_st.sync_from_logical(&logical_st);
            } else {
                ui_st.is_open = logical_st.is_open;
                ui_st.is_detached = logical_st.is_detached;
                ui_st.always_on_top = logical_st.always_on_top;
                ui_st.is_collapsed = logical_st.is_collapsed;
                ui_st.opened_in_private = logical_st.opened_in_private;
                ui_st.pinned_tab_id = logical_st.pinned_tab_id;
                if !ui_st.is_open {
                    ui_st.end_pointer_interaction();
                }
            }
            if !can_detach {
                ui_st.is_detached = false;
            }
            tasks.push(self.sync_detached_panel_window(&pid, focus_existing));
        }
        Task::batch(tasks)
    }

    // --- DockablePanel OS Window Hosting & Pointer Drag/Resize ---

    pub(super) fn find_detached_panel_by_window(
        &self,
        window_id: iced::window::Id,
    ) -> Option<(&DockablePanelId, &DockablePanelState)> {
        self.panel_ui
            .iter()
            .find(|(_, st)| st.is_open && st.detached_window_id == Some(window_id))
    }

    pub(super) fn sync_detached_panel_window(
        &mut self,
        panel_id: &DockablePanelId,
        focus_existing: bool,
    ) -> Task<ShellMessage> {
        let app_id_base = self.core.settings().profile().app_id.clone();
        let occupied_positions: Vec<iced::Point> = self
            .panel_ui
            .iter()
            .filter_map(|(other_id, other_st)| {
                (other_id != panel_id
                    && other_st.is_open
                    && other_st.is_detached
                    && other_st.detached_window_id.is_some())
                .then_some(other_st.detached_position)
                .flatten()
            })
            .collect();
        let can_detach = self.can_detach_panels();
        let tray_hidden_wayland =
            self.tray_hide_closes_os_windows && self.core.is_hidden_in_tray();
        let Some(st) = self.panel_ui.get_mut(panel_id) else {
            return Task::none();
        };
        if st.is_open && st.is_detached && can_detach {
            if let Some(existing_wid) = st.detached_window_id {
                return if focus_existing {
                    iced::window::gain_focus(existing_wid)
                } else {
                    Task::none()
                };
            }
            if tray_hidden_wayland {
                return Task::none();
            }
            if let Some(mut pt) = st.detached_position {
                for _ in 0..32 {
                    let collides = occupied_positions
                        .iter()
                        .any(|p| (p.x - pt.x).abs() < 8.0 && (p.y - pt.y).abs() < 8.0);
                    if !collides {
                        break;
                    }
                    pt = iced::Point::new(pt.x + 28.0, pt.y + 28.0);
                }
                st.detached_position = Some(pt);
                if let Some(slot) = self.core.dockable_panels_mut().get_mut(panel_id) {
                    slot.detached_pos = Some((pt.x, pt.y));
                }
            }
            let w = st.effective_width();
            let h = st.height.max(st.min_height).max(200.0);
            let level = if st.always_on_top {
                iced::window::Level::AlwaysOnTop
            } else {
                iced::window::Level::Normal
            };
            let position = st
                .detached_position
                .map(iced::window::Position::Specific)
                .unwrap_or(iced::window::Position::Default);
            #[allow(unused_variables)]
            let app_id_full = crate::settings_controller::format_linux_window_application_id(
                &format!("panel-{}", panel_id.panel_key),
                &app_id_base,
            );
            let icon_variant = self.core.settings().shell_settings().app_icon_variant();
            let (win_id, open_task) = iced::window::open(iced::window::Settings {
                size: iced::Size::new(w, h),
                min_size: Some(iced::Size::new(
                    st.min_width.max(160.0),
                    st.min_height.max(120.0),
                )),
                position,
                level,
                exit_on_close_request: false,
                icon: crate::icons::app_window_icon(icon_variant),
                #[cfg(target_os = "linux")]
                platform_specific: iced::window::settings::PlatformSpecific {
                    application_id: app_id_full,
                    override_redirect: false,
                },
                ..Default::default()
            });
            st.detached_window_id = Some(win_id);
            open_task.map(ShellMessage::DetachedPanelWindowOpened)
        } else if let Some(wid) = st.detached_window_id.take() {
            iced::window::close(wid)
        } else {
            Task::none()
        }
    }

    pub(super) fn resolve_ui_panel_id(
        &self,
        window_id: Option<iced::window::Id>,
        panel_id: DockablePanelId,
    ) -> DockablePanelId {
        if self.panel_ui.contains_key(&panel_id) || panel_id.tab_id.is_some() {
            return panel_id;
        }
        let active_tab = window_id
            .and_then(|wid| self.window(wid))
            .or_else(|| self.core.workspace().focused_window())
            .and_then(|w| w.active_tab_id());
        if let Some(tid) = active_tab {
            let scoped = DockablePanelId::for_tab(&panel_id.plugin_id, &panel_id.panel_key, tid);
            if self.panel_ui.contains_key(&scoped) {
                return scoped;
            }
        }
        panel_id
    }

    pub(super) fn handle_dockable_panel_ui_action(
        &mut self,
        window_id: Option<iced::window::Id>,
        panel_id: DockablePanelId,
        action: DockablePanelAction,
    ) -> Task<ShellMessage> {
        self.flush_dirty_panel_ui_to_core();
        let panel_id = self.resolve_ui_panel_id(window_id, panel_id);
        match action {
            DockablePanelAction::StartDrag => {
                if let Some(st) = self.panel_ui.get_mut(&panel_id) {
                    st.resizing_origin = None;
                    if st.is_detached {
                        if let Some(detached_wid) = st.detached_window_id.or(window_id) {
                            return iced::window::drag(detached_wid);
                        }
                        return Task::none();
                    }
                }
                self.pending_panel_interaction = Some((panel_id, false));
                Task::none()
            }
            DockablePanelAction::StartResize => {
                if let Some(st) = self.panel_ui.get_mut(&panel_id) {
                    st.dragging_offset = None;
                }
                self.pending_panel_interaction = Some((panel_id, true));
                Task::none()
            }
            DockablePanelAction::TogglePin => {
                if let Some(wid) = window_id
                    && self.is_app_window(wid)
                    && self.focused_window_id() != Some(wid)
                {
                    self.focus_app_window(wid);
                }
                self.dispatch_core(ShellAction::PanelUi {
                    panel_id,
                    action: LogicalPanelUiAction::TogglePin,
                })
            }
            DockablePanelAction::ToggleCollapse => {
                if let Some(st) = self.panel_ui.get_mut(&panel_id) {
                    st.end_pointer_interaction();
                }
                self.dispatch_core(ShellAction::PanelUi {
                    panel_id,
                    action: LogicalPanelUiAction::ToggleCollapse,
                })
            }
            DockablePanelAction::ToggleAlwaysOnTop => {
                let det_wid = self
                    .panel_ui
                    .get(&panel_id)
                    .and_then(|st| st.detached_window_id);
                let task = self.dispatch_core(ShellAction::PanelUi {
                    panel_id: panel_id.clone(),
                    action: LogicalPanelUiAction::ToggleAlwaysOnTop,
                });
                let always_on_top = self
                    .panel_ui
                    .get(&panel_id)
                    .is_some_and(|st| st.always_on_top);
                if let Some(wid) = det_wid {
                    let level = if always_on_top {
                        iced::window::Level::AlwaysOnTop
                    } else {
                        iced::window::Level::Normal
                    };
                    return Task::batch(vec![task, iced::window::set_level(wid, level)]);
                }
                task
            }
            DockablePanelAction::ToggleDetach => {
                if let Some(st) = self.panel_ui.get_mut(&panel_id) {
                    st.end_pointer_interaction();
                }
                self.dispatch_core(ShellAction::PanelUi {
                    panel_id,
                    action: LogicalPanelUiAction::ToggleDetach,
                })
            }
            DockablePanelAction::Close => {
                if self
                    .pending_panel_interaction
                    .as_ref()
                    .is_some_and(|(pid, _)| pid == &panel_id)
                {
                    self.pending_panel_interaction = None;
                }
                self.dispatch_core(ShellAction::PanelUi {
                    panel_id,
                    action: LogicalPanelUiAction::Close,
                })
            }
        }
    }

    pub(super) fn handle_dockable_panel_cursor_moved(
        &mut self,
        window_id: iced::window::Id,
        position: iced::Point,
    ) -> Task<ShellMessage> {
        self.flush_dirty_panel_ui_to_core();
        let (win_w, win_h) = self
            .window(window_id)
            .or_else(|| self.core.workspace().focused_window())
            .map(|w| (w.geometry.width, w.geometry.height))
            .unwrap_or((1280.0, 800.0));

        if let Some((pending_id, is_resize)) = self.pending_panel_interaction.take() {
            if let Some(st) = self.panel_ui.get_mut(&pending_id) {
                if is_resize {
                    st.start_resize_at(position);
                } else {
                    st.start_drag_at(position, win_w, win_h);
                }
            }
            return Task::none();
        }

        let active_id = self
            .panel_ui
            .iter()
            .find_map(|(id, st)| st.is_interacting().then(|| id.clone()));
        let Some(panel_id) = active_id else {
            return Task::none();
        };

        let outcome = if let Some(st) = self.panel_ui.get_mut(&panel_id) {
            st.on_cursor_moved(position, win_w, win_h)
        } else {
            DockableDragOutcome::None
        };

        if let Some(st) = self.panel_ui.get(&panel_id)
            && let Some(logical) = self.core.dockable_panels_mut().get_mut(&panel_id)
        {
            st.sync_to_logical(logical);
        }

        if matches!(outcome, DockableDragOutcome::AutoDetach) && self.can_detach_panels() {
            return self.dispatch_core(ShellAction::PanelUi {
                panel_id,
                action: LogicalPanelUiAction::ToggleDetach,
            });
        }
        Task::none()
    }

    pub(super) fn handle_dockable_panel_pointer_released(&mut self) {
        self.pending_panel_interaction = None;
        let mut interacted_ids = Vec::new();
        for (id, st) in &mut self.panel_ui {
            if st.end_pointer_interaction() {
                interacted_ids.push((id.clone(), st.position, st.width, st.height));
            }
        }
        for (id, pos_opt, w, h) in interacted_ids {
            if let Some(pos) = pos_opt {
                let _ = self.core.dispatch(ShellAction::PanelUi {
                    panel_id: id.clone(),
                    action: LogicalPanelUiAction::SetDockedPosition { x: pos.x, y: pos.y },
                });
            }
            let _ = self.core.dispatch(ShellAction::PanelUi {
                panel_id: id,
                action: LogicalPanelUiAction::Resize {
                    width: w,
                    height: h,
                },
            });
        }
    }
}
