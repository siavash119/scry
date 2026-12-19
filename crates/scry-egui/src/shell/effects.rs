use std::collections::HashSet;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use scry_core::{ExternalOpenRequest, WorkspaceEffects};
use scry_runtime::{
    ClipboardPayload, ClipboardReadData, ClipboardReadKind, FileDialogKind, FileDialogRequest,
    FileDialogSpec, FocusCycleIntent, FocusTarget, HostEffects, KeybindDraftKey, PluginCore,
    PluginRoute, PluginTask, RouterMessage, RuntimeWindowId, ScrollSlot, SettingsEvent,
    ShellAction, ShellFocusRequest, ShellSettingsMessage,
};

use crate::media::forget_private_media_keys;

use super::{
    AsyncShellEvent, BrowserShell, KeybindRecordingState, RepaintBroadcast,
    enter_shared_tokio_runtime, shared_tokio_runtime,
};

impl BrowserShell {
    // --- Central ShellCore Dispatch & HostEffects Execution ---

    pub fn dispatch_shell(&mut self, action: ShellAction) -> bool {
        let _rt_guard = enter_shared_tokio_runtime();
        let fx = self.core.dispatch(action);
        let consumed = fx.key_consumed;
        self.apply_host_effects(fx);
        self.sync_local_ui_stores_with_core();
        consumed
    }

    pub(super) fn sync_local_ui_stores_for_workspace(
        &mut self,
        ws_fx: &WorkspaceEffects<RuntimeWindowId, PluginRoute>,
    ) {
        for wid in &ws_fx.closed_windows {
            self.context_menus.remove(wid);
            self.last_content_sizes.remove(wid);
            self.last_window_titles.remove(wid);
        }
        for (tid, _, is_priv) in &ws_fx.stashed_tabs {
            self.feed_ui.stash_tab(*tid, *is_priv);
            self.folder_ui.stash_tab(*tid, *is_priv);
            self.context_menus.retain(|_, (ctid, _)| ctid != tid);
        }
        for tid in &ws_fx.discarded_tabs {
            self.feed_ui.remove(*tid);
            self.folder_ui.remove(*tid);
            self.context_menus.retain(|_, (ctid, _)| ctid != tid);
        }
        for (wid, tid, _, is_priv) in &ws_fx.restored_tabs {
            if self
                .core
                .workspace()
                .window(*wid)
                .and_then(|w| w.tab_tree().nodes.get(tid))
                .is_some_and(|n| n.is_container())
            {
                let _ = self.feed_ui.restore_tab(*tid, *is_priv);
                let _ = self.folder_ui.restore_tab(*tid, *is_priv);
            }
        }
    }

    pub(super) fn sync_local_ui_stores_with_core(&mut self) {
        let live_ids = self.core.workspace().all_live_tab_ids();
        let retained_closed = self.core.workspace().retained_closed_tab_ids();
        for tid in self
            .feed_ui
            .iter_live()
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
        {
            if !live_ids.contains(&tid) {
                if retained_closed.contains(&tid) {
                    self.feed_ui.stash_tab(tid, false);
                } else {
                    self.feed_ui.remove(tid);
                }
            }
        }
        for tid in self
            .folder_ui
            .iter_live()
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
        {
            if !live_ids.contains(&tid) {
                if retained_closed.contains(&tid) {
                    self.folder_ui.stash_tab(tid, false);
                } else {
                    self.folder_ui.remove(tid);
                }
            }
        }
        self.feed_ui.prune_closed(&retained_closed);
        self.folder_ui.prune_closed(&retained_closed);
        self.context_menus
            .retain(|wid, (tid, _)| self.core.workspace().contains_window(*wid) && live_ids.contains(tid));
    }

    pub(crate) fn apply_host_effects(&mut self, fx: HostEffects) {
        let _rt_guard = enter_shared_tokio_runtime();

        for wid in &fx.closed_windows {
            self.context_menus.remove(wid);
            self.last_content_sizes.remove(wid);
            self.last_window_titles.remove(wid);
            self.last_scrolled_sidebar_tabs.remove(wid);
            self.last_sidebar_scroll_y.remove(wid);
            self.pending_reveal_sidebar_tabs.remove(wid);
            if self.pending_focus_quick_switcher == Some(*wid) {
                self.pending_focus_quick_switcher = None;
            }
            if self.pending_focus_open_tabs_search == Some(*wid) {
                self.pending_focus_open_tabs_search = None;
            }
        }

        if let Some(matched_tid) = fx.matched_existing_tab {
            self.tab_blink = Some(crate::sidebar::TabBlinkState {
                tab_id: matched_tid,
                start_time: std::time::Instant::now(),
            });
            if let Some(owner_wid) = self.core.workspace().window_containing_tab(matched_tid) {
                self.pending_reveal_sidebar_tabs
                    .insert(owner_wid, matched_tid);
            }
            if let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                ctx.request_repaint();
            }
        }

