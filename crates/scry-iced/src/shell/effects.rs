//! `ShellCore` dispatch, `HostEffects` execution, `RuntimeEffectBatch` scheduling,
//! settings/window delegation helpers, and OS clipboard read helpers for `scry-iced`.

use super::*;

impl BrowserShell {
    fn resolve_cached_clipboard_read(&self, kind: ClipboardReadKind) -> Option<ClipboardReadData> {
        let core_data = self.core.read_internal_clipboard(kind);
        if core_data.text.is_some()
            || core_data.image_png.is_some()
            || !core_data.files.is_empty()
        {
            return Some(core_data);
        }
        let content = self.last_clipboard_content.as_ref()?;
        if kind == ClipboardReadKind::Text
            && matches!(content, iced::clipboard::Content::Image(_))
        {
            return None;
        }
        if kind == ClipboardReadKind::Image
            && !matches!(content, iced::clipboard::Content::Image(_))
        {
            return None;
        }
        if kind == ClipboardReadKind::Files
            && !matches!(content, iced::clipboard::Content::Files(_))
        {
            return None;
        }
        let data = clipboard_content_to_read_data(content);
        match kind {
            ClipboardReadKind::Text => data.text.is_some().then_some(data),
            ClipboardReadKind::Image => data.image_png.is_some().then_some(data),
            ClipboardReadKind::Files => (!data.files.is_empty()).then_some(data),
            ClipboardReadKind::TextOrImage => {
                (data.text.as_deref().is_some_and(|s| !s.is_empty()) || data.image_png.is_some())
                    .then_some(data)
            }
        }
    }


    // --- ShellCore Dispatch & HostEffects Execution ---


    pub(crate) fn dispatch_core(&mut self, action: ShellAction) -> Task<ShellMessage> {
        self.flush_dirty_panel_ui_to_core();
        let fx = self.core.dispatch(action);
        self.apply_host_effects(fx)
    }

    pub(crate) fn commit(
        &mut self,
        ws_fx: WorkspaceEffects<RuntimeWindowId, PluginRoute>,
    ) -> Task<ShellMessage> {
        self.flush_dirty_panel_ui_to_core();
        let fx = self.core.commit_workspace(ws_fx);
        self.apply_host_effects(fx)
    }

    pub(super) fn apply_host_effects(&mut self, fx: HostEffects) -> Task<ShellMessage> {
        self.apply_host_effects_with_policy(fx, true, true)
    }

