//! `SystemTray` and Wayland window-visibility OS adapter for `scry-iced`.
//!
//! Delegates visibility state transitions, idempotency, close/minimize interception, and
//! `--start-minimized` boot policy to [`ShellCore`], owning only toolkit-specific `iced::window::Id`
//! tracking and `SystemTrayHandle` wake subscriptions.

use super::*;

impl BrowserShell {
    fn ensure_tray_handle_spawned(&mut self) -> bool {
        if self.system_tray.is_none() {
            let is_sandboxed = self.core.settings().profile().is_sandboxed;
            let snapshot = self.system_tray_snapshot();
            self.system_tray = scry_runtime::SystemTrayHandle::try_spawn_with_waker(
                is_sandboxed,
                snapshot,
                None,
            );
        }
        self.system_tray.is_some()
    }

    fn apply_start_minimized_boot(
        &mut self,
        start_minimized: bool,
    ) -> (bool, scry_runtime::HostEffects) {
        if !start_minimized {
            return (false, scry_runtime::HostEffects::none());
        }
        let tray_available = self.ensure_tray_handle_spawned();
        let fx = self.core.begin_start_minimized(tray_available);
        if tray_available && self.core.is_hidden_in_tray() {
            if self.core.tray_hide_strategy() == scry_runtime::TrayHideStrategy::HideInPlace {
                self.start_primary_window_hidden = true;
            }
            (true, fx)
        } else {
            if !tray_available {
                tracing::warn!(
                    "--start-minimized requested but system tray is unavailable; opening window normally"
                );
            }
            (false, fx)
        }
    }

    pub(super) fn boot_initial_window_tasks(
        &mut self,
        init_task: Task<ShellMessage>,
        start_minimized: bool,
    ) -> Vec<Task<ShellMessage>> {
        let (start_hidden, fx) = self.apply_start_minimized_boot(start_minimized);
        let mut tasks = vec![init_task];
        if start_hidden && self.core.suppress_os_window_creation_while_hidden() {
            self.start_primary_window_hidden = false;
            tasks.push(self.apply_host_effects(fx));
        } else {
            tasks.push(self.ensure_main_window_opened());
            if start_hidden {
                tasks.push(self.apply_host_effects(fx));
            }
        }
        tasks
    }

    pub(super) fn handle_system_tray_wake(&mut self) -> Task<ShellMessage> {
        let events: Vec<scry_runtime::SystemTrayEvent> = self
            .system_tray
            .as_ref()
            .map(|tray| tray.poll_events())
            .unwrap_or_default();
        let mut tasks = Vec::new();
        for ev in events {
            tasks.push(self.dispatch_core(ShellAction::SystemTrayEvent(ev)));
        }
        Task::batch(tasks)
    }

    pub(super) fn system_tray_snapshot(&self) -> scry_runtime::SystemTraySnapshot {
        self.core.system_tray_snapshot()
    }

    pub(super) fn sync_system_tray(&mut self) -> Vec<Task<ShellMessage>> {
        self.core.sync_tray_spawn_failure_reset();
        if !self.core.should_have_system_tray() {
            self.system_tray = None;
            return Vec::new();
        }
        let snapshot = self.system_tray_snapshot();
        if let Some(ref mut tray) = self.system_tray {
            tray.update(snapshot);
            Vec::new()
        } else {
            let spawned = self.ensure_tray_handle_spawned();
            let fx = self.core.report_tray_spawn_result(spawned);
            if fx.restore_from_tray {
                self.restore_os_windows_from_tray(fx.tray_recreate_rids)
            } else {
                Vec::new()
            }
        }
    }

    fn all_open_os_window_ids(&self) -> Vec<iced::window::Id> {
        let mut ids: Vec<iced::window::Id> = self.window_ids.ordered_iced_ids().to_vec();
        if let Some(settings_wid) = self.settings_chrome.window_id {
            ids.push(settings_wid);
        }
        for st in self.panel_ui.values() {
            if let Some(panel_wid) = st.detached_window_id {
                ids.push(panel_wid);
            }
        }
        ids
    }

    pub(super) fn hide_os_windows_for_tray(&mut self) -> Vec<Task<ShellMessage>> {
        let mut tasks = Vec::new();
        if self.system_tray.is_none() {
            tasks.extend(self.sync_system_tray());
        }
        if self.system_tray.is_none() {
            tracing::warn!("cannot hide to system tray: no host tray service available");
            let rollback = self.core.report_tray_spawn_result(false);
            if rollback.restore_from_tray {
                tasks.extend(self.restore_os_windows_from_tray(rollback.tray_recreate_rids));
            }
            return tasks;
        }
        if self.core.tray_hide_strategy() == scry_runtime::TrayHideStrategy::CloseAndRecreate {
            if self.primary_os_window_opened {
                let mut newly_hidden = Vec::new();
                for &rid in self.core.workspace().window_ids() {
                    if let Some(wid) = self.to_iced_wid(rid)
                        && self.tray_hidden_os_windows.insert(wid)
                    {
                        newly_hidden.push(rid);
                        tasks.push(iced::window::close(wid));
                    }
                }
                self.core.record_hidden_tray_windows(newly_hidden);
            }
            if let Some(settings_wid) = self.settings_chrome.window_id.take() {
                self.tray_hidden_os_windows.insert(settings_wid);
                tasks.push(iced::window::close(settings_wid));
            }
            for st in self.panel_ui.values_mut() {
                if let Some(panel_wid) = st.detached_window_id.take() {
                    self.tray_hidden_os_windows.insert(panel_wid);
                    tasks.push(iced::window::close(panel_wid));
                }
            }
        } else {
            for wid in self.all_open_os_window_ids() {
                tasks.push(iced::window::set_mode(wid, iced::window::Mode::Hidden));
            }
        }
        tasks
    }

