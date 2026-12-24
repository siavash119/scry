//! Deterministic, toolkit-independent `SystemTray` & Wayland window-visibility state machine
//! owned by [`ShellCore`].
//!
//! Centralizes hide/restore idempotency, Wayland `CloseAndRecreate` vs X11/macOS/Windows
//! `HideInPlace` vs eframe/Wayland `Unsupported` policy, `--start-minimized` boot semantics,
//! close/minimize interception predicates, spawn-failure latching & rollback, and canonical
//! [`SystemTraySnapshot`] / [`SystemTrayEvent`] dispatch so both `scry-iced` and `scry-egui`
//! remain thin OS-handle adapters.

use crate::router::RuntimeRouter;
use crate::shell_core::{HostEffects, RuntimeWindowId, ShellCore};
use crate::system_tray::{SystemTrayEvent, SystemTraySnapshot};

/// Host-OS window-hiding strategy for the `SystemTray` lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayHideStrategy {
    /// Keep OS windows alive and hide/show them in place (X11, Windows, macOS).
    #[default]
    HideInPlace,
    /// Close OS windows on hide and recreate them on restore (`scry-iced` on Wayland, where
    /// compositors lack unmap-without-close).
    CloseAndRecreate,
    /// Hiding to tray is unsupported on this host backend (`eframe` on Wayland, which cannot
    /// reopen closed windows).
    Unsupported,
}

/// Deterministic `SystemTray` visibility & Wayland lifecycle state owned by [`ShellCore`].
#[derive(Debug, Clone, Default)]
pub(super) struct TrayVisibilityState {
    pub(super) strategy: TrayHideStrategy,
    pub(super) hidden: bool,
    pub(super) session_override: bool,
    pub(super) tray_available: bool,
    pub(super) spawn_failed: bool,
    pub(super) quitting: bool,
    pub(super) hidden_window_rids: Vec<RuntimeWindowId>,
}

impl TrayVisibilityState {
    pub(super) fn record_hidden_rids(&mut self, rids: impl IntoIterator<Item = RuntimeWindowId>) {
        for rid in rids {
            if !self.hidden_window_rids.contains(&rid) {
                self.hidden_window_rids.push(rid);
            }
        }
    }
}

impl<R> ShellCore<R> {
    /// Configures the host's [`TrayHideStrategy`] (`HideInPlace`, `CloseAndRecreate`, or
    /// `Unsupported`).
    pub fn set_tray_hide_strategy(&mut self, strategy: TrayHideStrategy) {
        self.tray.strategy = strategy;
    }

    /// Returns the active [`TrayHideStrategy`] configured for this shell.
    pub fn tray_hide_strategy(&self) -> TrayHideStrategy {
        self.tray.strategy
    }

    /// Returns `true` when browser windows are currently hidden in the host OS `SystemTray`.
    pub fn is_hidden_in_tray(&self) -> bool {
        self.tray.hidden
    }

    /// Updates the `hidden_in_tray` flag directly (used by tests or hosts rolling back a hide
    /// request). Prefer [`Self::report_tray_spawn_result`] for spawn-failure rollback.
    pub fn set_hidden_in_tray(&mut self, hidden: bool) {
        self.tray.hidden = hidden;
        if !hidden {
            self.tray.session_override = false;
            self.tray.hidden_window_rids.clear();
        }
    }

    /// Returns the ordered list of logical browser windows whose OS windows were closed/deferred
    /// while hidden under [`TrayHideStrategy::CloseAndRecreate`].
    pub fn hidden_tray_window_rids(&self) -> &[RuntimeWindowId] {
        &self.tray.hidden_window_rids
    }

    /// Returns `true` when OS window creation (such as `ensure_main_window_opened` or detached
    /// panel windows) must be suppressed because the app is hidden under
    /// [`TrayHideStrategy::CloseAndRecreate`].
    pub fn suppress_os_window_creation_while_hidden(&self) -> bool {
        self.tray.hidden && self.tray.strategy == TrayHideStrategy::CloseAndRecreate
    }

    /// Returns `true` when the shell has begun an explicit quit sequence.
    pub fn is_quitting_application(&self) -> bool {
        self.tray.quitting
    }