        let live_tabs = self.core.workspace().all_live_tab_ids();
        let per_tab_evicted = if let Ok(mut guard) = self.tab_private_media.write() {
            scry_runtime::evict_closed_tab_private_media(
                &mut guard,
                &fx.view_events,
                &live_tabs,
                self.core.media_store_mut(),
            )
        } else {
            HashSet::new()
        };
        for step in &fx.view_events {
            if matches!(step, scry_runtime::ViewLifecycleStep::PurgeAllPrivate) {
                self.feed_ui.purge_all_private();
                self.folder_ui.purge_all_private();
            }
            self.views.apply_view_lifecycle(step, self.core.workspace());
        }
        if !per_tab_evicted.is_empty() {
            if let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                forget_private_media_keys(ctx, &per_tab_evicted);
            }
            self.pending_purged_private_keys.extend(per_tab_evicted);
        }

        for (pid, intents) in &fx.scroll_intents {
            self.views.notify_scroll_intents(pid, intents);
        }

        for (cid, op) in fx.unified_feed_scroll_ops {
            let is_priv = self.core.workspace().is_tab_private(cid);
            if let Some(core_stream) = self.core.unified_feed_stream(cid).cloned() {
                let uf = self.feed_ui.entry_or_default(cid, is_priv);
                let prev_y = uf.stream.scroll_y;
                let prev_h = uf.stream.content_height;
                let expansion_changed =
                    uf.stream.expansion_state_hash() != core_stream.expansion_state_hash();
                uf.stream = core_stream;
                uf.stream.scroll_y = prev_y;
                uf.stream.content_height = prev_h;
                if let scry_runtime::ScrollOp::ScrollToY(y) = op {
                    uf.stream.scroll_y = y;
                }
                if expansion_changed
                    || matches!(
                        op,
                        scry_runtime::ScrollOp::AlignItem {
                            slot: ScrollSlot::Media | ScrollSlot::MediaAttachment(_),
                            ..
                        }
                    )
                {
                    uf.clear_measured_heights();
                    uf.virtual_list.reset();
                }
                uf.queue_scroll_op(op);
            }
        }

        if !fx.archive_scroll_ops.is_empty() {
            self.archive_stream
                .set_scroll_prefs(self.core.settings().scroll_prefs());
            for op in fx.archive_scroll_ops {
                self.archive_stream.queue_scroll_op(op);
            }
        }

        if !fx.opened_auxiliary_panels.is_empty() {
            self.pending_focus_detached_panels
                .extend(fx.opened_auxiliary_panels);
        }

        for freq in fx.focus_requests {
            match freq {
                ShellFocusRequest::Unfocus => {
                    self.pending_unfocus = true;
                }
                ShellFocusRequest::Cycle { reverse } => {
                    self.pending_focus_cycle = Some(FocusCycleIntent { reverse });
                }
                ShellFocusRequest::FilterPostsInput(tid) => {
                    self.pending_focus_unified_feed_filter = Some(tid);
                    for pid in self.core.router().registered_ids() {
                        self.pending_plugin_focus
                            .push((pid.to_string(), FocusTarget::FilterPostsInput(tid)));
                    }
                }
                ShellFocusRequest::PluginInput {
                    plugin_id,
                    role,
                    select_all,
                } => {
                    self.pending_plugin_focus.push((
                        plugin_id,
                        FocusTarget::PluginInput { role, select_all },
                    ));
                }
                ShellFocusRequest::SettingsSearchInput { is_window } => {
                    self.pending_focus_settings_search = Some(is_window);
                }
                ShellFocusRequest::ArchiveSearchInput => {
                    self.pending_focus_archive_search = true;
                }
                ShellFocusRequest::QuickSwitcherInput(wid) => {
                    self.pending_focus_quick_switcher = Some(wid);
                }
                ShellFocusRequest::OpenTabsSearchInput(wid) => {
                    self.pending_focus_open_tabs_search = Some(wid);
                }
                ShellFocusRequest::KeybindHelpInput(wid) => {
                    self.pending_focus_keybind_help = Some(wid);
                }
                ShellFocusRequest::SidebarUrlInput(_)
                | ShellFocusRequest::BottomSearchInput(_)
                | ShellFocusRequest::TabRenameInput(_) => {}
            }
        }

        let mut all_evicted = fx.purged_private_media_keys;
        all_evicted.extend(self.core.media_store().drain_evicted_keys());
        if !all_evicted.is_empty() {
            if let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                forget_private_media_keys(ctx, &all_evicted);
            }
            self.pending_purged_private_keys.extend(all_evicted);
        }

        if let Some(rwid) = fx.export_keybind_cheat_sheet_png {
            let groups = self.core.keybind_help().groups.clone();
            let subtitle = match (
                &self.core.keybind_help().active_plugin_label,
                self.core.keybind_help().show_all_plugins,
            ) {
                (_, true) => "All Plugins — Live Effective Keybindings".to_string(),
                (Some(lbl), false) => {
                    format!("Shell + Stream + {lbl} — Live Effective Keybindings")
                }
                (None, false) => "Shell + Stream — Live Effective Keybindings".to_string(),
            };
            let out_path = self
                .core
                .settings()
                .profile()
                .data_dir
                .join("screenshots")
                .join("scry-keybinds.png");
            let palette = self.global_palette();
            let tx = self.async_tx.clone();
            let repaint = self.repaint_ctx.clone();
            let handle = tokio::task::spawn_blocking(move || {
                let res = crate::keybind_help::render_keybind_cheat_sheet_png(
                    "scry — Keyboard Shortcuts",
                    &subtitle,
                    &groups,
                    1480,
                    palette,
                )
                .and_then(|rendered| {
                    scry_runtime::verified_io::write_atomic_0600(&out_path, &rendered.png_bytes)
                        .map_err(|e| e.to_string())?;
                    Ok(out_path)
                });
                let _ = tx.send(AsyncShellEvent::ShellAction(Box::new(
                    ShellAction::KeybindHelp {
                        window_id: Some(rwid),
                        action: scry_runtime::KeybindCheatSheetAction::ExportPngCompleted(res),
                    },
                )));
                if let Ok(guard) = repaint.lock() {
                    guard.request_all();
                }
            });
            self.task_aborts.push(handle.abort_handle());
        }

        if fx.clear_private_clipboard {
            if let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                ctx.copy_text(String::new());
            }
            if !self.core.settings().profile().is_sandboxed
                && let Ok(mut cb) = arboard::Clipboard::new()
            {
                let _ = cb.set_text(String::new());
            }
        }

        for payload in fx.clipboard_writes {
            self.write_clipboard(payload);
        }

        let immediate_actions = self.execute_runtime_effect_batch(scry_runtime::RuntimeEffectBatch {
            clipboard_reads: fx.clipboard_reads,
            settings_clipboard_reads: fx.settings_clipboard_reads,
            file_dialogs: fx.file_dialogs,
            settings_pickers: fx.settings_pickers,
            screenshot_requests: fx.screenshot_requests,
        });

        self.spawn_plugin_task(fx.plugin_tasks);

        if let Some(rt) = shared_tokio_runtime() {
            for fut in fx.shell_tasks {
                let tx = self.async_tx.clone();
                let repaint = Arc::clone(&self.repaint_ctx);
                let handle = rt.spawn(async move {
                    let action = fut.await;
                    let _ = tx.send(AsyncShellEvent::ShellAction(Box::new(action)));
                    if let Ok(guard) = repaint.lock() {
                        guard.request_all();
                    }
                });
                self.task_aborts.push(handle.abort_handle());
            }
        }

        for action in immediate_actions {
            let next_fx = self.core.dispatch(action);
            self.apply_host_effects(next_fx);
        }

        if fx.quit_application {
            self.quitting = true;
            self.tray_active = false;
            if let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                ctx.request_repaint();
            }
        }
        if fx.hide_to_tray {
            self.pending_tray_hide = true;
            self.pending_tray_restore = false;
            if !self.tray_active {
                self.tray_session_override = true;
            }
            if let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                ctx.request_repaint();
            }
        }
        if fx.restore_from_tray {
            self.pending_tray_restore = true;
            self.pending_tray_hide = false;
            if let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                ctx.request_repaint();
            }
        }

        self.sync_plugin_subscriptions();
        self.request_peer_viewports_repaint();
    }

    #[cfg(any(feature = "wgpu", feature = "glow"))]
    pub(crate) fn system_tray_snapshot(&self) -> scry_runtime::SystemTraySnapshot {
        let profile = self.core.settings().profile();
        scry_runtime::SystemTraySnapshot {
            app_id: profile.app_id.clone(),
            app_name: profile.app_name.clone(),
            tooltip: self.core.tray_tooltip_summary(),
            is_hidden: self.core.is_hidden_in_tray(),
            icon_variant: self.core.settings().shell_settings().app_icon_variant(),
        }
    }

    pub fn send_plugin_message<C: PluginCore>(&mut self, plugin_id: &str, msg: C::Message) {
        let _ = self.dispatch_shell(ShellAction::PluginMessage(RouterMessage::new(plugin_id, msg)));
    }

    pub fn submit_url(&mut self, url: &str) {
        let _ = self.dispatch_shell(ShellAction::SubmitUrl {
            window_id: None,
            url: Some(url.to_string()),
        });
    }

    pub fn submit_window_url(&mut self, wid: RuntimeWindowId) {
        let _ = self.dispatch_shell(ShellAction::SubmitUrl {
            window_id: Some(wid),
            url: None,
        });
    }

    // --- Async Bridge, Subscriptions, Clipboard & File Dialogs ---

    pub fn drain_async_events(&mut self) {
        let _rt_guard = enter_shared_tokio_runtime();
        for rmsg in self.core.screenshot_pool().drain_ready::<RouterMessage>() {
            let _ = self.dispatch_shell(ShellAction::PluginMessage(rmsg));
        }
        let mut batch = Vec::new();
        while let Ok(ev) = self.async_rx.try_recv() {
            batch.push(ev);
        }
        for ev in batch {
            match ev {
                AsyncShellEvent::Plugin(rmsg) => {
                    let _ = self.dispatch_shell(ShellAction::PluginMessage(rmsg));
                }
                AsyncShellEvent::Settings(sev) => {
                    let _ = self.dispatch_shell(ShellAction::Settings(sev));
                }
                AsyncShellEvent::ShellAction(action) => {
                    let _ = self.dispatch_shell(*action);
                }
                AsyncShellEvent::ExternalOpen(req) => {
                    let _ = self.dispatch_shell(ShellAction::ExternalOpen(req));
                }
                AsyncShellEvent::IpcRpc { request, reply } => {
                    let (resp, fx) = self.core.handle_ipc_rpc(request);
                    reply.send(resp);
                    self.apply_host_effects(fx);
                }
                AsyncShellEvent::SaveScreenshotAsPicked { tab_id, path } => {
                    let _ = self.dispatch_shell(ShellAction::SaveScreenshotAsPicked {
                        tab_id,
                        path,
                    });
                }
            }
        }
    }

    pub fn pending_screenshot_count(&self) -> usize {
        self.core.screenshot_pool().pending_count()
    }

    pub fn stage_next_save_screenshot_path(&mut self, path: Option<std::path::PathBuf>) {
        self.core.stage_next_save_screenshot_path(path);
    }

    pub fn wait_for_pending_screenshots(&mut self, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let now = std::time::Instant::now();
            let remaining = deadline.saturating_duration_since(now);
            if !self.core.screenshot_pool().wait_idle(remaining) {
                self.drain_async_events();
                return false;
            }
            self.drain_async_events();
            if self.core.screenshot_pool().pending_count() == 0 {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
        }
    }

    pub fn pending_plugin_task_count(&self) -> usize {
        self.plugin_task_tracker.in_flight()
    }

    pub fn wait_for_pending_plugin_tasks(&mut self, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let now = std::time::Instant::now();
            let remaining = deadline.saturating_duration_since(now);
            if !self.plugin_task_tracker.wait_idle(remaining) {
                self.drain_async_events();
                return false;
            }
            self.drain_async_events();
            if self.plugin_task_tracker.in_flight() == 0 {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
        }
    }

    pub(super) fn spawn_plugin_task(&mut self, task: PluginTask<RouterMessage>) {
        let (ready, futures) = task.into_parts();
        for msg in ready {
            let next_fx = self.core.dispatch(ShellAction::PluginMessage(msg));
            self.apply_host_effects(next_fx);
        }
        if futures.is_empty() {
            return;
        }
        let Some(rt) = shared_tokio_runtime() else {
            return;
        };
        for fut in futures {
            let tx = self.async_tx.clone();
            let repaint = Arc::clone(&self.repaint_ctx);
            let in_flight_guard = self.plugin_task_tracker.acquire();
            let handle = rt.spawn(async move {
                let _guard = in_flight_guard;
                let msg = fut.await;
                let _ = tx.send(AsyncShellEvent::Plugin(msg));
                if let Ok(guard) = repaint.lock() {
                    guard.request_all();
                }
            });
            self.task_aborts.push(handle.abort_handle());
        }
    }

    pub(super) fn sync_plugin_subscriptions(&mut self) {
        let active_tab = self.focused_tree().and_then(|t| t.active_tab_id);
        let subs = self.core.router().plugin_subscriptions(
            self.core.workspace(),
            active_tab,
            self.core.media_store(),
            self.core.settings(),
            self.core.settings().profile().is_standalone,
        );

        let desired_timers: HashSet<String> = subs
            .timers
            .iter()
            .map(|t| format!("{}@{}", t.id, t.every.as_millis()))
            .collect();
        self.timer_aborts.retain(|k, ab| {
            if desired_timers.contains(k) {
                true
            } else {
                ab.abort();
                false
            }
        });

        let desired_wakeups: HashSet<String> =
            subs.wakeups.iter().map(|w| w.id.to_string()).collect();
        self.wakeup_aborts.retain(|k, ab| {
            if desired_wakeups.contains(k) {
                true
            } else {
                ab.abort();
                false
            }
        });

        let Some(rt) = shared_tokio_runtime() else {
            return;
        };

        for t in subs.timers {
            let tkey = format!("{}@{}", t.id, t.every.as_millis());
            if self.timer_aborts.contains_key(&tkey) {
                continue;
            }
            let every = t.every.max(Duration::from_millis(16));
            let on_tick = t.on_tick;
            let tx = self.async_tx.clone();
            let repaint = Arc::clone(&self.repaint_ctx);
            let handle = rt.spawn(async move {
                let mut interval = tokio::time::interval(every);
                interval.tick().await;
                loop {
                    interval.tick().await;
                    let msg = on_tick();
                    if tx.send(AsyncShellEvent::Plugin(msg)).is_err() {
                        break;
                    }
                    if let Ok(guard) = repaint.lock() {
                        guard.request_all();
                    }
                }
            });
            self.timer_aborts.insert(tkey, handle.abort_handle());
        }

        for w in subs.wakeups {
            if self.wakeup_aborts.contains_key(w.id) {
                continue;
            }
            let notify = w.notify;
            let on_wake = w.on_wake;
            let tx = self.async_tx.clone();
            let repaint = Arc::clone(&self.repaint_ctx);
            let handle = rt.spawn(async move {
                loop {
                    notify.notified().await;
                    let msg = on_wake();
                    if tx.send(AsyncShellEvent::Plugin(msg)).is_err() {
                        break;
                    }
                    if let Ok(guard) = repaint.lock() {
                        guard.request_all();
                    }
                }
            });
            self.wakeup_aborts.insert(w.id.to_string(), handle.abort_handle());
        }
    }

    pub(super) fn write_clipboard(&mut self, payload: ClipboardPayload) {
        if self.core.settings().profile().is_sandboxed {
            if let ClipboardPayload::Text(ref s) = payload
                && let Ok(guard) = self.repaint_ctx.lock()
                && let Some(ref ctx) = guard.ctx
            {
                ctx.copy_text(s.clone());
            }
            return;
        }

        match payload {
            ClipboardPayload::Text(s) => {
                if let Ok(guard) = self.repaint_ctx.lock()
                    && let Some(ref ctx) = guard.ctx
                {
                    ctx.copy_text(s.clone());
                }
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(s);
                }
            }
            ClipboardPayload::RgbaImage {
                width,
                height,
                rgba,
            } => {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_image(arboard::ImageData {
                        width: width as usize,
                        height: height as usize,
                        bytes: std::borrow::Cow::Borrowed(rgba.as_slice()),
                    });
                }
            }
            ClipboardPayload::Files(paths) => {
                let joined = paths
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("\n");
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(joined);
                }
            }
        }
    }

    pub(super) fn spawn_os_file_dialog(
        &mut self,
        spec: FileDialogSpec,
        wrap: impl FnOnce(Option<PathBuf>) -> AsyncShellEvent + Send + 'static,
    ) {
        self.pending_os_file_dialogs.push(PendingOsFileDialog {
            spec,
            on_picked: Box::new(move |picked| Some(wrap(picked))),
        });
    }

    pub(super) fn flush_pending_os_file_dialogs(&mut self, frame: Option<&eframe::Frame>) {
        if self.pending_os_file_dialogs.is_empty() {
            return;
        }
        let Some(rt) = shared_tokio_runtime() else {
            self.pending_os_file_dialogs.clear();
            return;
        };
        let app_name = self.core.settings().profile().app_name.clone();
        let pending = std::mem::take(&mut self.pending_os_file_dialogs);
        for item in pending {
            let dlg = build_os_file_dialog(&item.spec, &app_name, frame);
            let kind = item.spec.kind;
            let on_picked = item.on_picked;
            let tx = self.async_tx.clone();
            let repaint = Arc::clone(&self.repaint_ctx);
            let handle = rt.spawn(async move {
                let picked =
                    tokio::task::spawn_blocking(move || run_built_os_file_dialog_blocking(dlg, kind))
                        .await
                        .ok()
                        .flatten();
                if let Some(ev) = on_picked(picked) {
                    let _ = tx.send(ev);
                }
                if let Ok(guard) = repaint.lock() {
                    guard.request_all();
                }
            });
            self.task_aborts.push(handle.abort_handle());
        }
    }

    pub(super) fn execute_runtime_effect_batch(
        &mut self,
        batch: scry_runtime::RuntimeEffectBatch,
    ) -> Vec<ShellAction> {
        struct EguiHostEffectAdapter<'a> {
            views: &'a crate::router::EguiViewTable,
            async_tx: &'a tokio::sync::mpsc::UnboundedSender<AsyncShellEvent>,
            repaint_ctx: &'a Arc<Mutex<RepaintBroadcast>>,
            task_aborts: &'a mut Vec<tokio::task::AbortHandle>,
            pending_os_file_dialogs: &'a mut Vec<PendingOsFileDialog>,
            immediate_actions: Vec<ShellAction>,
        }

        fn action_to_async_event(action: ShellAction) -> Option<AsyncShellEvent> {
            match action {
                ShellAction::PluginMessage(m) => Some(AsyncShellEvent::Plugin(m)),
                ShellAction::Settings(sev) => Some(AsyncShellEvent::Settings(sev)),
                ShellAction::SaveScreenshotAsPicked { tab_id, path } => {
                    Some(AsyncShellEvent::SaveScreenshotAsPicked { tab_id, path })
                }
                other => Some(AsyncShellEvent::ShellAction(Box::new(other))),
            }
        }

        impl scry_runtime::HostEffectAdapter for EguiHostEffectAdapter<'_> {
            fn read_os_clipboard(
                &mut self,
                kind: ClipboardReadKind,
                fallback_image: Option<ClipboardReadData>,
                on_done: Box<dyn FnOnce(ClipboardReadData) -> ShellAction + Send>,
            ) {
                let Some(rt) = shared_tokio_runtime() else {
                    return;
                };
                let tx = self.async_tx.clone();
                let repaint = Arc::clone(self.repaint_ctx);
                let handle = rt.spawn(async move {
                    let mut data =
                        tokio::task::spawn_blocking(move || read_os_clipboard_blocking(kind))
                            .await
                            .unwrap_or_default();
                    if data.text.is_none()
                        && data.image_png.is_none()
                        && let Some(fb) = fallback_image
                    {
                        data = fb;
                    }
                    if let Some(ev) = action_to_async_event(on_done(data)) {
                        let _ = tx.send(ev);
                    }
                    if let Ok(guard) = repaint.lock() {
                        guard.request_all();
                    }
                });
                self.task_aborts.push(handle.abort_handle());
            }

            fn run_os_file_dialog(
                &mut self,
                spec: FileDialogSpec,
                on_picked: Box<dyn FnOnce(Option<PathBuf>) -> ShellAction + Send>,
            ) {
                self.pending_os_file_dialogs.push(PendingOsFileDialog {
                    spec,
                    on_picked: Box::new(move |picked| action_to_async_event(on_picked(picked))),
                });
            }

            fn resolve_screenshot_renderer(
                &mut self,
                plugin_id: &str,
            ) -> Result<Option<scry_runtime::ScreenshotRenderJob>, String> {
                let renderer_opt = if plugin_id == scry_runtime::UNIFIED_FEED_SCREENSHOT_PLUGIN_ID {
                    Some(Arc::new(
                        crate::screenshot::render_unified_feed_screenshot,
                    ) as crate::plugin::OffscreenScreenshotRenderer)
                } else {
                    self.views.plugin_screenshot_renderer(plugin_id)?
                };
                Ok(renderer_opt.map(|renderer| {
                    Box::new(
                        move |payload: &(dyn std::any::Any + Send + Sync),
                              private_snapshot: &scry_runtime::SharedPrivateBytes| {
                            renderer(payload, private_snapshot)
                        },
                    ) as scry_runtime::ScreenshotRenderJob
                }))
            }

            fn screenshot_wake_callback(&self) -> Box<dyn Fn() + Send + Sync> {
                let repaint = Arc::clone(self.repaint_ctx);
                Box::new(move || {
                    if let Ok(guard) = repaint.lock() {
                        guard.request_all();
                    }
                })
            }

            fn enqueue_immediate_action(&mut self, action: ShellAction) {
                self.immediate_actions.push(action);
            }
        }

        if batch.is_empty() {
            return Vec::new();
        }
        let policy = self.core.host_effect_policy_for_batch(&batch);
        let mut adapter = EguiHostEffectAdapter {
            views: &self.views,
            async_tx: &self.async_tx,
            repaint_ctx: &self.repaint_ctx,
            task_aborts: &mut self.task_aborts,
            pending_os_file_dialogs: &mut self.pending_os_file_dialogs,
            immediate_actions: Vec::new(),
        };
        scry_runtime::HostEffectExecutor::execute_runtime_batch(&policy, batch, &mut adapter);
        adapter.immediate_actions
    }

    pub(crate) fn trigger_plugin_file_dialog(
        &mut self,
        dialog_req: FileDialogRequest<RouterMessage>,
    ) {
        let immediate = self.execute_runtime_effect_batch(scry_runtime::RuntimeEffectBatch {
            file_dialogs: vec![dialog_req],
            ..Default::default()
        });
        for action in immediate {
            let _ = self.dispatch_shell(action);
        }
    }

    pub(crate) fn trigger_shell_settings_file_dialog(
        &mut self,
        dialog_req: FileDialogRequest<ShellSettingsMessage>,
        from_window: bool,
    ) {
        if !self.core.capabilities().native_file_dialogs
            || self.core.settings().profile().is_sandboxed
        {
            let msg = (dialog_req.on_picked)(None);
            self.apply_settings_event(SettingsEvent::ui(msg, from_window));
        } else {
            let on_picked = dialog_req.on_picked;
            self.spawn_os_file_dialog(dialog_req.spec, move |picked| {
                AsyncShellEvent::Settings(SettingsEvent::ui(on_picked(picked), from_window))
            });
        }
    }

    pub(crate) fn trigger_search_settings_file_dialog(
        &mut self,
        dialog_req: FileDialogRequest<scry_runtime::SettingsSearchAction>,
        from_window: bool,
    ) {
        if !self.core.capabilities().native_file_dialogs
            || self.core.settings().profile().is_sandboxed
        {
            let act = (dialog_req.on_picked)(None);
            match act {
                scry_runtime::SettingsSearchAction::Shell(smsg) => {
                    self.apply_settings_event(SettingsEvent::ui(smsg, from_window));
                }
                scry_runtime::SettingsSearchAction::Plugin(rmsg) => {
                    let _ = self.dispatch_shell(ShellAction::PluginMessage(rmsg));
                }
            }
        } else {
            let on_picked = dialog_req.on_picked;
            self.spawn_os_file_dialog(dialog_req.spec, move |picked| match on_picked(picked) {
                scry_runtime::SettingsSearchAction::Shell(smsg) => {
                    AsyncShellEvent::Settings(SettingsEvent::ui(smsg, from_window))
                }
                scry_runtime::SettingsSearchAction::Plugin(rmsg) => {
                    AsyncShellEvent::Plugin(rmsg)
                }
            });
        }
    }

    pub fn handle_external_open(&mut self, req: ExternalOpenRequest) {
        let _ = self.dispatch_shell(ShellAction::ExternalOpen(req));
    }

    pub fn open_settings(&mut self, section: Option<&str>) {
        let _ = self.dispatch_shell(ShellAction::OpenSettings {
            section: section.map(str::to_string),
        });
    }

    pub fn open_settings_tab(&mut self, section: Option<&str>) {
        let _ = self.dispatch_shell(ShellAction::OpenSettingsTab {
            window_id: None,
            section: section.map(str::to_string),
        });
    }

    pub fn apply_settings_event(&mut self, ev: SettingsEvent) {
        let _ = self.dispatch_shell(ShellAction::Settings(ev));
    }

    pub fn begin_keybind_recording(&mut self, target: KeybindDraftKey, from_window: bool) {
        self.pending_unfocus = true;
        self.core
            .settings_mut()
            .begin_keybind_recording(target, from_window);
    }

    pub fn active_keybind_recording(&self) -> Option<&KeybindRecordingState> {
        self.core.settings().active_keybind_recording()
    }

    pub fn cancel_keybind_recording(&mut self) -> bool {
        self.core.settings_mut().cancel_keybind_recording()
    }

    pub fn finish_keybind_recording(&mut self) -> bool {
        if !self.core.settings().is_recording_keybind() {
            return false;
        }
        let out = self
            .core
            .apply_settings_with(|settings, router| settings.finish_keybind_recording(router));
        let fx = self.core.apply_settings_outcome(out);
        self.apply_host_effects(fx);
        true
    }
}