    pub(super) fn restore_os_windows_from_tray(
        &mut self,
        recreate_rids: Vec<RuntimeWindowId>,
    ) -> Vec<Task<ShellMessage>> {
        let mut tasks = Vec::new();
        if self.core.tray_hide_strategy() == scry_runtime::TrayHideStrategy::CloseAndRecreate
            || !recreate_rids.is_empty()
            || !self.primary_os_window_opened
        {
            let mut hidden_rids: std::collections::HashSet<RuntimeWindowId> =
                recreate_rids.into_iter().collect();
            if !self.primary_os_window_opened {
                tasks.push(self.ensure_main_window_opened());
                if let Some(primary_rid) = self.core.workspace().primary_id() {
                    hidden_rids.remove(&primary_rid);
                }
            }
            let mut focus_wid: Option<iced::window::Id> = None;
            let ordered_rids: Vec<RuntimeWindowId> = self.core.workspace().window_ids().to_vec();
            for rid in ordered_rids {
                if !hidden_rids.contains(&rid) {
                    continue;
                }
                let geom = self
                    .core
                    .workspace()
                    .window(rid)
                    .map(|w| WindowGeometry {
                        width: w.geometry.width.max(480.0),
                        height: w.geometry.height.max(360.0),
                        sidebar_visible: w.geometry.sidebar_visible,
                    })
                    .unwrap_or_else(|| self.default_window_geometry());
                let pos = self
                    .window_positions
                    .get(&rid)
                    .copied()
                    .map(iced::window::Position::Specific)
                    .unwrap_or(iced::window::Position::Centered);
                let icon_variant = self.app_icon_variant();
                let (new_wid, open_task) = iced::window::open(Self::window_settings(
                    &self.core.settings().profile().app_id,
                    geom.width,
                    geom.height,
                    pos,
                    icon_variant,
                    true,
                ));
                self.bind_os_window_id(rid, new_wid);
                if self.core.workspace().focused_id() == Some(rid) || focus_wid.is_none() {
                    focus_wid = Some(new_wid);
                }
                tasks.push(open_task.discard());
            }
            if self.core.settings().is_window_open() && self.settings_chrome.window_id.is_none() {
                tasks.push(self.settings_chrome.open_window(
                    self.core.settings_mut(),
                    None,
                    ShellMessage::SettingsWindowOpened,
                ));
            }
            let panel_ids: Vec<DockablePanelId> = self
                .panel_ui
                .iter()
                .filter_map(|(id, st)| {
                    (st.is_open && st.is_detached && st.detached_window_id.is_none())
                        .then_some(id.clone())
                })
                .collect();
            for panel_id in panel_ids {
                tasks.push(self.sync_detached_panel_window(&panel_id, false));
            }
            if let Some(wid) = focus_wid
                .or_else(|| self.focused_window_id())
                .or_else(|| self.window_ids.ordered_iced_ids().first().copied())
            {
                tasks.push(iced::window::gain_focus(wid));
            }
        } else {
            for wid in self.all_open_os_window_ids() {
                tasks.push(iced::window::set_mode(wid, iced::window::Mode::Windowed));
            }
            if let Some(focus_wid) = self
                .focused_window_id()
                .or_else(|| self.window_ids.ordered_iced_ids().first().copied())
            {
                tasks.push(iced::window::gain_focus(focus_wid));
            }
        }
        tasks
    }

}

pub(super) struct TrayNotifySubscriptionData(pub(super) std::sync::Arc<tokio::sync::Notify>);

impl std::hash::Hash for TrayNotifySubscriptionData {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::sync::Arc::as_ptr(&self.0).hash(state);
    }
}

pub(super) fn build_tray_wake_stream(
    data: &TrayNotifySubscriptionData,
) -> impl iced::futures::Stream<Item = ()> + use<> {
    let notify = std::sync::Arc::clone(&data.0);
    iced::stream::channel(
        32,
        move |mut output: iced::futures::channel::mpsc::Sender<()>| async move {
            use iced::futures::SinkExt;
            loop {
                notify.notified().await;
                if output.send(()).await.is_err() {
                    break;
                }
            }
        },
    )
}


