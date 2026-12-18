use scry_core::{
    DomainKey, DomainKeyCode, DomainNamedKey, HistoryDirection, KeyPressInput, ShellCommand, TabId,
    TabModifyOp,
};
use scry_runtime::{RuntimeWindowId, ShellAction, resolve_target_window};

use crate::input::{key_press_input_from_egui, modifiers_from_egui, unfocus_all};
use crate::virtual_stream::{clear_any_key_pressed_this_frame, mark_any_key_pressed_this_frame};

use super::{BrowserShell, ViewportTarget};

impl BrowserShell {
    // --- ShellCommand & Keyboard Dispatch ---

    pub fn navigate_back(&mut self) {
        self.navigate_back_in_window(None);
    }

    pub fn navigate_back_in_window(&mut self, window_override: Option<RuntimeWindowId>) {
        let Some(wid) = resolve_target_window(self.core.workspace(), window_override) else {
            return;
        };
        let Some(active_id) = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
        else {
            return;
        };
        let _ = self.dispatch_shell(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::StepHistory {
                tab_id: active_id,
                direction: HistoryDirection::Back,
            },
        });
    }

    pub fn navigate_forward(&mut self) {
        self.navigate_forward_in_window(None);
    }

    pub fn navigate_forward_in_window(&mut self, window_override: Option<RuntimeWindowId>) {
        let Some(wid) = resolve_target_window(self.core.workspace(), window_override) else {
            return;
        };
        let Some(active_id) = self
            .core
            .workspace()
            .window(wid)
            .and_then(|w| w.active_tab_id())
        else {
            return;
        };
        let _ = self.dispatch_shell(ShellAction::ModifyTab {
            window_id: wid,
            op: TabModifyOp::StepHistory {
                tab_id: active_id,
                direction: HistoryDirection::Forward,
            },
        });
    }

    pub fn close_tab_by_id(&mut self, id: TabId) {
        if self.drag_state.is_some_and(|d| d.dragged_tab == id) {
            self.drag_state = None;
        }
        let _ = self.dispatch_shell(ShellAction::CloseTab(id));
    }

    pub fn close_child_tabs_by_id(&mut self, id: TabId) {
        let _ = self.dispatch_shell(ShellAction::CloseChildTabs(id));
        if let Some(d) = self.drag_state
            && !self.core.workspace().all_live_tab_ids().contains(&d.dragged_tab)
        {
            self.drag_state = None;
        }
    }

    pub fn close_subtree_dead_tabs_by_id(&mut self, id: TabId) {
        let _ = self.dispatch_shell(ShellAction::CloseSubtreeDeadTabs(id));
        if let Some(d) = self.drag_state
            && !self.core.workspace().all_live_tab_ids().contains(&d.dragged_tab)
        {
            self.drag_state = None;
        }
    }

    pub fn close_window_dead_tabs_by_id(&mut self, wid: RuntimeWindowId) {
        let _ = self.dispatch_shell(ShellAction::CloseWindowDeadTabs(wid));
        if let Some(d) = self.drag_state
            && !self.core.workspace().all_live_tab_ids().contains(&d.dragged_tab)
        {
            self.drag_state = None;
        }
    }

    pub fn move_tab_subtree_to_new_window(&mut self, id: TabId) {
        let _ = self.dispatch_shell(ShellAction::MoveTabToNewWindow(id));
    }

    fn cancel_transient_egui_overlay(&mut self, target_wid: Option<RuntimeWindowId>) -> bool {
        if self.core.has_pending_key_sequence() {
            return false;
        }
        if self.drag_state.is_some() {
            self.drag_state = None;
            return true;
        }
        if let Some(active_id) = target_wid
            .and_then(|w| self.core.workspace().window(w))
            .and_then(|w| w.active_tab_id())
        {
            if let Some(uf) = self.feed_ui.get_mut(active_id)
                && uf.autoscroll.cancel()
            {
                return true;
            }
            if let Some(fo) = self.folder_ui.get_mut(active_id)
                && fo.autoscroll.cancel()
            {
                return true;
            }
        }
        if let Some(wid) = target_wid {
            if self.core.window_chrome(wid).renaming_tab.is_some() {
                return false;
            }
            if self.context_menus.remove(&wid).is_some() {
                return true;
            }
        }
        false
    }

    pub fn execute_shell_command(
        &mut self,
        current_window: Option<RuntimeWindowId>,
        cmd: ShellCommand,
    ) {
        let eff_wid = resolve_target_window(self.core.workspace(), current_window);
        if cmd == ShellCommand::CloseOverlay && self.cancel_transient_egui_overlay(eff_wid) {
            return;
        }
        let is_scale = matches!(
            cmd,
            ShellCommand::IncreaseUiScale
                | ShellCommand::DecreaseUiScale
                | ShellCommand::ResetUiScale
        );
        let _ = self.dispatch_shell(ShellAction::Command {
            window_id: current_window,
            command: cmd,
        });
        if is_scale {
            self.request_visible_viewports_repaint();
        }
    }

    pub fn handle_key_pressed(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> bool {
        let is_plain_escape = !input.ctrl
            && !input.alt
            && !input.shift
            && !input.command
            && (input.code == DomainKeyCode::Escape
                || matches!(input.key, DomainKey::Named(DomainNamedKey::Escape)));
        let eff_wid = resolve_target_window(self.core.workspace(), window_id);
        if is_plain_escape
            && !self.core.settings().is_recording_keybind()
            && self.cancel_transient_egui_overlay(eff_wid)
        {
            return true;
        }
        if let Some(wid) = eff_wid
            && self.context_menus.contains_key(&wid)
            && !is_plain_escape
        {
            // While a sidebar context menu popup is open, block UnifiedFeed stream navigation
            // unless a global ShellCommand / plugin RawKeyPress matches.
            let prev_scale = self.core.settings().ui_scale;
            let consumed = self.dispatch_shell(ShellAction::KeyPressed {
                window_id,
                input,
                is_input_focused,
            });
            if (self.core.settings().ui_scale - prev_scale).abs() > 1e-6 {
                self.request_visible_viewports_repaint();
            }
            return consumed;
        }

        let prev_scale = self.core.settings().ui_scale;
        let consumed = self.dispatch_shell(ShellAction::KeyPressed {
            window_id,
            input,
            is_input_focused,
        });
        if (self.core.settings().ui_scale - prev_scale).abs() > 1e-6 {
            self.request_visible_viewports_repaint();
        }
        consumed
    }

    pub(super) fn intercept_events(
        &mut self,
        ctx: &egui::Context,
        vp_id: egui::ViewportId,
        modifiers: egui::Modifiers,
        events: &mut Vec<egui::Event>,
    ) {
        clear_any_key_pressed_this_frame(ctx);
        self.core.set_modifiers(modifiers_from_egui(modifiers));
        let is_input_focused = ctx.text_edit_focused();

        let mut kept_events = Vec::with_capacity(events.len());
        let mut suppress_next_text_for_consumed_key = false;
        let mut suppress_next_text_unconditionally = false;

        for ev in events.drain(..) {
            match ev {
                egui::Event::WindowFocused(focused) => {
                    if let ViewportTarget::BrowserWindow(wid) = self.classify_viewport(vp_id) {
                        let _ = self.dispatch_shell(ShellAction::SetOsWindowFocused {
                            window_id: wid,
                            focused,
                        });
                        if focused
                            && self.drag_state.is_none()
                            && self.core.workspace().focused_id() != Some(wid)
                        {
                            let _ = self.dispatch_shell(ShellAction::FocusWindow(wid));
                        }
                    }
                    if focused {
                        self.sync_visible_viewports_from_input(ctx);
                        self.request_visible_viewports_repaint();
                    }
                    kept_events.push(ev);
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    mark_any_key_pressed_this_frame(ctx);
                    let kp = key_press_input_from_egui(key, modifiers);
                    if self.core.settings().is_recording_keybind() {
                        let _ = self.dispatch_shell(ShellAction::KeyPressed {
                            window_id: None,
                            input: kp,
                            is_input_focused,
                        });
                        suppress_next_text_for_consumed_key = true;
                        suppress_next_text_unconditionally = true;
                        continue;
                    }

                    suppress_next_text_unconditionally = false;
                    let prev_scale = self.core.settings().ui_scale;
                    let consumed = match self.classify_viewport(vp_id) {
                        ViewportTarget::SettingsWindow => {
                            self.dispatch_shell(ShellAction::SettingsWindowKeyPressed {
                                input: kp,
                                is_input_focused,
                            })
                        }
                        ViewportTarget::DetachedPanel(panel_id) => {
                            self.dispatch_shell(ShellAction::DetachedPanelKeyPressed {
                                panel_id,
                                input: kp,
                                is_input_focused,
                            })
                        }
                        ViewportTarget::BrowserWindow(wid) => {
                            self.handle_key_pressed(Some(wid), kp, is_input_focused)
                        }
                        ViewportTarget::Unknown => {
                            let focused_wid = self.core.workspace().focused_id();
                            self.handle_key_pressed(focused_wid, kp, is_input_focused)
                        }
                    };
                    if (self.core.settings().ui_scale - prev_scale).abs() > 1e-6 {
                        self.request_visible_viewports_repaint();
                    }
                    if consumed {
                        suppress_next_text_for_consumed_key = true;
                    } else {
                        suppress_next_text_for_consumed_key = false;
                        kept_events.push(ev);
                    }
                }
                egui::Event::Text(_)
                    if suppress_next_text_unconditionally
                        || (suppress_next_text_for_consumed_key && !is_input_focused) => {}
                egui::Event::PointerButton {
                    button,
                    pressed: true,
                    ..
                } => {
                    let vp_target = self.classify_viewport(vp_id);
                    if self.drag_state.is_none()
                        && let ViewportTarget::BrowserWindow(wid) = vp_target
                        && self.core.workspace().focused_id() != Some(wid)
                    {
                        let _ = self.dispatch_shell(ShellAction::FocusWindow(wid));
                    }
                    match button {
                        egui::PointerButton::Extra1 => {
                            if let ViewportTarget::BrowserWindow(wid) = vp_target {
                                let _ = self.dispatch_shell(ShellAction::MouseNav {
                                    window_id: Some(wid),
                                    forward: false,
                                });
                            }
                        }
                        egui::PointerButton::Extra2 => {
                            if let ViewportTarget::BrowserWindow(wid) = vp_target {
                                let _ = self.dispatch_shell(ShellAction::MouseNav {
                                    window_id: Some(wid),
                                    forward: true,
                                });
                            }
                        }
                        _ => {
                            kept_events.push(ev);
                        }
                    }
                }
                other => {
                    kept_events.push(other);
                }
            }
        }
        *events = kept_events;
    }

    pub(super) fn intercept_raw_input(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let vp_id = raw_input.viewport_id;
        let mods = ctx.input(|i| i.modifiers);
        self.intercept_events(ctx, vp_id, mods, &mut raw_input.events);
        if !self.core.settings().smooth_wheel_scrolling {
            let input_opts = ctx.options(|o| o.input_options);
            let vp_h = raw_input
                .screen_rect
                .map(|r| r.height())
                .unwrap_or_else(|| ctx.content_rect().height())
                .max(200.0);
            rewrite_wheel_events_for_instant_scroll(&mut raw_input.events, &input_opts, vp_h);
        }
    }

    pub(super) fn apply_pending_focus_ops(&mut self, ctx: &egui::Context) {
        if self.pending_unfocus {
            self.pending_unfocus = false;
            unfocus_all(ctx);
        }

        if let Some(fc) = self.pending_focus_cycle.take() {
            ctx.memory_mut(|m| {
                m.move_focus(if fc.reverse {
                    egui::FocusDirection::Previous
                } else {
                    egui::FocusDirection::Next
                });
            });
        }

        if !self.pending_plugin_focus.is_empty() {
            let targets = std::mem::take(&mut self.pending_plugin_focus);
            for (pid, target) in targets {
                self.views.notify_focus_target(&pid, &target, ctx);
            }
        }
    }

    pub(super) fn intercept_child_viewport_input(
        &mut self,
        ctx: &egui::Context,
        vp_id: egui::ViewportId,
        vp_class: egui::ViewportClass,
    ) {
        if vp_class != egui::ViewportClass::Immediate {
            return;
        }
        let input_opts = ctx.options(|o| o.input_options);
        let (mods, mut vp_events, vp_h) = ctx.input_mut(|i| {
            (
                i.modifiers,
                std::mem::take(&mut i.events),
                i.viewport_rect().height().max(200.0),
            )
        });
        self.intercept_events(ctx, vp_id, mods, &mut vp_events);
        if self.core.hint_mode().active
            && vp_events
                .iter()
                .any(|ev| matches!(ev, egui::Event::MouseWheel { .. }))
        {
            self.core.cancel_hint_mode();
        }
        let smooth_wheel = self.core.settings().smooth_wheel_scrolling;
        let instant_delta =
            (!smooth_wheel).then(|| compute_instant_wheel_delta(&vp_events, &input_opts, vp_h));
        ctx.input_mut(|i| {
            i.raw.events = vp_events.clone();
            i.events = vp_events;
            if let Some(delta) = instant_delta {
                i.smooth_scroll_delta = delta;
            }
        });
        self.apply_pending_focus_ops(ctx);
    }
}