pub(super) struct PendingOsFileDialog {
    pub(super) spec: FileDialogSpec,
    pub(super) on_picked: Box<dyn FnOnce(Option<PathBuf>) -> Option<AsyncShellEvent> + Send>,
}

fn build_os_file_dialog(
    spec: &FileDialogSpec,
    app_name: &str,
    parent: Option<&eframe::Frame>,
) -> rfd::FileDialog {
    let title = spec.formatted_window_title(app_name);
    let mut dlg = rfd::FileDialog::new().set_title(title);
    if let Some(frame) = parent {
        dlg = dlg.set_parent(frame);
    }
    if let Some(ref init) = spec.initial_path {
        if init.is_dir() {
            dlg = dlg.set_directory(init);
        } else {
            if let Some(parent_dir) = init.parent() {
                dlg = dlg.set_directory(parent_dir);
            }
            if let Some(fname) = init.file_name().and_then(|n| n.to_str()) {
                dlg = dlg.set_file_name(fname);
            }
        }
    }
    match &spec.kind {
        FileDialogKind::PickDirectory => {}
        FileDialogKind::PickFile {
            filter_name,
            extensions,
        }
        | FileDialogKind::PickSaveFile {
            filter_name,
            extensions,
        } => {
            let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
            if !ext_refs.is_empty() {
                dlg = dlg.add_filter(filter_name, &ext_refs);
            }
        }
    }
    dlg
}