#[cfg(test)]
mod tray_wayland_tests {
    use super::*;

    #[test]
    fn window_settings_disables_exit_on_close_request_for_tray_interception() {
        let settings = BrowserShell::window_settings(
            "scry",
            1280.0,
            800.0,
            iced::window::Position::Centered,
            scry_core::AppIconVariant::Dark,
            true,
        );
        assert!(
            !settings.exit_on_close_request,
            "iced window settings must set exit_on_close_request: false so WindowCloseRequested reaches BrowserShell::update"
        );
    }

    #[test]
    fn wayland_tray_hide_closes_os_window_without_quitting_and_restore_rebinds_new_os_window() {
        let sb = scry_core::TestSandbox::new("iced_wayland_tray_close_reopen");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sb.path());
        let (mut shell, _) = BrowserShell::from_boot(profile, ViewRouter::new(), None, false, None);
        shell
            .core
            .set_tray_hide_strategy(scry_runtime::TrayHideStrategy::CloseAndRecreate);
        shell.primary_os_window_opened = true;
        let primary_rid = shell.core.workspace().primary_id().expect("primary rid");
        let initial_wid = shell.to_iced_wid(primary_rid).expect("initial iced wid");

        // Simulate Wayland HideToTray closing the OS window (recorded in tray_hidden_os_windows).
        shell.tray_hidden_os_windows.insert(initial_wid);
        shell.core.record_hidden_tray_windows([primary_rid]);
        shell.core.set_hidden_in_tray(true);

        // WindowClosed for a tray-hidden OS window must NOT quit or remove the workspace window.
        let _ = shell.update(ShellMessage::WindowClosed(initial_wid));
        assert!(
            !shell.core.is_quitting_application(),
            "Tray-hidden Wayland WindowClosed must not set quitting"
        );
        assert_eq!(shell.core.workspace().len(), 1);
        assert!(shell.tray_hidden_os_windows.is_empty());

        // RestoreFromTray must re-open and bind a fresh OS window ID for primary_rid.
        let _ = shell.dispatch_core(ShellAction::RestoreFromTray);
        assert!(!shell.core.is_hidden_in_tray());
        assert!(shell.core.hidden_tray_window_rids().is_empty());
        let restored_wid = shell.to_iced_wid(primary_rid).expect("restored iced wid");
        assert_ne!(
            restored_wid, initial_wid,
            "Wayland RestoreFromTray must open and bind a fresh OS window ID"
        );

        // Now with close_to_tray disabled, WindowCloseRequested on restored_wid must quit cleanly.
        let _ = shell.update(ShellMessage::WindowCloseRequested(restored_wid));
        assert!(
            shell.core.is_quitting_application(),
            "WindowCloseRequested with close_to_tray=false must quit cleanly"
        );
    }

    #[test]
    fn wayland_start_minimized_and_double_hide_do_not_leak_or_duplicate_windows() {
        let sb = scry_core::TestSandbox::new("iced_wayland_start_min_double_hide");
        let profile = ShellProfile::sandboxed("scry", "scry", false, sb.path());
        let (mut shell, _) = BrowserShell::from_boot(profile, ViewRouter::new(), None, false, None);
        shell
            .core
            .set_tray_hide_strategy(scry_runtime::TrayHideStrategy::CloseAndRecreate);
        let primary_rid = shell.core.workspace().primary_id().expect("primary rid");
        assert!(!shell.primary_os_window_opened);

        // 1. Simulate successful `--start-minimized` on Wayland (`tray_available = true`) before
        //    primary_os_window_opened: hidden_tray_window_rids tracks primary_rid, and RestoreFromTray
        //    opens primary_rid exactly once without leaking synthetic IDs into tray_hidden_os_windows.
        let fx_boot = shell.core.begin_start_minimized(true);
        assert!(fx_boot.hide_to_tray);
        assert!(shell.core.is_hidden_in_tray());
        assert_eq!(shell.core.hidden_tray_window_rids(), &[primary_rid]);
        assert!(shell.tray_hidden_os_windows.is_empty());

        let _ = shell.dispatch_core(ShellAction::RestoreFromTray);
        assert!(!shell.core.is_hidden_in_tray());
        assert!(shell.primary_os_window_opened);
        assert!(shell.core.hidden_tray_window_rids().is_empty());
        let opened_wid = shell.to_iced_wid(primary_rid).expect("opened wid");

        // 2. Now simulate HideToTray when tray spawn fails (sandboxed host has no tray service):
        //    rollback must NOT close or duplicate the already-open OS window.
        let _ = shell.dispatch_core(ShellAction::HideToTray);
        assert!(!shell.core.is_hidden_in_tray());
        assert!(shell.tray_hidden_os_windows.is_empty());
        assert!(shell.core.hidden_tray_window_rids().is_empty());
        assert_eq!(
            shell.to_iced_wid(primary_rid),
            Some(opened_wid),
            "Wayland tray spawn-failure rollback must not duplicate or rebind the live OS window"
        );
    }
}