    pub(super) fn apply_host_effects_with_policy(
        &mut self,
        fx: HostEffects,
        open_os_windows: bool,
        emit_os_window_close: bool,
    ) -> Task<ShellMessage> {
        let mut tasks: Vec<Task<ShellMessage>> = Vec::new();

        self.sync_smooth_scrolling_prefs();
        self.settings_chrome.sync_palettes(self.core.settings());
        self.settings_chrome
            .sync_text_areas(self.core.settings(), Some(self.core.router()));

        let focused_iid = self.focused_window_id();
        let window_ids = &self.window_ids;
        let mut sync_modal_scroll = |is_open: bool,
                                     window_id: Option<scry_runtime::RuntimeWindowId>,
                                     item_count: usize,
                                     selected_idx: usize,
                                     selection_rev: u64,
                                     last_rev: &mut u64,
                                     last_idx: &mut usize,
                                     scroll_id_fn: fn(Option<iced::window::Id>) -> iced::widget::Id,
                                     row_id_fn: fn(Option<iced::window::Id>, usize) -> iced::widget::Id| {
            if is_open && selection_rev != *last_rev {
                *last_rev = selection_rev;
                if item_count > 0 {
                    let iid = window_id
                        .and_then(|rwid| window_ids.to_iced(rwid))
                        .or(focused_iid);
                    let sel_idx = selected_idx.min(item_count - 1);
                    let is_down = sel_idx >= *last_idx;
                    *last_idx = sel_idx;
                    tasks.push(crate::scroll_ops::scroll_into_view(
                        scroll_id_fn(iid),
                        row_id_fn(iid, sel_idx),
                        scry_core::ScrollAlignmentMode::FocusStep { is_down },
                    ));
                }
            }
        };

        let qs = self.core.quick_switcher();
        if !qs.is_open {
            self.quick_switcher_scroll_y = 0.0;
        }
        sync_modal_scroll(
            qs.is_open,
            qs.window_id,
            qs.items.len(),
            qs.selected_idx,
            qs.selection_rev,
            &mut self.last_quick_switcher_selection_rev,
            &mut self.last_quick_switcher_selected_idx,
            quick_switcher_scroll_id,
            quick_switcher_row_id,
        );

        let ots = self.core.open_tabs_search();
        if !ots.is_open {
            self.open_tabs_search_scroll_y = 0.0;
        }
        sync_modal_scroll(
            ots.is_open,
            ots.window_id,
            ots.hits.len(),
            ots.selected_idx,
            ots.selection_rev,
            &mut self.last_open_tabs_search_selection_rev,
            &mut self.last_open_tabs_search_selected_idx,
            open_tabs_search_scroll_id,
            open_tabs_search_row_id,
        );

        let lb = self.core.media_lightbox();
        let lb_key = crate::media_lightbox::FilmstripSyncKey {
            visible: lb.is_open && lb.show_filmstrip(),
            open_gen: lb.open_gen,
            index: lb.index,
            total: lb.items.len(),
        };
        let prev_lb_key = self.last_lightbox_filmstrip_key;
        self.last_lightbox_filmstrip_key = lb_key;
        if !lb_key.visible {
            self.lightbox_filmstrip_viewport.scroll_y = 0.0;
        } else if lb_key != prev_lb_key {
            let ui_font_size = self.core.settings().shell_settings().ui_font_size;
            let opening_or_reloading = !prev_lb_key.visible
                || lb_key.open_gen != prev_lb_key.open_gen
                || lb_key.total != prev_lb_key.total;
            let already_visible = !opening_or_reloading
                && crate::media_lightbox::filmstrip_index_is_visible(
                    lb_key.index,
                    ui_font_size,
                    self.lightbox_filmstrip_viewport,
                );
            if !already_visible {
                let target_y = crate::media_lightbox::filmstrip_scroll_y_for_index(
                    lb_key.index,
                    lb_key.total,
                    ui_font_size,
                    self.lightbox_filmstrip_viewport.viewport_h,
                );
                self.lightbox_filmstrip_viewport.scroll_y = target_y;
                tasks.push(crate::media_lightbox::filmstrip_scroll_to_index_task(
                    lb_key.index,
                    lb_key.total,
                    ui_font_size,
                    self.lightbox_filmstrip_viewport.viewport_h,
                ));
            }
        }

        // 1. Closed OS browser windows
        for wid in &fx.closed_windows {
            self.window_positions.remove(wid);
            self.last_scrolled_sidebar_tabs.remove(wid);
            self.sidebar_scroll_viewports.remove(wid);
            if let Some(iid) = self.window_ids.to_iced(*wid) {
                self.window_scale_factors.remove(&iid);
                if emit_os_window_close {
                    tasks.push(iced::window::close(iid));
                }
            }
        }
        self.window_ids.sync_from_workspace(self.core.workspace());

        // 2. Newly opened OS browser windows
        if !fx.opened_windows.is_empty() && open_os_windows {
            if self.core.suppress_os_window_creation_while_hidden() {
                let primary_id = self.core.workspace().primary_id();
                let deferred: Vec<RuntimeWindowId> = fx
                    .opened_windows
                    .iter()
                    .map(|&(rid, _)| rid)
                    .filter(|&rid| self.primary_os_window_opened || Some(rid) != primary_id)
                    .collect();
                self.core.record_hidden_tray_windows(deferred);
            } else {
                let was_primary_opened = self.primary_os_window_opened;
                let main_task = self.ensure_main_window_opened();
                tasks.push(main_task);

                for (idx, (rid, geom)) in fx.opened_windows.iter().copied().enumerate() {
                    if !was_primary_opened
                        && idx == 0
                        && Some(rid) == self.core.workspace().primary_id()
                    {
                        continue;
                    }
                    let w = geom.width.max(480.0);
                    let h = geom.height.max(360.0);
                    let icon_variant = self.app_icon_variant();
                    let (real_wid, open_task) = iced::window::open(Self::window_settings(
                        &self.core.settings().profile().app_id,
                        w,
                        h,
                        iced::window::Position::Default,
                        icon_variant,
                        !self.core.is_hidden_in_tray(),
                    ));
                    self.bind_os_window_id(rid, real_wid);
                    tasks.push(open_task.map(ShellMessage::AppWindowOpened));
                }
            }
        }

        if let Some(dragged) = self.dragged_tab
            && !self.core.workspace().all_live_tab_ids().contains(&dragged)
        {
            self.cancel_drag_state();
        }

        if let Some(blink_tid) = fx.matched_existing_tab {
            self.tab_blink = Some(TabBlinkState {
                tab_id: blink_tid,
                start_time: std::time::Instant::now(),
            });
        }

        // Scroll tree sidebar to keep newly selected or re-focused active tab visible
        let smooth_kb_sidebar = self.core.settings().smooth_keyboard_scrolling;
        for rid in self.core.workspace().window_ids().to_vec() {
            if let Some(win) = self.core.workspace().window(rid) {
                if let Some(active_tid) = win.active_tab_id() {
                    let prev_tid = self.last_scrolled_sidebar_tabs.insert(rid, active_tid);
                    let force_reveal = fx.matched_existing_tab == Some(active_tid);
                    if prev_tid != Some(active_tid) {
                        if let Some(saved_y) =
                            self.core.unified_feed_stream(active_tid).map(|s| s.scroll_y)
                            && saved_y.is_finite()
                            && saved_y >= 0.0
                        {
                            let y = saved_y.max(0.0);
                            if let Some(ctrl) = self.feed_ui.get_mut(active_tid) {
                                ctrl.stream.scroll_y = y;
                                if y > 0.0 {
                                    ctrl.stream.suppress_next_scroll_focus_clamp = true;
                                }
                            }
                            tasks.push(iced::widget::operation::scrollable::scroll_to(
                                unified_feed_scroller_id(active_tid),
                                iced::widget::operation::scrollable::AbsoluteOffset {
                                    x: None,
                                    y: Some(y),
                                },
                                crate::scroll_ops::scroll_animation(false),
                            ));
                        } else if win.active_tab().is_some_and(|n| {
                            matches!(&n.kind, scry_core::ShellTabKind::View(r) if r.is_archive())
                        }) {
                            let y = self.archive_stream.stream.scroll_y.max(0.0);
                            if y > 0.0 {
                                self.archive_stream.stream.suppress_next_scroll_focus_clamp = true;
                            }
                            tasks.push(iced::widget::operation::scrollable::scroll_to(
                                crate::archive_explorer::archive_explorer_scroller_id(),
                                iced::widget::operation::scrollable::AbsoluteOffset {
                                    x: None,
                                    y: Some(y),
                                },
                                crate::scroll_ops::scroll_animation(false),
                            ));
                        } else if win
                            .active_tab()
                            .is_some_and(|n| matches!(n.kind, scry_core::ShellTabKind::Container))
                        {
                            let y = self.core.folder_overview_scroll(active_tid).max(0.0);
                            tasks.push(iced::widget::operation::scrollable::scroll_to(
                                crate::default_views::folder_overview_scroller_id(active_tid),
                                iced::widget::operation::scrollable::AbsoluteOffset {
                                    x: None,
                                    y: Some(y),
                                },
                                crate::scroll_ops::scroll_animation(false),
                            ));
                        }
                    }
                    if win.geometry.sidebar_visible && (prev_tid != Some(active_tid) || force_reveal)
                    {
                        let iced_wid = self.to_iced_wid(rid);
                        tasks.push(crate::scroll_ops::scroll_into_view_with_inset_animated(
                            sidebar_tabs_scrollable_id(iced_wid),
                            sidebar_tab_row_id(iced_wid, active_tid),
                            crate::scroll_ops::ScrollAlignmentMode::CollapsedCard,
                            0.0,
                            smooth_kb_sidebar,
                        ));
                    }
                } else {
                    self.last_scrolled_sidebar_tabs.remove(&rid);
                }
            }
        }

        // 3. SettingsWindow open / close
        if let Some(ref sec) = fx.open_settings_window {
            tasks.push(self.settings_chrome.open_window(
                self.core.settings_mut(),
                Some(sec),
                ShellMessage::SettingsWindowOpened,
            ));
        }
        if fx.close_settings_window {
            tasks.push(self.settings_chrome.close_window(self.core.settings_mut()));
        }

        // 4. Purged private media & clipboard cache cleanup
        if !fx.purged_private_media_keys.is_empty() {
            self.media_cache
                .purge_private_keys(&fx.purged_private_media_keys);
            self.last_clipboard_content = None;
        }
        if self.core.sandbox_clipboard().is_none()
            && fx.view_events.iter().any(|s| {
                matches!(
                    s,
                    scry_runtime::ViewLifecycleStep::PurgeAllPrivate
                        | scry_runtime::ViewLifecycleStep::TabStashed {
                            is_private: true,
                            ..
                        }
                )
            })
        {
            self.last_clipboard_content = None;
        }

        // 5. View lifecycle steps & view scroll tasks (disjoint borrow of `self.views` + `self.core`)
        {
            let shell_settings_clone = self.core.settings().shell_settings().clone();
            let update_ctx = self.core.make_plugin_update_ctx(None);
            let (runtime, workspace) = self.core.router_mut_and_workspace();
            let mut dispatched_scroll_intents: Vec<(&str, &scry_runtime::ScrollIntent)> =
                Vec::new();
            for step in &fx.view_events {
                match step {
                    scry_runtime::ViewLifecycleStep::PluginUpdated {
                        plugin_id,
                        scroll_intents,
                        ..
                    }
                    | scry_runtime::ViewLifecycleStep::PluginEvent {
                        plugin_id,
                        scroll_intents,
                        ..
                    } => {
                        for intent in scroll_intents {
                            dispatched_scroll_intents.push((plugin_id.as_str(), intent));
                        }
                    }
                    _ => {}
                }
                let view_task = self.views.apply_view_lifecycle(
                    step,
                    runtime,
                    workspace,
                    &mut self.media_cache,
                    &shell_settings_clone,
                );
                tasks.push(view_task.map(ShellMessage::Plugin));
            }
            for (pid, intents) in &fx.scroll_intents {
                let remaining: Vec<scry_runtime::ScrollIntent> = intents
                    .iter()
                    .filter(|intent| {
                        !dispatched_scroll_intents
                            .iter()
                            .any(|(dpid, di)| *dpid == pid.as_str() && *di == *intent)
                    })
                    .cloned()
                    .collect();
                if !remaining.is_empty() {
                    for intent in remaining {
                        let mut intent_ctx = update_ctx;
                        if let Some(target_wid) = workspace.window_containing_tab(intent.tab_id) {
                            intent_ctx.current_window = Some(target_wid);
                            if let Some(win) = workspace.window(target_wid) {
                                intent_ctx.active_tab = win.active_tab_id();
                                intent_ctx.is_private =
                                    win.tab_tree().is_private_context(intent_ctx.active_tab);
                                intent_ctx.window_size = scry_core::Size2D::new(
                                    win.geometry.width,
                                    win.geometry.height,
                                );
                            }
                        }
                        let view_task = self.views.apply_scroll_intents(
                            pid,
                            runtime,
                            workspace,
                            intent_ctx,
                            &mut self.media_cache,
                            std::slice::from_ref(&intent),
                        );
                        tasks.push(view_task.map(ShellMessage::Plugin));
                    }
                }
            }
        }

        // 6. Sync DockablePanel UI & UnifiedFeed UI stores with ShellCore
        if fx
            .view_events
            .iter()
            .any(|s| matches!(s, scry_runtime::ViewLifecycleStep::PurgeAllPrivate))
        {
            self.feed_ui.purge_all_private();
        }
        if !fx.purged_private_media_keys.is_empty() {
            self.media_cache
                .purge_private_keys(&fx.purged_private_media_keys);
        }
        self.media_cache.sync_evictions();
        tasks.push(self.sync_panel_ui_from_core(&fx.opened_auxiliary_panels));
        self.sync_feed_ui_from_core();
        self.sync_window_icons(&mut tasks);

        for (cid, op) in fx.unified_feed_scroll_ops {
            tasks.push(self.execute_unified_feed_scroll_op(cid, op));
        }

        self.archive_stream
            .set_scroll_prefs(self.core.settings().scroll_prefs());
        self.archive_stream.stream.focused_idx = self.core.archive_explorer().focused_idx();
        for op in fx.archive_scroll_ops {
            tasks.push(self.execute_archive_scroll_op(op));
        }
        let archive_load_fx = self.core.ensure_archive_explorer_loaded();
        if !archive_load_fx.shell_tasks.is_empty() {
            tasks.push(self.apply_host_effects(archive_load_fx));
        }

        // 7. Focus requests
        for freq in fx.focus_requests {
            match freq {
                ShellFocusRequest::SidebarUrlInput(rid) => {
                    tasks.push(focus_and_select_all(sidebar_url_input_id(
                        self.to_iced_wid(rid),
                    )));
                }
                ShellFocusRequest::BottomSearchInput(rid) => {
                    let iid = self.to_iced_wid(rid).or_else(|| self.focused_window_id());
                    tasks.push(focus_and_select_all(bottom_search_input_id(iid)));
                }
                ShellFocusRequest::QuickSwitcherInput(rwid) => {
                    let iid = self.to_iced_wid(rwid).or_else(|| self.focused_window_id());
                    tasks.push(focus_and_select_all(quick_switcher_input_id(iid)));
                }
                ShellFocusRequest::OpenTabsSearchInput(rwid) => {
                    let iid = self.to_iced_wid(rwid).or_else(|| self.focused_window_id());
                    tasks.push(focus_and_select_all(open_tabs_search_input_id(iid)));
                }
                ShellFocusRequest::KeybindHelpInput(rwid) => {
                    let iid = self.to_iced_wid(rwid).or_else(|| self.focused_window_id());
                    tasks.push(focus_and_select_all(keybind_help_input_id(iid)));
                }
                ShellFocusRequest::SettingsSearchInput { is_window } => {
                    tasks.push(focus_and_select_all(
                        crate::settings_view::settings_search_input_id(is_window),
                    ));
                }
                ShellFocusRequest::ArchiveSearchInput => {
                    tasks.push(focus_and_select_all(
                        crate::archive_explorer::archive_search_input_id(),
                    ));
                }
                ShellFocusRequest::TabRenameInput(rid) => {
                    tasks.push(focus_and_select_all(tab_rename_input_id(
                        self.to_iced_wid(rid),
                    )));
                }
                ShellFocusRequest::FilterPostsInput(tid) => {
                    tasks.push(focus_and_select_all(crate::toolbar::filter_posts_input_id(
                        Some(tid),
                    )));
                }
                ShellFocusRequest::PluginInput {
                    plugin_id,
                    role,
                    select_all,
                } => {
                    if let Some(wid) = self.views.resolve_plugin_input_id(&plugin_id, &role) {
                        let active_tab = self
                            .core
                            .workspace()
                            .focused_id()
                            .and_then(|wid| self.core.workspace().window(wid))
                            .and_then(|w| w.active_tab_id());
                        let mut target_det_win: Option<iced::window::Id> = None;
                        for (pid, st) in &self.panel_ui {
                            if pid.plugin_id == plugin_id
                                && st.is_open
                                && let Some(det_win) = st.detached_window_id
                            {
                                let matches_active = active_tab.is_some()
                                    && (pid.tab_id == active_tab
                                        || st.pinned_tab_id == active_tab);
                                if matches_active || (target_det_win.is_none() && pid.tab_id.is_none())
                                {
                                    target_det_win = Some(det_win);
                                }
                            }
                        }
                        if let Some(det_win) = target_det_win {
                            self.pending_detached_panel_focus
                                .insert(det_win, (wid.clone(), select_all));
                            tasks.push(iced::window::gain_focus(det_win));
                        }
                        tasks.push(if select_all {
                            focus_and_select_all(wid)
                        } else {
                            iced::widget::operation::focus(wid)
                        });
                    }
                }
                ShellFocusRequest::Cycle { reverse } => {
                    tasks.push(if reverse {
                        iced::widget::operation::focus_previous()
                    } else {
                        iced::widget::operation::focus_next()
                    });
                }
                ShellFocusRequest::Unfocus => {
                    tasks.push(iced::advanced::widget::operate(
                        iced::advanced::widget::operation::focusable::unfocus(),
                    ));
                }
            }
        }

        // 8. Clipboard writes & reads
        if let Some(rwid) = fx.export_keybind_cheat_sheet_png {
            let iid = self.to_iced_wid(rwid);
            let groups = self.core.keybind_help().groups.clone();
            let subtitle = match (
                &self.core.keybind_help().active_plugin_label,
                self.core.keybind_help().show_all_plugins,
            ) {
                (_, true) => "All Plugins — Live Effective Keybindings".to_string(),
                (Some(lbl), false) => format!("Shell + Stream + {lbl} — Live Effective Keybindings"),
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
            tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let rendered = crate::keybind_help::render_keybind_cheat_sheet_png(
                            "scry — Keyboard Shortcuts",
                            &subtitle,
                            &groups,
                            1480.0,
                            palette,
                        )?;
                        scry_runtime::verified_io::write_atomic_0600(&out_path, &rendered.png_bytes)
                            .map_err(|e| e.to_string())?;
                        Ok::<PathBuf, String>(out_path)
                    })
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                },
                move |res| {
                    ShellMessage::KeybindHelp(
                        iid,
                        scry_runtime::KeybindCheatSheetAction::ExportPngCompleted(res),
                    )
                },
            ));
        }

        let is_sandboxed = self.core.settings().profile().is_sandboxed;
        if fx.clear_private_clipboard {
            self.last_clipboard_content = None;
            if !is_sandboxed {
                tasks.push(iced::clipboard::write(iced::clipboard::Content::Text(String::new())).discard());
            }
        }
        for payload in fx.clipboard_writes {
            if let Some(clip) = clipboard_payload_to_iced(payload) {
                self.last_clipboard_content = Some(clip.clone());
                if !is_sandboxed {
                    tasks.push(iced::clipboard::write(clip).discard());
                }
            }
        }
        if self.last_clipboard_content.is_none()
            && !self.core.capabilities().image_clipboard
            && let Some(internal_clip) = self.core.sandbox_clipboard().cloned()
            && !matches!(internal_clip, ClipboardPayload::Text(_))
            && let Some(clip) = clipboard_payload_to_iced(internal_clip)
        {
            self.last_clipboard_content = Some(clip);
        }

        // 8–10. Clipboard reads, file dialogs, settings pickers, and offscreen screenshots
        // via `scry-runtime`'s shared `HostEffectExecutor`
        tasks.push(self.execute_runtime_effect_batch(scry_runtime::RuntimeEffectBatch {
            clipboard_reads: fx.clipboard_reads,
            settings_clipboard_reads: fx.settings_clipboard_reads,
            file_dialogs: fx.file_dialogs,
            settings_pickers: fx.settings_pickers,
            screenshot_requests: fx.screenshot_requests,
        }));

        // 11. Async plugin & settings tasks
        if !fx.plugin_tasks.is_empty() {
            if let Some(ref mut captured) = self.captured_plugin_tasks {
                captured.push(fx.plugin_tasks);
            } else {
                tasks.push(plugin_task_to_iced(fx.plugin_tasks).map(ShellMessage::Plugin));
            }
        }
        for fut in fx.shell_tasks {
            tasks.push(Task::future(fut).map(|action| {
                ShellMessage::ShellAction(DeferredShellAction::new(action))
            }));
        }

        self.views
            .sync_before_view(self.core.router(), &mut self.media_cache);
        self.sync_active_unified_feed_bodies();

        // 12. SystemTray hide / restore / quit, OS user attention & live snapshot sync
        if let Some(rwid) = fx.request_user_attention
            && let Some(iid) = self.to_iced_wid(rwid).or_else(|| self.focused_window_id())
        {
            tasks.push(iced::window::request_user_attention(
                iid,
                Some(iced::window::UserAttention::Informational),
            ));
        }
        if fx.teardown_tray {
            self.system_tray = None;
        }
        if fx.quit_application {
            self.system_tray = None;
            let close_settings_task = self.close_settings_window();
            let detached_ids: Vec<iced::window::Id> = self
                .panel_ui
                .values_mut()
                .filter_map(|st| st.detached_window_id.take())
                .collect();
            tasks.push(close_settings_task);
            for wid in detached_ids {
                tasks.push(iced::window::close(wid));
            }
            tasks.push(iced::exit());
            return Task::batch(tasks);
        }
        if fx.hide_to_tray {
            tasks.extend(self.hide_os_windows_for_tray());
        }
        if fx.restore_from_tray {
            tasks.extend(self.restore_os_windows_from_tray(fx.tray_recreate_rids));
        }
        tasks.extend(self.sync_system_tray());

        Task::batch(tasks)
    }


    pub(super) fn execute_runtime_effect_batch(
        &mut self,
        batch: scry_runtime::RuntimeEffectBatch,
    ) -> Task<ShellMessage> {
        struct IcedHostEffectAdapter<'a> {
            views: &'a crate::router::IcedViewTable,
            router: &'a scry_runtime::RuntimeRouter,
            settings: &'a SettingsController,
            settings_chrome: &'a IcedSettingsChrome,
            media_cache: &'a MediaCache,
            parent_window: Option<iced::window::Id>,
            cached_text_clip: Option<ClipboardReadData>,
            cached_image_clip: Option<ClipboardReadData>,
            tasks: Vec<Task<ShellMessage>>,
            immediate_actions: Vec<ShellAction>,
        }

        impl scry_runtime::HostEffectAdapter for IcedHostEffectAdapter<'_> {
            fn read_sandbox_clipboard(
                &mut self,
                kind: ClipboardReadKind,
            ) -> Option<ClipboardReadData> {
                match kind {
                    ClipboardReadKind::Text => self.cached_text_clip.clone(),
                    ClipboardReadKind::Image => self.cached_image_clip.clone(),
                    ClipboardReadKind::Files => None,
                    ClipboardReadKind::TextOrImage => self
                        .cached_text_clip
                        .clone()
                        .filter(|d| d.text.is_some())
                        .or_else(|| self.cached_image_clip.clone()),
                }
            }

            fn read_os_clipboard(
                &mut self,
                kind: ClipboardReadKind,
                fallback_image: Option<ClipboardReadData>,
                on_done: Box<dyn FnOnce(ClipboardReadData) -> ShellAction + Send>,
            ) {
                self.tasks
                    .push(build_os_clipboard_read_task(kind, on_done, fallback_image));
            }

            fn run_os_file_dialog(
                &mut self,
                spec: scry_runtime::FileDialogSpec,
                on_picked: Box<dyn FnOnce(Option<PathBuf>) -> ShellAction + Send>,
            ) {
                let app_name = self.settings.profile().app_name.clone();
                self.tasks.push(
                    os_file_dialog_task(spec, app_name, self.parent_window, move |picked| {
                        shell_action_to_iced_msg(on_picked(picked))
                    })
                    .then(|opt| opt.map(Task::done).unwrap_or_else(Task::none)),
                );
            }

            fn resolve_screenshot_renderer(
                &mut self,
                plugin_id: &str,
            ) -> Result<Option<scry_runtime::ScreenshotRenderJob>, String> {
                let renderer_opt = if plugin_id == scry_runtime::UNIFIED_FEED_SCREENSHOT_PLUGIN_ID {
                    Some(std::sync::Arc::new(
                        crate::screenshot::render_unified_feed_screenshot,
                    ) as crate::plugin::OffscreenScreenshotRenderer)
                } else {
                    self.views
                        .plugin_screenshot_renderer(self.router, plugin_id)?
                };
                let Some(renderer) = renderer_opt else {
                    return Ok(None);
                };
                let pal_plugin = (plugin_id != scry_runtime::UNIFIED_FEED_SCREENSHOT_PLUGIN_ID)
                    .then_some(plugin_id);
                let pal = self
                    .settings_chrome
                    .content_palette(self.settings, pal_plugin);
                Ok(Some(Box::new(move |payload, private_snapshot| {
                    renderer(payload, private_snapshot, pal)
                })))
            }

            fn screenshot_private_bytes(&self) -> Option<&scry_runtime::SharedPrivateBytes> {
                Some(self.media_cache.private_bytes())
            }

            fn on_screenshot_ticket(&mut self, ticket: scry_runtime::ScreenshotJobTicket) {
                self.tasks.push(
                    Task::future(ticket.wait_ready_batch::<RouterMessage>()).then(|replies| {
                        Task::batch(
                            replies
                                .into_iter()
                                .map(|r| Task::done(ShellMessage::Plugin(r))),
                        )
                    }),
                );
            }

            fn enqueue_immediate_action(&mut self, action: ShellAction) {
                self.immediate_actions.push(action);
            }
        }

        if batch.is_empty() {
            return Task::none();
        }
        let cached_text_clip = if batch.has_clipboard_reads() {
            self.resolve_cached_clipboard_read(ClipboardReadKind::Text)
        } else {
            None
        };
        let cached_image_clip = if batch.has_image_clipboard_reads() {
            self.resolve_cached_clipboard_read(ClipboardReadKind::Image)
        } else {
            None
        };
        let parent_window = self.focused_window_id();
        let (mut tasks, immediate_actions) = {
            let policy = self.core.host_effect_policy_for_batch(&batch);
            let mut adapter = IcedHostEffectAdapter {
                views: &self.views,
                router: self.core.router(),
                settings: self.core.settings(),
                settings_chrome: &self.settings_chrome,
                media_cache: &self.media_cache,
                parent_window,
                cached_text_clip,
                cached_image_clip,
                tasks: Vec::new(),
                immediate_actions: Vec::new(),
            };
            scry_runtime::HostEffectExecutor::execute_runtime_batch(&policy, batch, &mut adapter);
            (adapter.tasks, adapter.immediate_actions)
        };
        for action in immediate_actions {
            if let Some(msg) = shell_action_to_iced_msg(action) {
                tasks.push(self.update(msg));
            }
        }
        Task::batch(tasks)
    }


    pub(super) fn make_plugin_update_ctx(
        &self,
        current_window: Option<iced::window::Id>,
    ) -> PluginUpdateContext {
        if let Some(wid) = current_window
            && let Some((panel_id, panel_st)) = self.find_detached_panel_by_window(wid)
        {
            let target_tab = panel_id
                .tab_id
                .or(panel_st.pinned_tab_id)
                .or_else(|| self.focused_tree().and_then(|t| t.active_tab_id));
            let is_priv = panel_st.opened_in_private
                || target_tab.is_some_and(|tid| self.core.workspace().is_tab_private(tid));
            let host_win = target_tab
                .and_then(|t| self.core.workspace().window_containing_tab(t))
                .or_else(|| self.core.workspace().focused_id());
            return PluginUpdateContext {
                active_tab: target_tab,
                is_private: is_priv,
                current_window: host_win,
                window_size: iced::Size::new(panel_st.width, panel_st.height),
                modifiers: self.current_modifiers,
            };
        }
        let runtime_wid = current_window.and_then(|wid| self.to_runtime_wid(wid));
        let core_ctx = self.core.make_plugin_update_ctx(runtime_wid);
        PluginUpdateContext {
            active_tab: core_ctx.active_tab,
            is_private: core_ctx.is_private,
            current_window: core_ctx.current_window,
            window_size: iced::Size::new(core_ctx.window_size.width, core_ctx.window_size.height),
            modifiers: self.current_modifiers,
        }
    }

    pub fn launch_or_record_external_url(&mut self, url: &str) {
        let _ = self.dispatch_core(ShellAction::CrossUrl(CrossUrlRequest {
            source_tab: None,
            url: url.to_string(),
            mode: CrossUrlMode::ForceExternal,
        }));
    }

    // --- Settings Window & Bundle Delegation ---

    pub fn open_settings(&mut self, section: Option<&str>) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::OpenSettings {
            section: section.map(str::to_string),
        })
    }

    pub fn close_settings_window(&mut self) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::CloseSettingsWindow)
    }

    pub fn open_settings_tab(&mut self, section: Option<&str>) -> Task<ShellMessage> {
        self.dispatch_core(ShellAction::OpenSettingsTab {
            window_id: None,
            section: section.map(str::to_string),
        })
    }

    pub fn export_all_settings_to_path(&mut self, path: &Path) -> Task<ShellMessage> {
        let p = path.to_path_buf();
        self.apply_settings(move |s, r| s.export_to_path(&p, r))
    }

    pub fn import_all_settings_from_path(&mut self, path: &Path) -> Task<ShellMessage> {
        let p = path.to_path_buf();
        self.apply_settings(move |s, r| s.import_from_path(&p, r))
    }

    pub fn reset_all_settings_to_default(&mut self) -> Task<ShellMessage> {
        self.apply_settings(|s, r| s.reset_all(r))
    }

    pub fn reset_plugin_settings_to_default(
        &mut self,
        plugin_id: &str,
        plugin_name: &str,
    ) -> Task<ShellMessage> {
        let pid = plugin_id.to_string();
        let pname = plugin_name.to_string();
        self.apply_settings(move |s, r| s.reset_plugin(&pid, &pname, r))
    }

    pub fn reset_all_keybindings_to_default(&mut self) {
        let views = &mut self.views;
        self.core.apply_settings_with(|s, runtime| {
            let mut vr = ViewRouterMut { runtime, views };
            s.reset_all_keybinds(&mut vr);
        });
    }

    pub(super) fn sync_smooth_scrolling_prefs(&mut self) {
        let scroll_prefs = self.core.settings().scroll_prefs();
        self.views.sync_shell_settings(self.core.settings());
        self.empty_unified_feed.set_scroll_prefs(scroll_prefs);
        for (_, ctrl) in self.feed_ui.iter_live_mut() {
            ctrl.set_scroll_prefs(scroll_prefs);
        }
    }

    pub fn spawn_new_window_with_tree(
        &mut self,
        tree: TabTree<PluginRoute>,
        width: f32,
        height: f32,
        sidebar_visible: bool,
    ) -> (iced::window::Id, Task<ShellMessage>) {
        let rid = RuntimeWindowId::unique();
        let geom = WindowGeometry {
            width: width.max(480.0),
            height: height.max(360.0),
            sidebar_visible,
        };
        let ws_fx = self.core.workspace_mut().open_window(rid, tree, geom, true);
        let task = self.commit(ws_fx);
        let real_wid = self
            .to_iced_wid(rid)
            .or_else(|| self.focused_window_id())
            .unwrap_or_else(iced::window::Id::unique);
        (real_wid, task)
    }

    pub fn handle_external_open(&mut self, req: ExternalOpenRequest) -> Task<ShellMessage> {
        let focus = !req.background;
        let task = self.dispatch_core(ShellAction::ExternalOpen(req));
        if focus && let Some(wid) = self.focused_window_id() {
            return Task::batch(vec![task, iced::window::gain_focus(wid)]);
        }
        task
    }

    pub fn activate_current_tab(&mut self) -> Task<ShellMessage> {
        let Some(wid) = self.core.workspace().focused_id() else {
            return Task::none();
        };
        if let Some(tree_clone) = self
            .core
            .workspace()
            .window(wid)
            .map(|w| w.tab_tree().clone())
        {
            self.core.window_chrome_mut(wid).sync_url_from_tree(&tree_clone);
        }
        let mut out = SettingsOutcome::none();
        out.activate_current_tab = true;
        let fx = self.core.apply_settings_outcome(out);
        self.apply_host_effects(fx)
    }

}