fn run_built_os_file_dialog_blocking(
    dlg: rfd::FileDialog,
    kind: FileDialogKind,
) -> Option<PathBuf> {
    match kind {
        FileDialogKind::PickDirectory => dlg.pick_folder(),
        FileDialogKind::PickFile { .. } => dlg.pick_file(),
        FileDialogKind::PickSaveFile { .. } => dlg.save_file(),
    }
}

fn read_os_clipboard_blocking(kind: ClipboardReadKind) -> ClipboardReadData {
    let mut out = ClipboardReadData::default();
    let Ok(mut cb) = arboard::Clipboard::new() else {
        return out;
    };
    if matches!(kind, ClipboardReadKind::Files)
        && let Ok(files) = cb.get().file_list()
        && !files.is_empty()
    {
        out.files = files
            .into_iter()
            .map(scry_runtime::normalize_local_file_path)
            .collect();
    }
    if matches!(
        kind,
        ClipboardReadKind::Image | ClipboardReadKind::TextOrImage
    ) && let Ok(img_data) = cb.get_image()
        && let Some(rgba_img) = image::RgbaImage::from_raw(
            img_data.width as u32,
            img_data.height as u32,
            img_data.bytes.into_owned(),
        )
    {
        let mut buf = Vec::new();
        if image::DynamicImage::ImageRgba8(rgba_img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
            .is_ok()
        {
            out.image_png = Some(buf);
        }
    }
    if matches!(
        kind,
        ClipboardReadKind::Text | ClipboardReadKind::TextOrImage
    ) && let Ok(txt) = cb.get_text()
        && !txt.is_empty()
    {
        out.text = Some(txt);
    }
    out
}