fn rewrite_wheel_events_for_instant_scroll(
    events: &mut Vec<egui::Event>,
    input_opts: &egui::InputOptions,
    viewport_height: f32,
) {
    let needs_rewrite = events.iter().any(|ev| {
        matches!(
            ev,
            egui::Event::MouseWheel {
                unit,
                delta,
                phase: egui::TouchPhase::Move,
                modifiers,
                ..
            } if !modifiers.matches_any(input_opts.zoom_modifier)
                && (*unit != egui::MouseWheelUnit::Point || (delta.x.abs() + delta.y.abs()) >= 7.5)
        )
    });
    if !needs_rewrite {
        return;
    }

    let mut out = Vec::with_capacity(events.len() + 8);
    for ev in events.drain(..) {
        match ev {
            egui::Event::MouseWheel {
                unit,
                delta,
                phase: egui::TouchPhase::Move,
                source,
                modifiers,
            } if !modifiers.matches_any(input_opts.zoom_modifier) => {
                let pts = match unit {
                    egui::MouseWheelUnit::Point => delta,
                    egui::MouseWheelUnit::Line => input_opts.line_scroll_speed * delta,
                    egui::MouseWheelUnit::Page => viewport_height * delta,
                };
                let abs_sum = pts.x.abs() + pts.y.abs();
                if abs_sum == 0.0 {
                    continue;
                }
                if abs_sum < 7.5 {
                    out.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: pts,
                        phase: egui::TouchPhase::Move,
                        source,
                        modifiers,
                    });
                } else {
                    let steps = ((abs_sum / 7.0).ceil() as usize).clamp(1, 2048);
                    let step_delta = pts / (steps as f32);
                    for _ in 0..steps {
                        out.push(egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: step_delta,
                            phase: egui::TouchPhase::Move,
                            source,
                            modifiers,
                        });
                    }
                }
            }
            other => out.push(other),
        }
    }
    *events = out;
}

fn compute_instant_wheel_delta(
    events: &[egui::Event],
    input_opts: &egui::InputOptions,
    viewport_height: f32,
) -> egui::Vec2 {
    let mut total = egui::Vec2::ZERO;
    for ev in events {
        if let egui::Event::MouseWheel {
            unit,
            delta,
            phase: egui::TouchPhase::Move,
            modifiers,
            ..
        } = ev
        {
            if modifiers.matches_any(input_opts.zoom_modifier) {
                continue;
            }
            let mut pts = match unit {
                egui::MouseWheelUnit::Point => *delta,
                egui::MouseWheelUnit::Line => input_opts.line_scroll_speed * *delta,
                egui::MouseWheelUnit::Page => viewport_height * *delta,
            };
            let is_horiz = modifiers.matches_any(input_opts.horizontal_scroll_modifier);
            let is_vert = modifiers.matches_any(input_opts.vertical_scroll_modifier);
            if is_horiz && !is_vert {
                pts = egui::vec2(pts.x + pts.y, 0.0);
            } else if !is_horiz && is_vert {
                pts = egui::vec2(0.0, pts.x + pts.y);
            }
            total += pts;
        }
    }
    total
}