fn shell_action_to_iced_msg(action: ShellAction) -> Option<ShellMessage> {
    match action {
        ShellAction::PluginMessage(m) => Some(ShellMessage::Plugin(m)),
        ShellAction::Settings(ev) => Some(ShellMessage::Settings(ev)),
        ShellAction::SaveScreenshotAsPicked { tab_id, path } => {
            Some(ShellMessage::SaveScreenshotAsPicked { tab_id, path })
        }
        other => Some(ShellMessage::ShellAction(DeferredShellAction::new(other))),
    }
}

fn build_os_clipboard_read_task(
    kind: ClipboardReadKind,
    on_done: Box<dyn FnOnce(ClipboardReadData) -> ShellAction + Send>,
    fallback_image: Option<ClipboardReadData>,
) -> Task<ShellMessage> {
    let cb = std::sync::Arc::new(std::sync::Mutex::new(Some(on_done)));
    let cb_finish = std::sync::Arc::clone(&cb);
    let finish = move |data: ClipboardReadData| -> Task<ShellMessage> {
        cb_finish
            .lock()
            .ok()
            .and_then(|mut g| g.take())
            .and_then(|f| shell_action_to_iced_msg(f(data)))
            .map(Task::done)
            .unwrap_or_else(Task::none)
    };
    match kind {
        ClipboardReadKind::Files => iced::clipboard::read(iced::clipboard::Kind::Files).then(
            move |res| {
                let data = res
                    .ok()
                    .map(|arc| clipboard_content_to_read_data(&arc))
                    .unwrap_or_default();
                finish(data)
            },
        ),
        ClipboardReadKind::Text => iced::clipboard::read(iced::clipboard::Kind::Text).then(
            move |res| {
                let data = res
                    .ok()
                    .map(|arc| clipboard_content_to_read_data(&arc))
                    .unwrap_or_default();
                finish(data)
            },
        ),
        ClipboardReadKind::Image => iced::clipboard::read(iced::clipboard::Kind::Image).then(
            move |res| {
                let mut data = res
                    .ok()
                    .map(|arc| clipboard_content_to_read_data(&arc))
                    .unwrap_or_default();
                if data.image_png.is_none()
                    && let Some(ref fb) = fallback_image
                {
                    data = fb.clone();
                }
                finish(data)
            },
        ),
        ClipboardReadKind::TextOrImage => {
            let cb_txt = std::sync::Arc::clone(&cb);
            let cb_img = std::sync::Arc::clone(&cb);
            iced::clipboard::read(iced::clipboard::Kind::Text).then(move |res| {
                let cb_img_inner = std::sync::Arc::clone(&cb_img);
                let cb_txt_inner = std::sync::Arc::clone(&cb_txt);
                let fb_img = fallback_image.clone();
                resolve_clipboard_text_or_fallback(
                    res.ok(),
                    move || {
                        iced::clipboard::read(iced::clipboard::Kind::Image).then(move |img_res| {
                            let mut data = img_res
                                .ok()
                                .map(|arc| clipboard_content_to_read_data(&arc))
                                .unwrap_or_default();
                            if data.image_png.is_none()
                                && let Some(ref fb) = fb_img
                            {
                                data = fb.clone();
                            }
                            cb_img_inner
                                .lock()
                                .ok()
                                .and_then(|mut g| g.take())
                                .and_then(|f| shell_action_to_iced_msg(f(data)))
                                .map(Task::done)
                                .unwrap_or_else(Task::none)
                        })
                    },
                    move |txt_data| {
                        cb_txt_inner
                            .lock()
                            .ok()
                            .and_then(|mut g| g.take())
                            .and_then(|f| shell_action_to_iced_msg(f(txt_data)))
                            .map(Task::done)
                            .unwrap_or_else(Task::none)
                    },
                )
            })
        }
    }
}

