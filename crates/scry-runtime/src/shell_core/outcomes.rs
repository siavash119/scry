use std::collections::HashSet;

use scry_core::{
    AuthRecoveryAction, RouteMeta, ShellTabKind, TabId, TabModifyOp, WorkspaceEffects,
};

use crate::plugin::{
    ClipboardPayload, ClipboardReadKind, FocusTarget, PluginEvent, PluginOutcome,
    StreamScreenshotIntent,
};
use crate::route::{PluginRoute, SettingsStatus};
use crate::router::{RouterMessage, RuntimeRouter};
use crate::settings_controller::{
    SettingsController, SettingsEvent, SettingsOutcome, SettingsPluginHost,
};
use crate::workspace::{RuntimeWindowId, ShellWorkspace};

use super::{HostEffects, ShellAction, ShellCore, ShellFocusRequest, ViewLifecycleStep};

/// Applies shared toolkit-free [`PluginOutcome`] persistence and status mutations
/// (`save_settings` and `settings_status`) onto [`SettingsController`].
pub fn apply_plugin_outcome_core_mutations<H: SettingsPluginHost>(
    source_plugin_id: Option<&str>,
    settings: &mut SettingsController,
    router: &H,
    save_settings: bool,
    settings_status: Option<SettingsStatus>,
) {
    if save_settings && let Some(pid) = source_plugin_id {
        settings.save_plugin_settings(pid, router);
    }
    if let Some(st) = settings_status {
        settings.set_status(Some(st));
    }
}