    fn wants_system_tray(&self) -> bool {
        let s = self.settings.shell_settings();
        s.tray_icon_enabled || self.tray.session_override || self.tray.hidden
    }

    /// Returns `true` when the host should keep a `SystemTrayHandle` alive right now.
    pub fn should_have_system_tray(&self) -> bool {
        if self.tray.quitting {
            return false;
        }
        self.wants_system_tray() && !self.tray.spawn_failed
    }

    /// Resets any latched tray-spawn failure once tray icon is no longer desired,
    /// allowing a subsequent re-enable to attempt spawning cleanly.
    pub fn sync_tray_spawn_failure_reset(&mut self) {
        if !self.wants_system_tray() {
            self.tray.spawn_failed = false;
            self.tray.tray_available = false;
        }
    }

    /// Reports the host's tray availability after attempting to spawn (or drop) `SystemTrayHandle`.
    ///
    /// When `available == false` (spawn failed or tray service unavailable), latches `spawn_failed`,
    /// clears `session_override`, and rolls back `hidden` with `HostEffects::restore_from_tray`
    /// if windows were hidden.
    pub fn report_tray_spawn_result(&mut self, available: bool) -> HostEffects {
        self.tray.tray_available = available;
        if available {
            self.tray.spawn_failed = false;
            return HostEffects::none();
        }
        self.tray.spawn_failed = true;
        self.tray.session_override = false;
        if self.tray.hidden {
            self.restore_from_tray_internal()
        } else {
            HostEffects::none()
        }
    }

    /// Returns `true` when the host currently has an active `SystemTrayHandle`.
    pub fn is_system_tray_available(&self) -> bool {
        self.tray.tray_available
    }

    /// Returns `true` when closing the last browser window should hide to the `SystemTray`
    /// instead of quitting the application.
    pub fn should_intercept_window_close_to_tray(&self) -> bool {
        let s = self.settings.shell_settings();
        self.workspace.window_ids().len() <= 1
            && !self.tray.quitting
            && !self.tray.hidden
            && self.tray.strategy != TrayHideStrategy::Unsupported
            && self.tray.tray_available
            && s.tray_icon_enabled
            && s.close_to_tray
    }

    /// Returns `true` when minimizing the last remaining browser window should hide to the
    /// `SystemTray`.
    pub fn should_intercept_minimize_to_tray(&self) -> bool {
        let s = self.settings.shell_settings();
        self.workspace.window_ids().len() <= 1
            && !self.tray.quitting
            && !self.tray.hidden
            && self.tray.strategy != TrayHideStrategy::Unsupported
            && self.tray.tray_available
            && s.tray_icon_enabled
            && s.minimize_to_tray
    }

    /// Executes the `--start-minimized` boot transition once the host has attempted to spawn the
    /// `SystemTrayHandle`.
    ///
    /// - Under [`TrayHideStrategy::Unsupported`] or when `tray_available == false`, returns empty
    ///   [`HostEffects`] and keeps windows visible (latching `spawn_failed` if `!tray_available`).
    /// - Under [`TrayHideStrategy::CloseAndRecreate`], marks the shell hidden and records all
    ///   workspace window IDs in `hidden_window_rids` without opening OS windows.
    /// - Under [`TrayHideStrategy::HideInPlace`], marks the shell hidden and emits
    ///   `HostEffects::hide_to_tray = true`.
    pub fn begin_start_minimized(&mut self, tray_available: bool) -> HostEffects {
        self.tray.tray_available = tray_available;
        if !tray_available {
            self.tray.spawn_failed = true;
            self.tray.hidden = false;
            self.tray.session_override = false;
            self.tray.hidden_window_rids.clear();
            return HostEffects::none();
        }
        if self.tray.strategy == TrayHideStrategy::Unsupported {
            self.tray.hidden = false;
            self.tray.session_override = false;
            self.tray.hidden_window_rids.clear();
            return HostEffects::none();
        }
        self.tray.session_override = true;
        let fx = self.hide_to_tray_internal();
        if self.tray.strategy == TrayHideStrategy::CloseAndRecreate {
            let rids: Vec<RuntimeWindowId> = self.workspace.window_ids().to_vec();
            self.tray.record_hidden_rids(rids);
        }
        fx
    }