pub(crate) fn resolve_clipboard_text_or_fallback<T>(
    text_content: Option<std::sync::Arc<iced::clipboard::Content>>,
    read_image_fallback: impl FnOnce() -> T,
    deliver_text: impl FnOnce(ClipboardReadData) -> T,
) -> T {
    if let Some(arc) = text_content {
        let data = clipboard_content_to_read_data(&arc);
        if data.text.as_deref().is_some_and(|s| !s.is_empty()) {
            return deliver_text(data);
        }
    }
    read_image_fallback()
}

pub(crate) fn clipboard_content_to_read_data(
    content: &iced::clipboard::Content,
) -> ClipboardReadData {
    match content {
        iced::clipboard::Content::Text(s) => ClipboardReadData {
            text: Some(s.clone()),
            ..Default::default()
        },
        iced::clipboard::Content::Files(files) => ClipboardReadData {
            files: files
                .iter()
                .cloned()
                .map(scry_runtime::normalize_local_file_path)
                .collect(),
            ..Default::default()
        },
        iced::clipboard::Content::Image(img) => {
            let png = image::RgbaImage::from_raw(img.size.width, img.size.height, img.rgba.to_vec())
                .and_then(|rgba_img| {
                    let mut buf = Vec::new();
                    image::DynamicImage::ImageRgba8(rgba_img)
                        .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                        .ok()?;
                    Some(buf)
                });
            ClipboardReadData {
                image_png: png,
                ..Default::default()
            }
        }
        _ => ClipboardReadData::default(),
    }
}