/// Applies an inline `SettingsTab` section navigation (`scry://settings/<section>`) onto the
/// focused browser window ONLY when its active tab is already a `scry://settings` route,
/// updating `sidebar_url_input` via `on_active_uri` and recording `RouteHistory`
/// (`record_history: true`) so `Alt+[` / `Alt+]` step backward and forward through visited
/// settings sections.
pub fn apply_settings_tab_section_update(
    workspace: &mut ShellWorkspace,
    section: &str,
    on_active_uri: impl FnOnce(RuntimeWindowId, String),
) -> Option<WorkspaceEffects<RuntimeWindowId, PluginRoute>> {
    let wid = workspace.focused_id()?;
    let active_id = workspace.window(wid).and_then(|w| {
        let act = w.active_tab()?;
        matches!(&act.kind, ShellTabKind::View(r) if r.is_settings()).then_some(act.id)
    })?;
    let new_route = PluginRoute::settings(Some(section));
    if let Some(uri) = new_route.canonical_uri() {
        on_active_uri(wid, uri);
    }
    Some(workspace.modify_tab(
        wid,
        TabModifyOp::UpdateRouteInPlace {
            tab_id: active_id,
            title: Some("Settings".to_string()),
            kind: ShellTabKind::View(new_route),
            record_history: true,
        },
    ))
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + crate::settings_controller::SettingsPluginHost,
{
    pub fn apply_plugin_outcome(
        &mut self,
        source_plugin_id: Option<&str>,
        outcome: PluginOutcome<PluginRoute, RouterMessage>,
    ) -> HostEffects {
        let mut fx = self.apply_plugin_outcome_internal(source_plugin_id, outcome);
        if self.settle_capture {
            self.buffer_settle_effects(&mut fx);
        }
        fx
    }

    pub fn apply_settings_outcome(&mut self, out: SettingsOutcome) -> HostEffects {
        let mut fx = self.apply_settings_outcome_internal(out);
        if self.settle_capture {
            self.buffer_settle_effects(&mut fx);
        }
        fx
    }

    pub(super) fn apply_plugin_outcome_internal(
        &mut self,
        source_plugin_id: Option<&str>,
        outcome: PluginOutcome<PluginRoute, RouterMessage>,
    ) -> HostEffects {
        self.apply_plugin_outcome_with_skip(source_plugin_id, outcome, None)
    }

    pub(super) fn apply_plugin_outcome_with_skip(
        &mut self,
        source_plugin_id: Option<&str>,
        outcome: PluginOutcome<PluginRoute, RouterMessage>,
        skip_container: Option<TabId>,
    ) -> HostEffects {
        let mutated_tabs = if !self.syncing_container_inputs {
            source_plugin_id
                .map(|pid| self.router.as_mut().take_plugin_mutated_tabs(pid))
                .unwrap_or_default()
        } else {
            HashSet::new()
        };
        let mut fx = HostEffects::none();
        fx.plugin_tasks.extend(outcome.tasks);

        if outcome.save_settings || outcome.settings_status.is_some() {
            fx.view_events.push(ViewLifecycleStep::PluginSettingsSynced);
        }
        let explicit_plugin_status = outcome.settings_status.clone();
        apply_plugin_outcome_core_mutations(
            source_plugin_id,
            &mut self.settings,
            &self.router,
            outcome.save_settings,
            outcome.settings_status,
        );

        if let Some(pid) = source_plugin_id
            && !outcome.scroll_intents.is_empty()
        {
            fx.scroll_intents
                .push((pid.to_string(), outcome.scroll_intents));
        }

        if let Some(cycle) = outcome.focus_cycle {
            fx.focus_requests.push(ShellFocusRequest::Cycle {
                reverse: cycle.reverse,
            });
        }
        if let Some(target) = outcome.focus_target {
            match target {
                FocusTarget::FilterPostsInput(tid) => {
                    fx.focus_requests
                        .push(ShellFocusRequest::FilterPostsInput(tid));
                }
                FocusTarget::PluginInput { role, select_all } => {
                    if let Some(pid) = source_plugin_id {
                        fx.focus_requests.push(ShellFocusRequest::PluginInput {
                            plugin_id: pid.to_string(),
                            role,
                            select_all,
                        });
                    }
                }
                FocusTarget::Unfocus => {
                    fx.focus_requests.push(ShellFocusRequest::Unfocus);
                }
            }
        }

        if let Some(payload) = outcome.clipboard_write {
            self.sandbox_clipboard = Some(payload.clone());
            if self.capabilities.image_clipboard
                || matches!(payload, ClipboardPayload::Text(_))
            {
                fx.clipboard_writes.push(payload);
            }
        }
        let mut immediate_followups: Vec<RouterMessage> = Vec::new();
        for read_req in outcome.clipboard_reads {
            if !self.capabilities.image_clipboard && read_req.kind == ClipboardReadKind::Image {
                let data = self.read_sandbox_clipboard(ClipboardReadKind::Image);
                immediate_followups.push((read_req.on_read)(data));
            } else {
                fx.clipboard_reads.push(read_req);
            }
        }
        for dlg in outcome.file_dialogs {
            if self.capabilities.native_file_dialogs {
                fx.file_dialogs.push(dlg);
            } else {
                immediate_followups.push((dlg.on_picked)(None));
            }
        }
        if let Some(pid) = source_plugin_id {
            for sreq in outcome.screenshot_requests {
                if self.capabilities.offscreen_capture {
                    fx.screenshot_requests.push((pid.to_string(), sreq));
                } else {
                    immediate_followups.push((sreq.on_complete)(Err(
                        "Offscreen screenshot capture disabled by host capabilities".to_string(),
                    )));
                }
            }
        }
        if !immediate_followups.is_empty() {
            let ctx = self.make_plugin_update_ctx(None);
            for msg in immediate_followups {
                let follow_pid = msg.plugin_id.clone();
                let follow_out = self.router.as_mut().update_plugin(
                    &self.workspace,
                    ctx,
                    &mut self.media,
                    msg,
                );
                fx.merge(self.apply_plugin_outcome_internal(Some(&follow_pid), follow_out));
            }
        }

        let has_ws_mutations = !outcome.badge_updates.is_empty()
            || !outcome.title_updates.is_empty()
            || !outcome.route_updates.is_empty()
            || !outcome.nav_actions.is_empty()
            || !outcome.private_nav_actions.is_empty();
        if has_ws_mutations {
            let mut ws_fx = WorkspaceEffects::default();
            for (tid, title) in outcome.title_updates {
                ws_fx.merge(
                    self.workspace
                        .modify_tab_by_id(tid, TabModifyOp::Rename { tab_id: tid, title }),
                );
            }
            let mut notification_icons: std::collections::HashMap<TabId, std::path::PathBuf> =
                std::collections::HashMap::new();
            for (tid, icon_path) in outcome.notification_icon_updates {
                notification_icons.insert(tid, icon_path);
            }
            for (tid, badge) in outcome.badge_updates {
                let icon_opt = notification_icons.get(&tid).map(std::path::PathBuf::as_path);
                self.maybe_emit_badge_notification(tid, &badge, icon_opt);
                ws_fx.merge(
                    self.workspace
                        .modify_tab_by_id(tid, TabModifyOp::SetBadge { tab_id: tid, badge }),
                );
            }
            for upd in outcome.route_updates {
                let new_title = upd.new_title.unwrap_or_else(|| upd.route.title.clone());
                let new_uri = (!upd.route.uri.is_empty()).then(|| upd.route.uri.clone());
                let new_kind = ShellTabKind::View(upd.route);
                if let Some(wid) = self.workspace.window_containing_tab(upd.tab_id) {
                    let is_active = self
                        .workspace
                        .window(wid)
                        .is_some_and(|w| w.active_tab_id() == Some(upd.tab_id));
                    let prev = if upd.record_history {
                        self.capture_tab_kind_and_scroll(upd.tab_id)
                    } else {
                        None
                    };
                    let upd_fx = self.workspace.modify_tab(
                        wid,
                        TabModifyOp::UpdateRouteInPlace {
                            tab_id: upd.tab_id,
                            title: Some(new_title),
                            kind: new_kind,
                            record_history: upd.record_history,
                        },
                    );
                    if upd.record_history {
                        self.stamp_back_history_scroll_if_kind_changed(wid, upd.tab_id, prev);
                    }
                    ws_fx.merge(upd_fx);
                    if is_active && let Some(uri) = new_uri {
                        self.chrome.entry(wid).or_default().sidebar_url_input = uri;
                    }
                }
            }
            for (src, nav) in outcome.nav_actions {
                let target_wid = src
                    .and_then(|tid| self.workspace.window_containing_tab(tid))
                    .or_else(|| self.workspace.focused_id());
                if let Some(wid) = target_wid {
                    ws_fx.merge(self.exec_nav_in_window(wid, src, nav));
                }
            }
            for (src, nav) in outcome.private_nav_actions {
                let target_wid = src
                    .and_then(|tid| self.workspace.window_containing_tab(tid))
                    .or_else(|| self.workspace.focused_id());
                if let Some(wid) = target_wid {
                    let update_matched = Self::should_update_matched_in_place(&nav);
                    let router_ref = self.router.as_ref();
                    ws_fx.merge(self.workspace.navigate_in_window_with_privacy(
                        wid,
                        src,
                        true,
                        nav,
                        |a, b| router_ref.routes_match(a, b),
                        update_matched,
                    ));
                }
            }
            fx.merge(self.commit_workspace_effects(ws_fx));
        }

        for req in outcome.cross_url_actions {
            fx.merge(self.handle_cross_url_internal(req));
        }
        if let Some(sec) = outcome.open_settings_section {
            fx.merge(self.open_settings_internal(if sec.is_empty() {
                None
            } else {
                Some(&sec)
            }));
        }
        if let Some(req) = outcome.open_lightbox {
            fx.merge(self.open_media_lightbox_internal(self.workspace.focused_id(), req));
        }
        for req in outcome.saved_media_exports {
            fx.merge(self.start_saved_media_export_internal(req));
        }
        for cmd in outcome.shell_commands {
            fx.merge(self.execute_shell_command_internal(self.workspace.focused_id(), cmd));
        }
        if let Some(pid) = source_plugin_id {
            for pact in outcome.panel_actions {
                fx.merge(self.handle_plugin_panel_action_internal(pid, pact));
            }
            for req in outcome.auth_recovery_requests {
                if req.action == AuthRecoveryAction::OpenBrowser {
                    let trimmed = req.browser_url.trim();
                    if !trimmed.is_empty() {
                        self.recorded_external_urls.push(trimmed.to_string());
                        self.settings.launch_auth_recovery_url(trimmed);
                    }
                } else {
                    let set_out =
                        self.settings
                            .handle_auth_recovery_request(pid, req, &mut self.router);
                    fx.merge(self.apply_settings_outcome_internal(set_out));
                }
            }
        }
        if !outcome.shell_settings_messages.is_empty() {
            for smsg in outcome.shell_settings_messages {
                let out = self
                    .settings
                    .handle(SettingsEvent::ui(smsg, false), self.router.as_mut());
                fx.merge(self.apply_settings_outcome(out));
            }
            if let Some(st) = explicit_plugin_status {
                self.settings.set_status(Some(st));
            }
        }
        for t_intent in outcome.tab_toasts {
            self.push_tab_toast(t_intent.tab_id, t_intent.toast, t_intent.ttl);
        }
        for s_intent in outcome.stream_screenshot_intents {
            match s_intent {
                StreamScreenshotIntent::Capture { tab_id, scope } => {
                    fx.merge(self.start_tab_screenshot_internal(
                        tab_id,
                        scope,
                        None,
                        source_plugin_id,
                    ));
                }
                StreamScreenshotIntent::SaveAs { tab_id } => {
                    fx.merge(self.start_save_screenshot_as_internal(tab_id, source_plugin_id));
                }
            }
        }
        if !self.syncing_container_inputs && (!mutated_tabs.is_empty() || skip_container.is_some())
        {
            let mut skip_set = HashSet::new();
            if let Some(cid) = skip_container {
                skip_set.insert(cid);
            }
            let (sync_fx, _) = self.refresh_and_sync_plugin_merged_containers(
                source_plugin_id,
                &mutated_tabs,
                &skip_set,
            );
            fx.merge(sync_fx);
        }
        fx
    }

    pub(super) fn apply_settings_outcome_internal(&mut self, out: SettingsOutcome) -> HostEffects {
        let mut fx = HostEffects::none();
        self.media
            .set_residency_config(self.settings.media_residency_config());
        if out.purge_media_caches {
            let purged = self.media.purge_cached_media();
            fx.purged_private_media_keys.extend(purged);
        }
        let active_tab = self
            .workspace
            .focused_window()
            .and_then(|w| w.active_tab_id());
        fx.plugin_tasks.extend(
            self.router
                .as_mut()
                .sync_shell_settings_with_tasks(&self.settings, active_tab),
        );
        self.settings
            .sync_cookie_import_sources_to_host(&self.router);
        fx.view_events.push(ViewLifecycleStep::ShellSettingsChanged);
        fx.view_events.push(ViewLifecycleStep::PluginSettingsSynced);

        for (pid, res) in out.auth_recovery_resolutions {
            let ctx = self.make_plugin_update_ctx(None);
            fx.merge(self.dispatch_plugin_event_and_record(
                &pid,
                ctx,
                PluginEvent::AuthRecoveryResolved(res),
            ));
        }

        if out.unfocus_inputs {
            fx.focus_requests.push(ShellFocusRequest::Unfocus);
        }
        if let Some(payload) = out.clipboard_write {
            self.sandbox_clipboard = Some(payload.clone());
            if self.capabilities.image_clipboard
                || matches!(payload, ClipboardPayload::Text(_))
            {
                fx.clipboard_writes.push(payload);
            }
        }
        if let Some(read_req) = out.clipboard_read {
            if !self.capabilities.image_clipboard && read_req.kind == ClipboardReadKind::Image {
                let data = self.read_sandbox_clipboard(ClipboardReadKind::Image);
                let sev = (read_req.on_read)(data);
                let follow = self.settings.handle(sev, &mut self.router);
                fx.merge(self.apply_settings_outcome_internal(follow));
            } else {
                fx.settings_clipboard_reads.push(read_req);
            }
        }
        if let Some(fut) = out.async_task {
            fx.shell_tasks.push(Box::pin(async move {
                ShellAction::Settings(fut.await)
            }));
        }
        if let Some(picker) = out.picker_request {
            if self.capabilities.native_file_dialogs {
                fx.settings_pickers.push(picker);
            } else {
                match crate::host_effects::settings_picker_followup_action(picker, None) {
                    ShellAction::Settings(sev) => {
                        let follow = self.settings.handle(sev, &mut self.router);
                        fx.merge(self.apply_settings_outcome_internal(follow));
                    }
                    other => {
                        fx.merge(self.dispatch_inner(other));
                    }
                }
            }
        }
        if out.close_window {
            self.settings.mark_window_closed();
            fx.close_settings_window = true;
        }
        if let Some(sec) = out.select_tab_section {
            let chrome = &mut self.chrome;
            if let Some(ws_fx) =
                apply_settings_tab_section_update(&mut self.workspace, &sec, |wid, uri| {
                    chrome.entry(wid).or_default().sidebar_url_input = uri;
                })
            {
                fx.merge(self.commit_workspace_effects(ws_fx));
            }
        }
        if out.clear_closed_history {
            let ws_fx = self.workspace.clear_all_closed_history_both_scopes();
            fx.merge(self.commit_workspace_effects(ws_fx));
        }
        if let Some(also_save) = out.rebind_plugins {
            let ctx = self.make_plugin_update_ctx(None);
            let pids: Vec<&'static str> = self.router.as_ref().registered_ids();
            for pid in pids {
                let mut pctx = self
                    .settings
                    .profile()
                    .plugin_context_for(pid, &self.settings);
                pctx.proxy_policy = self.effective_proxy_policy_for_plugin(pid);
                fx.merge(self.dispatch_plugin_event_and_record(
                    pid,
                    ctx,
                    PluginEvent::ProfilePathsChanged(Box::new(pctx)),
                ));
                if also_save {
                    self.settings.save_plugin_settings(pid, &self.router);
                }
            }
            self.broadcast_proxy_policies();
        }
        if out.activate_current_tab
            && let Some(wid) = self.workspace.focused_id()
        {
            let ctx = self.make_plugin_update_ctx(Some(wid));
            let is_standalone = self.settings.profile().is_standalone;
            let custom = &self.custom_container_plugins;
            let steps = self
                .router
                .as_mut()
                .activate_window_current_tab_detailed_with_container_filter(
                    &self.workspace,
                    wid,
                    ctx,
                    &mut self.media,
                    &self.settings,
                    is_standalone,
                    |pid| custom.as_ref().is_none_or(|s| s.contains(pid)),
                );
            for step in steps {
                if let Some(ev) = step.event {
                    fx.view_events.push(ViewLifecycleStep::PluginEvent {
                        plugin_id: step.plugin_id.clone(),
                        ctx: step.ctx,
                        event: ev,
                        tab_reset: step.tab_reset,
                        scroll_intents: step.outcome.scroll_intents.clone(),
                    });
                }
                fx.merge(self.apply_plugin_outcome_internal(Some(&step.plugin_id), step.outcome));
            }
        }
        if out.save_session
            && let Some(json) = self.workspace.to_session_json()
        {
            self.settings.persist_session_json(&json);
            fx.session_saved = true;
        }
        fx.merge(self.close_inactive_tab_scoped_panels());
        fx
    }

    /// Evaluates opt-in `DesktopNotificationMode` when a non-private tab's `TabBadge` increments.
    /// Strictly suppressed for all `PrivateTab`s, `PrivateWindow`s, `Container` rollups (children
    /// inherit watched status and notify individually), and the active tab of the currently
    /// OS-focused window.
    fn maybe_emit_badge_notification(
        &mut self,
        tid: TabId,
        new_badge: &scry_core::TabBadge,
        post_thumb_icon: Option<&std::path::Path>,
    ) {
        let mode = self.settings.desktop_notifications;
        if mode == scry_core::DesktopNotificationMode::Off {
            return;
        }
        let Some((wid, node, is_priv)) = self.workspace.get_tab_with_window(tid) else {
            return;
        };
        if is_priv || node.is_container() {
            return;
        }
        if self.os_focused_window == Some(wid)
            && self
                .workspace
                .window(wid)
                .is_some_and(|w| w.active_tab_id() == Some(tid))
        {
            return;
        }

        let is_watched = self.workspace.is_tab_effectively_watched(tid);
        let highlight_delta = new_badge
            .highlight_count
            .saturating_sub(node.badge.highlight_count);
        let unread_delta = new_badge
            .primary_count
            .saturating_sub(node.badge.primary_count);
        let label = new_badge
            .highlight_label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("highlight");

        let notify_unread = (mode == scry_core::DesktopNotificationMode::AllUnread
            || (mode == scry_core::DesktopNotificationMode::HighlightsAndWatched && is_watched))
            && unread_delta > 0;

        let body = if notify_unread {
            let base = if unread_delta == 1 {
                "+1 new item".to_string()
            } else {
                format!("+{unread_delta} new items")
            };
            if highlight_delta > 0 {
                format!("{base} ({highlight_delta} {label})")
            } else {
                base
            }
        } else if highlight_delta > 0 {
            if highlight_delta == 1 {
                format!("+1 new {label} activity")
            } else {
                format!("+{highlight_delta} new {label} activities")
            }
        } else {
            return;
        };

        let title = if node.title.trim().is_empty() {
            self.settings.profile().app_name.clone()
        } else {
            node.title.clone()
        };
        let icon_variant = self.settings.shell_settings().app_icon_variant();
        let effective_icon: Option<std::path::PathBuf> = post_thumb_icon
            .filter(|p| p.is_file())
            .map(std::path::Path::to_path_buf)
            .or_else(|| {
                crate::profile::ensure_default_notification_icon_for_variant(
                    &self.settings.profile().cache_dir,
                    icon_variant,
                )
            });
        const MAX_RECORDED_NOTIFICATIONS: usize = 64;
        if self.recorded_notifications.len() >= MAX_RECORDED_NOTIFICATIONS {
            let overflow = self.recorded_notifications.len() + 1 - MAX_RECORDED_NOTIFICATIONS;
            self.recorded_notifications.drain(0..overflow);
        }
        self.recorded_notifications
            .push(crate::shell_core::DesktopNotificationRecord {
                tab_id: tid,
                title: title.clone(),
                body: body.clone(),
                icon_path: effective_icon.clone(),
            });
        if !self.settings.profile().is_sandboxed {
            crate::profile::send_desktop_notification(
                &self.settings.profile().app_name,
                &title,
                &body,
                effective_icon.as_deref(),
            );
        }
    }
}