    /// Marks the shell as quitting (e.g. when the user closes the last browser window via OS
    /// chrome), tearing down the `SystemTray` and keeping `ShellCore::is_quitting_application()`
    /// synchronized with host quit flows.
    pub fn mark_quitting_application(&mut self) -> HostEffects {
        let mut fx = HostEffects::none();
        self.reset_tray_on_quit(&mut fx);
        fx
    }

    /// Records an explicit list of logical browser windows whose OS windows were closed/hidden
    /// for tray under [`TrayHideStrategy::CloseAndRecreate`]. Deduplicated so double-hide never
    /// creates duplicate restore entries.
    pub fn record_hidden_tray_windows(&mut self, rids: impl IntoIterator<Item = RuntimeWindowId>) {
        self.tray.record_hidden_rids(rids);
    }

    pub(super) fn hide_to_tray_internal(&mut self) -> HostEffects {
        if self.tray.quitting
            || self.tray.hidden
            || self.tray.strategy == TrayHideStrategy::Unsupported
        {
            return HostEffects::none();
        }
        self.tray.hidden = true;
        self.tray.session_override = true;
        // Clear OS window focus so active WatchedTab / (You) desktop notifications fire while hidden.
        self.os_focused_window = None;
        let mut fx = HostEffects::none();
        fx.hide_to_tray = true;
        fx
    }

    pub(super) fn restore_from_tray_internal(&mut self) -> HostEffects {
        if !self.tray.hidden {
            return HostEffects::none();
        }
        self.tray.hidden = false;
        self.tray.session_override = false;
        let mut fx = HostEffects::none();
        fx.restore_from_tray = true;
        if self.tray.strategy == TrayHideStrategy::CloseAndRecreate {
            fx.tray_recreate_rids = std::mem::take(&mut self.tray.hidden_window_rids);
        } else {
            self.tray.hidden_window_rids.clear();
        }
        if let Some(wid) = self
            .workspace
            .focused_id()
            .or_else(|| self.workspace.window_ids().first().copied())
        {
            fx.focused_window = Some(wid);
        }
        fx
    }

    pub(super) fn reset_tray_on_quit(&mut self, fx: &mut HostEffects) {
        self.tray.quitting = true;
        self.tray.hidden = false;
        self.tray.session_override = false;
        self.tray.tray_available = false;
        self.tray.hidden_window_rids.clear();
        fx.teardown_tray = true;
    }
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + crate::settings_controller::SettingsPluginHost,
{
    /// Builds the canonical [`SystemTraySnapshot`] for this shell's current state (shared
    /// identically by `scry-iced` and `scry-egui`).
    pub fn system_tray_snapshot(&self) -> SystemTraySnapshot {
        let profile = self.settings.profile();
        SystemTraySnapshot {
            app_id: profile.app_id.clone(),
            app_name: profile.app_name.clone(),
            tooltip: self.tray_tooltip_summary(),
            is_hidden: self.tray.hidden,
            icon_variant: self.settings.shell_settings().app_icon_variant(),
        }
    }

    pub(super) fn handle_system_tray_event_internal(&mut self, ev: SystemTrayEvent) -> HostEffects {
        match ev {
            SystemTrayEvent::ToggleVisibility => {
                if self.tray.hidden {
                    self.restore_from_tray_internal()
                } else {
                    self.hide_to_tray_internal()
                }
            }
            SystemTrayEvent::OpenSettings => {
                let mut fx = HostEffects::none();
                if self.tray.hidden {
                    fx.merge(self.restore_from_tray_internal());
                }
                fx.merge(self.dispatch(crate::shell_core::ShellAction::OpenSettings {
                    section: None,
                }));
                fx
            }
            SystemTrayEvent::QuitApplication => self.quit_application_internal(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::ShellProfile;
    use crate::shell_core::{HostCapabilities, ShellAction, ShellBoot, ShellCore};
    use scry_core::TestSandbox;

    fn make_shell() -> (TestSandbox, ShellCore) {
        let sb = TestSandbox::new("tray_state_machine");
        let profile = ShellProfile::sandboxed("scry-test", "Scry Test", false, sb.root());
        let boot = ShellBoot::new(profile, crate::RuntimeRouter::new())
            .with_capabilities(HostCapabilities::headless());
        let (core, _fx) = ShellCore::boot(boot);
        (sb, core)
    }

    #[test]
    fn hide_and_restore_are_idempotent_under_hide_in_place() {
        let (_sb, mut core) = make_shell();
        core.set_tray_hide_strategy(TrayHideStrategy::HideInPlace);
        let _ = core.report_tray_spawn_result(true);

        let fx1 = core.dispatch(ShellAction::HideToTray);
        assert!(fx1.hide_to_tray);
        assert!(core.is_hidden_in_tray());

        // Double-hide is a strict no-op.
        let fx2 = core.dispatch(ShellAction::HideToTray);
        assert!(!fx2.hide_to_tray);
        assert!(core.is_hidden_in_tray());

        let fx3 = core.dispatch(ShellAction::RestoreFromTray);
        assert!(fx3.restore_from_tray);
        assert!(!core.is_hidden_in_tray());

        // Double-restore is a strict no-op.
        let fx4 = core.dispatch(ShellAction::RestoreFromTray);
        assert!(!fx4.restore_from_tray);
    }

    #[test]
    fn wayland_close_and_recreate_start_minimized_double_hide_and_restore_never_duplicate_windows() {
        let (_sb, mut core) = make_shell();
        core.set_tray_hide_strategy(TrayHideStrategy::CloseAndRecreate);
        let initial_rids = core.workspace().window_ids().to_vec();
        assert_eq!(initial_rids.len(), 1);

        let fx_boot = core.begin_start_minimized(true);
        assert!(fx_boot.hide_to_tray);
        assert!(core.is_hidden_in_tray());
        assert!(core.suppress_os_window_creation_while_hidden());
        assert_eq!(core.hidden_tray_window_rids(), initial_rids.as_slice());

        // Double-hide while already hidden must not duplicate hidden_window_rids or re-emit hide.
        let fx_dup = core.dispatch(ShellAction::HideToTray);
        assert!(!fx_dup.hide_to_tray);
        assert_eq!(core.hidden_tray_window_rids(), initial_rids.as_slice());

        // Restore via tray event emits exact recreate list once and clears hidden state.
        let fx_restore =
            core.dispatch(ShellAction::SystemTrayEvent(SystemTrayEvent::ToggleVisibility));
        assert!(fx_restore.restore_from_tray);
        assert_eq!(fx_restore.tray_recreate_rids, initial_rids);
        assert!(!core.is_hidden_in_tray());
        assert!(!core.suppress_os_window_creation_while_hidden());
        assert!(core.hidden_tray_window_rids().is_empty());
    }

    #[test]
    fn unsupported_strategy_and_spawn_failure_rollback_stay_visible() {
        let (_sb, mut core) = make_shell();
        core.set_tray_hide_strategy(TrayHideStrategy::Unsupported);
        let fx_start = core.begin_start_minimized(true);
        assert!(!fx_start.hide_to_tray);
        assert!(!core.is_hidden_in_tray());
        assert!(!core.should_intercept_window_close_to_tray());
        assert!(!core.should_intercept_minimize_to_tray());

        // Switch to HideInPlace, hide, then simulate host tray spawn failure -> rollback!
        core.set_tray_hide_strategy(TrayHideStrategy::HideInPlace);
        let fx_hide = core.dispatch(ShellAction::HideToTray);
        assert!(fx_hide.hide_to_tray);
        assert!(core.is_hidden_in_tray());

        let fx_fail = core.report_tray_spawn_result(false);
        assert!(fx_fail.restore_from_tray);
        assert!(!core.is_hidden_in_tray());
        assert!(!core.should_have_system_tray());
    }

    #[test]
    fn tray_open_settings_restores_and_quit_tears_down_tray() {
        let (_sb, mut core) = make_shell();
        core.set_tray_hide_strategy(TrayHideStrategy::HideInPlace);
        let _ = core.report_tray_spawn_result(true);
        let _ = core.dispatch(ShellAction::HideToTray);
        assert!(core.is_hidden_in_tray());

        let fx_settings =
            core.dispatch(ShellAction::SystemTrayEvent(SystemTrayEvent::OpenSettings));
        assert!(fx_settings.restore_from_tray);
        assert!(fx_settings.open_settings_window.is_some());
        assert!(!core.is_hidden_in_tray());

        let fx_quit =
            core.dispatch(ShellAction::SystemTrayEvent(SystemTrayEvent::QuitApplication));
        assert!(fx_quit.quit_application);
        assert!(fx_quit.teardown_tray);
        assert!(core.is_quitting_application());
        assert!(!core.should_have_system_tray());
    }

    #[test]
    fn close_and_minimize_interception_and_start_minimized_unavailable_policies() {
        let (_sb, mut core) = make_shell();
        core.set_tray_hide_strategy(TrayHideStrategy::HideInPlace);

        // Enable tray_icon_enabled + close_to_tray + minimize_to_tray via canonical settings events.
        let _ = core.dispatch(ShellAction::Settings(
            crate::settings_controller::SettingsEvent::ui(
                crate::settings_controller::ShellSettingsMessage::ToggleCloseToTray(true),
                false,
            ),
        ));
        let _ = core.dispatch(ShellAction::Settings(
            crate::settings_controller::SettingsEvent::ui(
                crate::settings_controller::ShellSettingsMessage::ToggleMinimizeToTray(true),
                false,
            ),
        ));

        // Without an available tray handle, interception stays disabled.
        assert!(!core.should_intercept_window_close_to_tray());
        assert!(!core.should_intercept_minimize_to_tray());

        // Once tray is available and 1 window exists, both intercept.
        let _ = core.report_tray_spawn_result(true);
        assert!(core.should_intercept_window_close_to_tray());
        assert!(core.should_intercept_minimize_to_tray());

        // With >1 windows open, neither close-to-tray nor minimize-to-tray intercepts.
        let _ = core.dispatch(ShellAction::Command {
            window_id: None,
            command: scry_core::ShellCommand::NewWindow,
        });
        assert_eq!(core.workspace().window_ids().len(), 2);
        assert!(!core.should_intercept_window_close_to_tray());
        assert!(!core.should_intercept_minimize_to_tray());

        // Close the second window -> interception re-enables, then disables once hidden or quitting.
        let second_wid = core.workspace().window_ids()[1];
        let _ = core.workspace_mut().close_window(second_wid);
        assert!(core.should_intercept_window_close_to_tray());
        assert!(core.should_intercept_minimize_to_tray());

        let _ = core.dispatch(ShellAction::HideToTray);
        assert!(!core.should_intercept_window_close_to_tray());
        assert!(!core.should_intercept_minimize_to_tray());
        let _ = core.dispatch(ShellAction::RestoreFromTray);

        let fx_quit = core.mark_quitting_application();
        assert!(fx_quit.teardown_tray);
        assert!(core.is_quitting_application());
        assert!(!core.should_intercept_window_close_to_tray());
        assert!(!core.should_intercept_minimize_to_tray());

        // Fresh shell: begin_start_minimized(false) latches spawn_failed and keeps windows visible.
        let (_sb2, mut core2) = make_shell();
        core2.set_tray_hide_strategy(TrayHideStrategy::CloseAndRecreate);
        let _ = core2.dispatch(ShellAction::Settings(
            crate::settings_controller::SettingsEvent::ui(
                crate::settings_controller::ShellSettingsMessage::ToggleTrayIcon(true),
                false,
            ),
        ));
        let fx_unavail = core2.begin_start_minimized(false);
        assert!(!fx_unavail.hide_to_tray);
        assert!(!core2.is_hidden_in_tray());
        assert!(!core2.should_have_system_tray());
        assert!(core2.hidden_tray_window_rids().is_empty());

        // CloseAndRecreate spawn-failure rollback without closed windows emits empty tray_recreate_rids.
        let (_sb3, mut core3) = make_shell();
        core3.set_tray_hide_strategy(TrayHideStrategy::CloseAndRecreate);
        let fx_hide = core3.dispatch(ShellAction::HideToTray);
        assert!(fx_hide.hide_to_tray);
        assert!(core3.hidden_tray_window_rids().is_empty());
        let fx_rb = core3.report_tray_spawn_result(false);
        assert!(fx_rb.restore_from_tray);
        assert!(fx_rb.tray_recreate_rids.is_empty());
    }
}
