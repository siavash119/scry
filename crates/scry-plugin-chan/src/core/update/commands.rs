use scry_core::{CardMediaTileKind, MediaKey, PluginTabStore};
use scry_plugin_sdk::{
    ClipboardPayload, CrossUrlMode, CrossUrlRequest, FocusTarget, MediaLightboxItem,
    MediaLightboxRequest, MediaStore, PluginPanelAction, PluginTask, open_local_folder,
};

use crate::core::message::{
    BoardMessage, CatalogMessage, Message, PostStreamMessage, QuickReplyMessage,
};
use crate::core::{ChanCore, ChanOutcome, ChanTopology, QUICK_REPLY_PANEL_KEY, TabSession};
use crate::model::command::ChanCommand;
use crate::model::session::{
    CatalogSort, ExternalAction, ScreenshotScope, SelectionAction, ThreadViewMode,
};
use crate::model::tab::{ChanRoute, TabKind};

impl ChanCore {
    pub(crate) fn handle_command(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        media: &mut MediaStore,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        cmd: ChanCommand,
    ) -> PluginTask<Message> {
        self.handle_command_with_count(tabs, media, topo, out, cmd, None)
    }

    pub(crate) fn handle_command_with_count(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        media: &mut MediaStore,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        cmd: ChanCommand,
        count: Option<u32>,
    ) -> PluginTask<Message> {
        let active_id = topo.active_tab;
        let active_kind = active_id.and_then(|id| Self::tab_kind(topo, id));

        // Handle Vim-style CountPrefix (Groups 1–3) cleanly before falling through to single-step logic.
        if let Some(n) = count {
            let repeats = n.max(1);
            match cmd {
                // Group 1: 1-based absolute jump (`[count]g` / `[count]G`)
                ChanCommand::NavigateTop | ChanCommand::NavigateBottom => {
                    if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                        let is_priv = self.is_tab_private(tabs, topo, id);
                        let tr = tabs.entry_or_default(id, is_priv).navigate_to_1based_index(
                            &tab_kind,
                            &self.compiled_filters,
                            repeats,
                        );
                        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                            self.sync_tab_unread_badges(tabs, topo, out, id);
                        }
                        return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                    }
                    return PluginTask::none();
                }
                // Group 2: relative step counts (`j`/`k`, `J`/`K`, `h`/`l`, `ArrowUp`/`ArrowDown`,
                // `Ctrl+u`/`Ctrl+d`, `Ctrl+o`/`Ctrl+i`, `{`/`}`)
                ChanCommand::NavigateNext
                | ChanCommand::NavigatePrev
                | ChanCommand::ScrollViewUp
                | ChanCommand::ScrollViewDown
                | ChanCommand::ScrollViewPageUp
                | ChanCommand::ScrollViewPageDown
                | ChanCommand::JumpBackward
                | ChanCommand::JumpForward
                | ChanCommand::NavigateNextNested
                | ChanCommand::NavigatePrevNested
                | ChanCommand::NestParent
                | ChanCommand::NestChild
                | ChanCommand::NavigateNextAttachment
                | ChanCommand::NavigatePrevAttachment => {
                    let bounded = repeats.min(10_000);
                    if let (Some(id), Some(tab_kind)) = (active_id, active_kind.clone())
                        && let Some(dir) = match cmd {
                            ChanCommand::NavigateNext => {
                                Some(crate::model::session::CatalogGridDirection::Down)
                            }
                            ChanCommand::NavigatePrev => {
                                Some(crate::model::session::CatalogGridDirection::Up)
                            }
                            ChanCommand::NestParent => {
                                Some(crate::model::session::CatalogGridDirection::Left)
                            }
                            ChanCommand::NestChild => {
                                Some(crate::model::session::CatalogGridDirection::Right)
                            }
                            _ => None,
                        }
                        && let Some(task) = self.try_navigate_grid(
                            tabs,
                            topo,
                            out,
                            id,
                            &tab_kind,
                            dir,
                            bounded as usize,
                        )
                    {
                        return task;
                    }
                    let is_scroll_delta = matches!(
                        cmd,
                        ChanCommand::ScrollViewUp
                            | ChanCommand::ScrollViewDown
                            | ChanCommand::ScrollViewPageUp
                            | ChanCommand::ScrollViewPageDown
                    );
                    let mut total_scroll_by = 0.0f32;
                    let mut last_scroll_intent = None;
                    let mut tasks = Vec::new();
                    for _ in 0..bounded {
                        let mut step_out = ChanOutcome::none();
                        let t = self.handle_command_with_count(
                            tabs,
                            media,
                            topo,
                            &mut step_out,
                            cmd,
                            None,
                        );
                        tasks.push(t);
                        for intent in step_out.scroll_intents.drain(..) {
                            if is_scroll_delta
                                && let scry_plugin_sdk::ScrollOp::ScrollBy(dy) = intent.op
                            {
                                total_scroll_by += dy;
                                last_scroll_intent = Some(scry_plugin_sdk::ScrollIntent {
                                    tab_id: intent.tab_id,
                                    scroller: intent.scroller,
                                    op: scry_plugin_sdk::ScrollOp::ScrollBy(total_scroll_by),
                                });
                            } else {
                                last_scroll_intent = Some(intent);
                            }
                        }
                        out.merge(step_out);
                    }
                    if let Some(intent) = last_scroll_intent {
                        out.scroll_intents.push(intent);
                    }
                    return PluginTask::batch(tasks);
                }
                // Group 3: 1-based direct attachment targeting (`[count]e` / `[count]z` / `[count]Z` / `[count]O`)
                ChanCommand::ToggleInlineExpand
                | ChanCommand::ToggleMediaZoom
                | ChanCommand::OpenLightbox
                | ChanCommand::OpenImageExternal => {
                    if let (Some(id), Some(ref tab_kind)) = (active_id, active_kind.as_ref()) {
                        let is_priv = self.is_tab_private(tabs, topo, id);
                        let state = tabs.entry_or_default(id, is_priv);
                        if let Some((post, _, _)) =
                            state.focused_post_with_context(tab_kind, &self.compiled_filters)
                        {
                            let att_count = post.attachment_count();
                            if att_count > 0 {
                                let target_idx = (repeats as usize)
                                    .saturating_sub(1)
                                    .min(att_count.saturating_sub(1));
                                let path = state
                                    .focused_nested_path()
                                    .map(<[u64]>::to_vec)
                                    .unwrap_or_else(|| {
                                        if matches!(
                                            tab_kind,
                                            TabKind::View(ChanRoute::Board { .. })
                                        ) {
                                            vec![post.no]
                                        } else {
                                            vec![post.stream_key()]
                                        }
                                    });
                                state.set_active_attachment_at_path(path, target_idx);
                            }
                        }
                    }
                    // Fall through to single-step execution with the updated active attachment.
                }
                _ => {}
            }
        }

        match cmd {
            ChanCommand::NavigateNext => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    if let Some(task) = self.try_navigate_grid(
                        tabs,
                        topo,
                        out,
                        id,
                        &tab_kind,
                        crate::model::session::CatalogGridDirection::Down,
                        1,
                    ) {
                        return task;
                    }
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs
                        .entry_or_default(id, is_priv)
                        .navigate_next(&tab_kind, &self.compiled_filters);
                    if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                        self.sync_tab_unread_badges(tabs, topo, out, id);
                    }
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::NavigatePrev => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    if let Some(task) = self.try_navigate_grid(
                        tabs,
                        topo,
                        out,
                        id,
                        &tab_kind,
                        crate::model::session::CatalogGridDirection::Up,
                        1,
                    ) {
                        return task;
                    }
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs
                        .entry_or_default(id, is_priv)
                        .navigate_prev(&tab_kind, &self.compiled_filters);
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::NavigateTop => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs
                        .entry_or_default(id, is_priv)
                        .navigate_top(&tab_kind, &self.compiled_filters);
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::NavigateBottom => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs
                        .entry_or_default(id, is_priv)
                        .navigate_bottom(&tab_kind, &self.compiled_filters);
                    if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                        self.sync_tab_unread_badges(tabs, topo, out, id);
                    }
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::ScrollSelectedToTop => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs.entry_or_default(id, is_priv).align_selected_card(
                        &tab_kind,
                        &self.compiled_filters,
                        true,
                    );
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::ScrollSelectedToBottom => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs.entry_or_default(id, is_priv).align_selected_card(
                        &tab_kind,
                        &self.compiled_filters,
                        false,
                    );
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::OpenSelected => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (view_mode, gallery_target, action) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let view_mode = state.view_mode();
                        let gallery_target = if view_mode == ThreadViewMode::Gallery
                            && state.focused_nested_path().is_none()
                            && matches!(
                                tab_kind,
                                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
                            ) {
                            state
                                .focused_active_attachment_post(&tab_kind, &self.compiled_filters)
                                .map(|(p, att_idx, _, _)| (p.no, att_idx))
                        } else {
                            None
                        };
                        let action = if gallery_target.is_some() {
                            SelectionAction::None
                        } else {
                            state.activate_selected(&tab_kind, &self.compiled_filters)
                        };
                        (view_mode, gallery_target, action)
                    };
                    if view_mode == ThreadViewMode::Gallery
                        && let Some((p_no, att_idx)) = gallery_target
                    {
                        return self.update_inner(
                            tabs,
                            media,
                            topo,
                            out,
                            Message::PostStream(PostStreamMessage::OpenAttachmentExternal {
                                post_no: p_no,
                                attachment_idx: att_idx,
                            }),
                        );
                    }
                    match action {
                        SelectionAction::None => {}
                        SelectionAction::OpenThread {
                            site,
                            board_code,
                            thread_no,
                            subject,
                        } => {
                            let title = format!("/{}/ - {}", board_code, subject);
                            if let Some(s) = site.filter(|s| !s.trim().is_empty()) {
                                let site_id = self
                                    .settings
                                    .site_registry
                                    .site_for_route_str(&s)
                                    .id
                                    .clone();
                                return self.open_child_thread_tab_from_site(
                                    topo.active_tab,
                                    site_id,
                                    out,
                                    board_code,
                                    thread_no,
                                    title,
                                );
                            }
                            return self.open_child_thread_tab(
                                topo, out, board_code, thread_no, title,
                            );
                        }
                        SelectionAction::MediaToggled(outcome) => {
                            return self.dispatch_media_toggle_outcome(tabs, topo, id, outcome);
                        }
                    }
                }
            }
            ChanCommand::OpenThreadBackground => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let target = tabs
                        .entry_or_default(id, is_priv)
                        .resolve_open_thread_target_with_site(&tab_kind, &self.compiled_filters);
                    if let Some((site, board_code, thread_no, subject)) = target {
                        let title = format!("/{}/ - {}", board_code, subject);
                        if let Some(s) = site.filter(|s| !s.trim().is_empty()) {
                            let site_id = self
                                .settings
                                .site_registry
                                .site_for_route_str(&s)
                                .id
                                .clone();
                            return self.open_child_thread_tab_in_background_from_site(
                                topo.active_tab,
                                site_id,
                                out,
                                board_code,
                                thread_no,
                                title,
                            );
                        }
                        return self.open_child_thread_tab_in_background(
                            topo, out, board_code, thread_no, title,
                        );
                    }
                }
            }
            ChanCommand::OpenThreadPrivate | ChanCommand::OpenThreadPrivateBackground => {
                let focus = matches!(cmd, ChanCommand::OpenThreadPrivate);
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let target = tabs
                        .entry_or_default(id, is_priv)
                        .resolve_open_thread_target_for_mode(
                            &tab_kind,
                            &self.compiled_filters,
                            true,
                        );
                    if let Some((site, board_code, thread_no, subject)) = target {
                        let title = format!("/{}/ - {}", board_code, subject);
                        if let Some(s) = site.filter(|s| !s.trim().is_empty()) {
                            let site_id = self
                                .settings
                                .site_registry
                                .site_for_route_str(&s)
                                .id
                                .clone();
                            return self.open_private_child_thread_tab_from_site(
                                topo.active_tab,
                                site_id,
                                out,
                                board_code,
                                thread_no,
                                title,
                                focus,
                            );
                        }
                        return self.open_private_child_thread_tab(
                            topo, out, board_code, thread_no, title, focus,
                        );
                    }
                }
            }
            ChanCommand::OpenImageExternal => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let nested_jump = {
                        let state = tabs.entry_or_default(id, is_priv);
                        state
                            .focused_nested_path()
                            .map(<[u64]>::to_vec)
                            .map(|path| {
                                path.last().copied().and_then(|target_no| {
                                    state.jump_to_local_post_and_align_card(
                                        &tab_kind, target_no, true,
                                    )
                                })
                            })
                    };
                    if let Some(res) = nested_jump {
                        if let Some(tr) = res {
                            return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                        }
                        return PluginTask::none();
                    }

                    if matches!(tab_kind, TabKind::Container) {
                        let target = {
                            let state = tabs.entry_or_default(id, is_priv);
                            state
                                .post_stream(&tab_kind)
                                .and_then(|s| s.get(state.focused_idx()))
                                .map(|item| {
                                    (
                                        item.site_id.cloned(),
                                        item.board_code.to_string(),
                                        item.thread_no,
                                        item.post.no,
                                    )
                                })
                        };
                        if let Some((site_opt, b_code, t_no, p_no)) = target {
                            return self.open_cross_thread_tab_for_site(
                                topo,
                                out,
                                topo.active_tab,
                                site_opt,
                                b_code,
                                t_no,
                                Some(p_no),
                            );
                        }
                        return PluginTask::none();
                    }

                    let gallery_switch_post = {
                        let state = tabs.entry_or_default(id, is_priv);
                        if state.view_mode() == ThreadViewMode::Gallery {
                            state
                                .post_stream(&tab_kind)
                                .and_then(|s| s.get(state.focused_idx()))
                                .map(|item| item.post.no)
                        } else {
                            None
                        }
                    };
                    if let Some(post_no) = gallery_switch_post {
                        return self.update_inner(
                            tabs,
                            media,
                            topo,
                            out,
                            Message::PostStream(PostStreamMessage::SelectPostAndSwitchView {
                                post_no,
                                mode: ThreadViewMode::All,
                            }),
                        );
                    }

                    let ext_action = tabs
                        .entry_or_default(id, is_priv)
                        .activate_external_or_origin(&tab_kind, &self.compiled_filters);
                    match ext_action {
                        ExternalAction::None => {}
                        ExternalAction::VisitOriginThread {
                            site,
                            board_code,
                            thread_no,
                            post_no,
                        } => {
                            let explicit_site = site
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(|s| self.settings.site_registry.site_for_route_str(s).id.clone());
                            return self.open_cross_thread_tab_for_site(
                                topo,
                                out,
                                topo.active_tab,
                                explicit_site,
                                board_code,
                                thread_no,
                                Some(post_no),
                            );
                        }
                        ExternalAction::OpenMedia {
                            post,
                            thread_no,
                            board_code,
                        } => {
                            return self.launch_attachment_external_or_soundpost(
                                tabs, topo, id, board_code, thread_no, post, true,
                            );
                        }
                    }
                }
            }
            ChanCommand::OpenFileExplorer => {
                if !self.is_active_context_private(tabs, topo) {
                    let target_dir = self.active_file_explorer_target_dir(tabs, topo);
                    if !self.is_sandboxed() && target_dir.exists() {
                        let _ = open_local_folder(&target_dir);
                    }
                }
            }
            ChanCommand::SaveFocusedMedia | ChanCommand::SaveFocusedMediaAs => {
                let save_as = matches!(cmd, ChanCommand::SaveFocusedMediaAs);
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let target = {
                        let state = tabs.entry_or_default(id, is_priv);
                        state
                            .focused_active_attachment_post(&tab_kind, &self.compiled_filters)
                            .and_then(|(post, att_idx, _, _)| {
                                let path = if let Some(nested) = state.focused_nested_path() {
                                    nested.to_vec()
                                } else if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. }))
                                {
                                    vec![post.no]
                                } else {
                                    vec![post.stream_key()]
                                };
                                (!path.is_empty()).then_some((path, att_idx))
                            })
                    };
                    if let Some((path, attachment_idx)) = target {
                        return self.handle_post_stream_message(
                            tabs,
                            media,
                            topo,
                            out,
                            PostStreamMessage::SaveAttachmentMedia {
                                path,
                                attachment_idx,
                                save_as,
                            },
                        );
                    }
                }
            }
            ChanCommand::ToggleImagesOnly => {
                if let (Some(id), Some(_)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let new_mode = match tabs.entry_or_default(id, is_priv).view_mode() {
                        ThreadViewMode::ImagesOnly => ThreadViewMode::All,
                        _ => ThreadViewMode::ImagesOnly,
                    };
                    return self.update_inner(
                        tabs,
                        media,
                        topo,
                        out,
                        Message::PostStream(PostStreamMessage::ViewModeChanged(new_mode)),
                    );
                }
            }
            ChanCommand::ToggleGallery => {
                if let (Some(id), Some(_)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let new_mode = match tabs.entry_or_default(id, is_priv).view_mode() {
                        ThreadViewMode::Gallery => ThreadViewMode::All,
                        _ => ThreadViewMode::Gallery,
                    };
                    return self.update_inner(
                        tabs,
                        media,
                        topo,
                        out,
                        Message::PostStream(PostStreamMessage::ViewModeChanged(new_mode)),
                    );
                }
            }
            ChanCommand::ToggleSelectedOnly => {
                if let (Some(id), Some(_)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    if let Some(new_mode) = tabs
                        .entry_or_default(id, is_priv)
                        .toggle_selected_only_command()
                    {
                        return self.update_inner(
                            tabs,
                            media,
                            topo,
                            out,
                            Message::PostStream(PostStreamMessage::ViewModeChanged(new_mode)),
                        );
                    }
                }
            }
            ChanCommand::ToggleInlineExpand => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind)
                    && matches!(
                        tab_kind,
                        TabKind::View(ChanRoute::Thread { .. })
                            | TabKind::Container
                            | TabKind::View(ChanRoute::Board { .. })
                    )
                {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let stub_toggled = {
                        let state = tabs.entry_or_default(id, is_priv);
                        if state.focused_nested_path().is_none()
                            && matches!(
                                tab_kind,
                                TabKind::View(ChanRoute::Thread { .. })
                                    | TabKind::Container
                                    | TabKind::View(ChanRoute::Board { .. })
                            )
                            && let Some((p, _, b_code)) =
                                state.focused_post_with_context(&tab_kind, &self.compiled_filters)
                        {
                            let key = if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. }))
                            {
                                p.no
                            } else {
                                p.stream_key()
                            };
                            let is_stub = matches!(
                                crate::model::filter::evaluate_post_filter_rules(
                                    &p,
                                    &b_code,
                                    &self.compiled_filters
                                ),
                                Some((crate::model::filter::FilterAction::CollapseStub, _))
                            );
                            if is_stub && (!state.is_filter_stub_expanded(key) || !p.has_file()) {
                                state.toggle_filter_stub_expanded(key);
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    };
                    if stub_toggled {
                        return PluginTask::none();
                    }
                    let target_path = {
                        let state = tabs.entry_or_default(id, is_priv);
                        if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
                            state
                                .focused_post_with_context(&tab_kind, &self.compiled_filters)
                                .map(|(p, _, _)| vec![p.no])
                        } else {
                            state
                                .focused_nested_path()
                                .map(<[u64]>::to_vec)
                                .or_else(|| {
                                    state
                                        .focused_post_with_context(&tab_kind, &self.compiled_filters)
                                        .map(|(p, _, _)| vec![p.stream_key()])
                                })
                        }
                    };
                    if let Some(path) = target_path {
                        return self.toggle_media_at_path(tabs, topo, id, &tab_kind, path, true);
                    }
                }
            }
            ChanCommand::ToggleMediaZoom => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind)
                    && matches!(
                        tab_kind,
                        TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
                    )
                {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let target_path = {
                        let state = tabs.entry_or_default(id, is_priv);
                        state
                            .focused_nested_path()
                            .map(<[u64]>::to_vec)
                            .or_else(|| {
                                state
                                    .focused_post_with_context(&tab_kind, &self.compiled_filters)
                                    .map(|(p, _, _)| vec![p.stream_key()])
                            })
                    };
                    if let Some(path) = target_path {
                        return self.toggle_media_zoom_at_path(
                            tabs, topo, id, &tab_kind, path, true,
                        );
                    }
                }
            }
            ChanCommand::OpenLightbox => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    if let Some(req) = self.build_lightbox_request(state, &tab_kind, is_priv) {
                        out.open_lightbox = Some(req);
                    }
                }
            }
            ChanCommand::NavigateNextAttachment | ChanCommand::NavigatePrevAttachment => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let forward = cmd == ChanCommand::NavigateNextAttachment;
                    let tr = tabs
                        .entry_or_default(id, is_priv)
                        .cycle_active_attachment(&tab_kind, &self.compiled_filters, forward);
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::TogglePostAttachmentsExpand => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let to_download = tabs
                        .entry_or_default(id, is_priv)
                        .toggle_focused_post_all_attachments(&tab_kind, &self.compiled_filters);
                    self.sync_tab_expanded_media_residency(tabs, topo, id, &tab_kind);
                    if !to_download.is_empty() {
                        let tasks: Vec<_> = to_download
                            .into_iter()
                            .map(|(post, t_no, b_code)| {
                                let scoped_repo = self.scoped_repo_for_post(
                                    tabs,
                                    topo,
                                    id,
                                    &b_code,
                                    t_no,
                                    Some(&post),
                                );
                                let op_time = self.op_time_for_post(
                                    tabs,
                                    topo,
                                    id,
                                    &b_code,
                                    t_no,
                                    Some(&post),
                                    post.time,
                                );
                                PluginTask::perform(
                                    async move {
                                        scoped_repo
                                            .download_thread_post_original(
                                                b_code,
                                                t_no,
                                                op_time,
                                                post,
                                            )
                                            .await
                                    },
                                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                                        tab_id: id,
                                        post_no: p_no,
                                        result,
                                    },
                                )
                            })
                            .collect();
                        return PluginTask::batch(tasks);
                    }
                }
            }
            ChanCommand::ToggleAllInlineExpand => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let to_download = tabs
                        .entry_or_default(id, is_priv)
                        .toggle_all_inline_media(&tab_kind);
                    self.sync_tab_expanded_media_residency(tabs, topo, id, &tab_kind);
                    if !to_download.is_empty() {
                        let tasks: Vec<_> = to_download
                            .into_iter()
                            .map(|(post, t_no, b_code)| {
                                let scoped_repo = self.scoped_repo_for_post(
                                    tabs,
                                    topo,
                                    id,
                                    &b_code,
                                    t_no,
                                    Some(&post),
                                );
                                let op_time = self.op_time_for_post(
                                    tabs,
                                    topo,
                                    id,
                                    &b_code,
                                    t_no,
                                    Some(&post),
                                    post.time,
                                );
                                PluginTask::perform(
                                    async move {
                                        scoped_repo
                                            .download_thread_post_original(
                                                b_code,
                                                t_no,
                                                op_time,
                                                post,
                                            )
                                            .await
                                    },
                                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                                        tab_id: id,
                                        post_no: p_no,
                                        result,
                                    },
                                )
                            })
                            .collect();
                        return PluginTask::batch(tasks);
                    }
                }
            }
            ChanCommand::ToggleCatalog => {
                if let Some(tab_kind) = active_kind {
                    match tab_kind {
                        TabKind::View(ChanRoute::Board { board_code, .. }) => {
                            return self.update_inner(
                                tabs,
                                media,
                                topo,
                                out,
                                Message::Board(BoardMessage::OpenCatalog(board_code)),
                            );
                        }
                        TabKind::View(ChanRoute::Catalog { .. }) => {
                            return self.update_inner(
                                tabs,
                                media,
                                topo,
                                out,
                                Message::Catalog(CatalogMessage::BackToBoard),
                            );
                        }
                        TabKind::View(ChanRoute::Thread { .. }) => {
                            return self.update_inner(
                                tabs,
                                media,
                                topo,
                                out,
                                Message::PostStream(PostStreamMessage::BackToBoard),
                            );
                        }
                        _ => {}
                    }
                }
            }
            ChanCommand::ToggleVideoPlayback | ChanCommand::ToggleVideoMute => {
                tracing::debug!("external OS media player manages playback state");
            }
            ChanCommand::RefreshView => {
                return self.manual_refresh_active_tab(tabs, topo, out);
            }
            ChanCommand::RefreshAllThreads => {
                return self.refresh_all_threads(tabs, topo);
            }
            ChanCommand::ToggleAutoUpdate => {
                if let Some(id) = active_id
                    && matches!(active_kind, Some(TabKind::View(ChanRoute::Thread { .. })))
                {
                    let global_default = self.settings.auto_update_threads;
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_priv)
                        .toggle_auto_update(global_default);
                } else {
                    self.settings.auto_update_threads = !self.settings.auto_update_threads;
                    out.save_settings = true;
                }
            }
            ChanCommand::NextPage => {
                return self.handle_board_message(tabs, media, topo, out, BoardMessage::NextPage);
            }
            ChanCommand::PrevPage => {
                return self.handle_board_message(tabs, media, topo, out, BoardMessage::PrevPage);
            }
            ChanCommand::FocusFilterInput => {
                if let Some(tid) = active_id {
                    out.focus_target = Some(FocusTarget::FilterPostsInput(tid));
                }
            }
            ChanCommand::ScrollPostBodyBottom => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs
                        .entry_or_default(id, is_priv)
                        .align_selected_post_body(&tab_kind, &self.compiled_filters, false);
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::TogglePostNesting => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
                        tabs.entry_or_default(id, is_priv)
                            .toggle_focused_op_comment_expansion(
                                &tab_kind,
                                &self.compiled_filters,
                            );
                    } else {
                        return self.toggle_post_nesting_with_cross_quotes(
                            tabs,
                            topo,
                            id,
                            &tab_kind,
                            crate::model::session::NestingTarget::FocusedOrRoot,
                        );
                    }
                }
            }
            ChanCommand::NavigateNextNested => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs
                        .entry_or_default(id, is_priv)
                        .navigate_nested(&tab_kind, true);
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::NavigatePrevNested => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs
                        .entry_or_default(id, is_priv)
                        .navigate_nested(&tab_kind, false);
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::ToggleRootNesting => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
                        tabs.entry_or_default(id, is_priv)
                            .toggle_all_op_comment_expansion(&tab_kind, &self.compiled_filters);
                    } else {
                        return self.toggle_post_nesting_with_cross_quotes(
                            tabs,
                            topo,
                            id,
                            &tab_kind,
                            crate::model::session::NestingTarget::Root,
                        );
                    }
                }
            }
            ChanCommand::CloseFocusedNestedPost => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let closed = tabs
                        .entry_or_default(id, is_priv)
                        .close_focused_nested_post(&tab_kind);
                    if let Some(tr) = closed {
                        return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                    }
                }
            }
            ChanCommand::JumpToFocusedNestedPost => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let Some(path) = tabs
                        .get(id)
                        .and_then(|s| s.focused_nested_path().map(|p| p.to_vec()))
                    else {
                        return PluginTask::none();
                    };
                    let Some(&target_key) = path.last() else {
                        return PluginTask::none();
                    };
                    if !crate::model::api::post::is_cross_thread_child_key(target_key) {
                        let tr_opt = tabs
                            .entry_or_default(id, is_priv)
                            .jump_to_local_post_and_focus_card(&tab_kind, target_key, false);
                        if let Some(tr) = tr_opt {
                            return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                        }
                        if let TabKind::View(ChanRoute::Board { ref board_code, .. }) = tab_kind
                            && let Some(&op_no) = path.first()
                            && path.len() >= 2
                        {
                            let site_id = self.resolve_path_site_id(tabs, topo, id, &path);
                            return self.open_cross_thread_tab_for_site(
                                topo,
                                out,
                                Some(id),
                                Some(site_id),
                                board_code.clone(),
                                op_no,
                                Some(target_key),
                            );
                        }
                    } else {
                        let cross_info = tabs.get(id).and_then(|s| {
                            let cq = s.cross_quote_states().get(&target_key)?;
                            Some((
                                cq.board_code().to_string(),
                                cq.resolved_thread_no(),
                                cq.post_key(),
                            ))
                        });
                        if let Some((board_code, thread_no, post_key)) = cross_info {
                            let local_in_merged = matches!(tab_kind, TabKind::Container)
                                && tabs.get(id).is_some_and(|s| {
                                    let clean_b = crate::model::repository::ChanRepository::clean_board(&board_code);
                                    s.merged_posts().iter().any(|it| {
                                        it.board_code.eq_ignore_ascii_case(&clean_b)
                                            && it.post.stream_key() == post_key
                                    })
                                });
                            if local_in_merged
                                && let Some(tr) = tabs
                                    .entry_or_default(id, is_priv)
                                    .jump_to_local_post_and_focus_card(&tab_kind, post_key, false)
                            {
                                return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                            }
                            let quote_site = self.resolve_path_site_id(tabs, topo, id, &path);
                            return self.navigate_to_cross_thread_post(
                                tabs,
                                topo,
                                out,
                                id,
                                is_priv,
                                quote_site,
                                board_code,
                                thread_no,
                                post_key,
                            );
                        }
                    }
                }
            }
            ChanCommand::NestParent => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    if let Some(task) = self.try_navigate_grid(
                        tabs,
                        topo,
                        out,
                        id,
                        &tab_kind,
                        crate::model::session::CatalogGridDirection::Left,
                        1,
                    ) {
                        return task;
                    }
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs
                        .entry_or_default(id, is_priv)
                        .navigate_nest_parent(&tab_kind);
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::NestChild => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    if let Some(task) = self.try_navigate_grid(
                        tabs,
                        topo,
                        out,
                        id,
                        &tab_kind,
                        crate::model::session::CatalogGridDirection::Right,
                        1,
                    ) {
                        return task;
                    }
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let focus_site = self.resolve_path_site_id(tabs, topo, id, &[]);
                    let (tr, cross_requests) = tabs
                        .entry_or_default(id, is_priv)
                        .navigate_nest_child(&tab_kind);
                    let mut tasks = Vec::new();
                    let nav_task = self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                    if !nav_task.is_empty() {
                        tasks.push(nav_task);
                    }
                    for (b, t_opt, pk) in cross_requests {
                        let t = self.request_cross_quote_resolution_for_site(
                            tabs,
                            topo,
                            id,
                            Some(focus_site.clone()),
                            b,
                            t_opt,
                            pk,
                            crate::model::api::RequestPriority::Background,
                        );
                        if !t.is_empty() {
                            tasks.push(t);
                        }
                    }
                    return PluginTask::batch(tasks);
                }
            }
            ChanCommand::NestRoot => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs
                        .entry_or_default(id, is_priv)
                        .navigate_nest_root(&tab_kind);
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::NestExpandSubtree => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs
                        .entry_or_default(id, is_priv)
                        .navigate_nest_expand_subtree(&tab_kind);
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::ScrollViewUp
            | ChanCommand::ScrollViewDown
            | ChanCommand::ScrollViewPageUp
            | ChanCommand::ScrollViewPageDown => {
                if let Some(stream_cmd) = cmd.as_stream_command() {
                    return self.scroll_active_view_command(tabs, topo, out, stream_cmd);
                }
            }
            ChanCommand::ToggleCatalogNavigationMode => {
                if let Some(id) = active_id {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let default_nav = self.settings.catalog_navigation_mode;
                    let sess = tabs.entry_or_default(id, is_priv);
                    let next = sess.effective_catalog_navigation_mode(default_nav).toggle();
                    sess.catalog_navigation_mode_override = Some(next);
                }
            }
            ChanCommand::CycleCatalogSort => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    if let TabKind::View(ChanRoute::Catalog { .. }) = tab_kind {
                        let state = tabs.entry_or_default(id, is_priv);
                        let next_sort = match state.catalog_sort() {
                            CatalogSort::BumpOrder => CatalogSort::Date,
                            CatalogSort::Date => CatalogSort::Replies,
                            CatalogSort::Replies => CatalogSort::Images,
                            CatalogSort::Images => CatalogSort::BumpOrder,
                        };
                        return self.update_inner(
                            tabs,
                            media,
                            topo,
                            out,
                            Message::CatalogSortChanged(next_sort),
                        );
                    }
                }
            }
            ChanCommand::JumpBackward => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs
                        .entry_or_default(id, is_priv)
                        .jump_backward_in_tab(&tab_kind);
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::JumpForward => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs
                        .entry_or_default(id, is_priv)
                        .jump_forward_in_tab(&tab_kind);
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::CopyPostText => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    let text_opt = state.focused_text_for_copy(&tab_kind, &self.compiled_filters);

                    if let Some(text) = text_opt
                        && !text.is_empty()
                    {
                        let payload = ClipboardPayload::Text(text);
                        self.last_clipboard_payload = Some(payload.clone());
                        out.clipboard_write = Some(payload);
                        out.push_tab_toast(
                            id,
                            scry_core::TabToast::success("Copied text"),
                            Some(std::time::Duration::from_secs(2)),
                        );
                        return PluginTask::none();
                    }
                }
            }
            ChanCommand::CopyPostUrl => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let url_opt = {
                        let state = tabs.entry_or_default(id, is_priv);
                        if let Some((post, thread_no, board_code)) =
                            state.focused_post_with_context(&tab_kind, &self.compiled_filters)
                        {
                            let site_id = post
                                .site_id
                                .clone()
                                .unwrap_or_else(|| self.tab_site_id(topo, Some(id)));
                            let chan_site = self
                                .settings
                                .site_registry
                                .get_by_id(&site_id)
                                .cloned()
                                .unwrap_or_else(|| self.repo.resolve_site(&site_id));
                            let post_frag =
                                (post.no > 0 && post.no != thread_no).then_some(post.no);
                            Some(chan_site.canonical_thread_uri(
                                &board_code,
                                thread_no,
                                post_frag,
                            ))
                        } else if let TabKind::View(ref route) = tab_kind {
                            route.canonical_uri_with_registry(&self.settings.site_registry)
                        } else {
                            None
                        }
                    };
                    if let Some(url) = url_opt.filter(|u| !u.trim().is_empty()) {
                        let payload = ClipboardPayload::Text(url);
                        self.last_clipboard_payload = Some(payload.clone());
                        out.clipboard_write = Some(payload);
                        out.push_tab_toast(
                            id,
                            scry_core::TabToast::success("Copied URL"),
                            Some(std::time::Duration::from_secs(2)),
                        );
                        return PluginTask::none();
                    }
                }
            }
            ChanCommand::CopyPostMedia => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let target = {
                        let state = tabs.entry_or_default(id, is_priv);
                        state
                            .focused_active_attachment_post(&tab_kind, &self.compiled_filters)
                            .map(|(ap, _, t_no, b_code)| (ap, t_no, b_code))
                    };

                    if let Some((post, thread_no, board_code)) = target {
                        let scoped_repo = self.scoped_repo_for_post(
                            tabs,
                            topo,
                            id,
                            &board_code,
                            thread_no,
                            Some(&post),
                        );

                        if let Some(target_path) =
                            scoped_repo.resolve_thread_media(&board_code, thread_no, &post)
                        {
                            if let Ok(payload) =
                                scoped_repo.load_media_clipboard_payload(&target_path)
                            {
                                self.last_clipboard_payload = Some(payload.clone());
                                out.clipboard_write = Some(payload);
                                out.push_tab_toast(
                                    id,
                                    scry_core::TabToast::success("Copied media"),
                                    Some(std::time::Duration::from_secs(2)),
                                );
                                return PluginTask::none();
                            }
                            out.push_tab_toast(
                                id,
                                scry_core::TabToast::error("Failed to copy media"),
                                Some(std::time::Duration::from_secs(3)),
                            );
                            return PluginTask::none();
                        } else {
                            out.push_tab_toast(
                                id,
                                scry_core::TabToast::progress("Copying media..."),
                                None,
                            );
                            let op_time = self.op_time_for_post(
                                tabs,
                                topo,
                                id,
                                &board_code,
                                thread_no,
                                Some(&post),
                                post.time,
                            );
                            return PluginTask::perform(
                                async move {
                                    scoped_repo
                                        .download_and_load_clipboard_media_payload(
                                            board_code,
                                            thread_no,
                                            op_time,
                                            post,
                                        )
                                        .await
                                },
                                move |(post_no, result, clipboard_payload)| {
                                    Message::CopyMediaReady {
                                        tab_id: id,
                                        post_no,
                                        result,
                                        clipboard_payload,
                                    }
                                },
                            );
                        }
                    }
                }
            }
            ChanCommand::QuoteSelectedPost => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    if !self.guard_posting_for_tab(topo, out, id) {
                        return PluginTask::none();
                    }
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let target_ctx = {
                        let state = tabs.entry_or_default(id, is_priv);
                        state
                            .focused_post_with_context(&tab_kind, &self.compiled_filters)
                            .map(|(p, thread_no, board_code)| {
                                (board_code, thread_no, p.stream_key())
                            })
                    };
                    if let Some((board_code, thread_no, post_no)) = target_ctx {
                        return self.handle_quick_reply_message(
                            tabs,
                            topo,
                            out,
                            QuickReplyMessage::QuotePostWithContext {
                                board_code,
                                thread_no,
                                post_no,
                            },
                        );
                    }
                }
            }
            ChanCommand::OpenQuickReply => {
                if Self::quick_reply_target_tab_id(topo).is_some() {
                    return self.handle_quick_reply_message(
                        tabs,
                        topo,
                        out,
                        QuickReplyMessage::Open,
                    );
                }
            }
            ChanCommand::ToggleQuickReply => {
                if let Some(target_id) = Self::quick_reply_target_tab_id(topo) {
                    let is_currently_open = tabs
                        .get(target_id)
                        .map(|s| s.draft().is_open)
                        .unwrap_or(false);
                    if is_currently_open {
                        return self.handle_quick_reply_message(
                            tabs,
                            topo,
                            out,
                            QuickReplyMessage::Close,
                        );
                    } else {
                        return self.handle_quick_reply_message(
                            tabs,
                            topo,
                            out,
                            QuickReplyMessage::Open,
                        );
                    }
                }
            }
            ChanCommand::LoadCaptcha => {
                if let Some(target_id) = Self::open_quick_reply_target_tab_id(tabs, topo) {
                    return self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        Some(target_id),
                        QuickReplyMessage::LoadCaptcha,
                    );
                }
            }
            ChanCommand::SubmitPost => {
                if let Some(target_id) = Self::open_quick_reply_target_tab_id(tabs, topo) {
                    return self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        Some(target_id),
                        QuickReplyMessage::Submit,
                    );
                }
            }
            ChanCommand::PasteComposerClipboard => {
                if let Some(target_id) = Self::open_quick_reply_target_tab_id(tabs, topo) {
                    return self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        Some(target_id),
                        QuickReplyMessage::PasteComposerClipboard,
                    );
                }
            }
            ChanCommand::AttachComposerFile => {
                if let Some(target_id) = Self::open_quick_reply_target_tab_id(tabs, topo) {
                    return self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        Some(target_id),
                        QuickReplyMessage::BrowseFile,
                    );
                }
            }
            ChanCommand::DeleteSelectedPost => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    if !self.guard_posting_for_tab(topo, out, id) {
                        return PluginTask::none();
                    }
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let target = {
                        let state = tabs.entry_or_default(id, is_priv);
                        state
                            .focused_post_with_context(&tab_kind, &self.compiled_filters)
                            .filter(|(p, _, b)| state.is_post_you(b, p))
                            .map(|(p, _, b)| (p.no, b, p.has_file()))
                    };
                    if let Some((post_no, board_code, has_file)) = target {
                        return self.handle_quick_reply_message(
                            tabs,
                            topo,
                            out,
                            QuickReplyMessage::OpenDeleteConfirm {
                                post_no,
                                board_code,
                                has_file,
                            },
                        );
                    }
                }
            }
            ChanCommand::TogglePostYou => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let target_post_no = {
                        let state = tabs.entry_or_default(id, is_priv);
                        state
                            .focused_post_with_context(&tab_kind, &self.compiled_filters)
                            .map(|(p, _, _)| p.no)
                    };
                    if let Some(post_no) = target_post_no {
                        return self.toggle_post_you_on_tab(tabs, topo, out, id, post_no);
                    }
                }
            }
            ChanCommand::TogglePostPreview => {
                if let Some(target_id) = Self::open_quick_reply_target_tab_id(tabs, topo) {
                    return self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        Some(target_id),
                        QuickReplyMessage::TogglePreviewMode,
                    );
                }
            }
            ChanCommand::ToggleCaptchaFocus => {
                if let Some(target_id) = Self::open_quick_reply_target_tab_id(tabs, topo) {
                    return self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        Some(target_id),
                        QuickReplyMessage::ToggleCaptchaFocus,
                    );
                }
            }
            ChanCommand::NavigateNextYouReply => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs.entry_or_default(id, is_priv).jump_to_you_reply(
                        &tab_kind,
                        &self.compiled_filters,
                        true,
                    );
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::NavigatePrevYouReply => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs.entry_or_default(id, is_priv).jump_to_you_reply(
                        &tab_kind,
                        &self.compiled_filters,
                        false,
                    );
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::TogglePosterIdHighlight => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    if let Some(pid) = state.focused_poster_id(&tab_kind, &self.compiled_filters) {
                        state.toggle_poster_id_highlight(&pid);
                        state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
                    } else if state.clear_poster_id() {
                        state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
                    }
                }
            }
            ChanCommand::TogglePosterIdFilter => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    let focused_pid = state.focused_poster_id(&tab_kind, &self.compiled_filters);
                    state.toggle_poster_id_filter_only(focused_pid.as_deref());
                    state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
                }
            }
            ChanCommand::NavigateNextPosterId => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs.entry_or_default(id, is_priv).jump_to_poster_id(
                        &tab_kind,
                        &self.compiled_filters,
                        true,
                    );
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::NavigatePrevPosterId => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = tabs.entry_or_default(id, is_priv).jump_to_poster_id(
                        &tab_kind,
                        &self.compiled_filters,
                        false,
                    );
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::TogglePostSpoilers => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    if let Some((post, _, _)) =
                        state.focused_post_with_context(&tab_kind, &self.compiled_filters)
                    {
                        let post_no = post.no;
                        state.toggle_post_spoiler_revealed(post_no);
                    }
                }
            }
            ChanCommand::ToggleAllSpoilers => {
                if let Some(id) = active_id {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_priv).toggle_all_spoilers();
                }
            }
            ChanCommand::JumpToNewPosts => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let node_unread = Self::tab_unread_count(topo, id);
                    let node_unread_you = Self::tab_unread_you_count(topo, id);
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let tr = {
                        let state = tabs.entry_or_default(id, is_priv);
                        state.seed_unread_from_badge(node_unread, node_unread_you);
                        state.jump_to_new_posts(&tab_kind, &self.compiled_filters)
                    };
                    self.sync_tab_unread_badges(tabs, topo, out, id);
                    return self.apply_session_transition(tabs, topo, out, &tab_kind, tr);
                }
            }
            ChanCommand::TogglePostSelection => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    state.toggle_focused_post_selection(&tab_kind, &self.compiled_filters);
                    state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
                }
            }
            ChanCommand::ClearPostSelection => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    state.clear_post_selection();
                    state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
                }
            }
            ChanCommand::ScreenshotSelectedPosts => {
                return self.trigger_active_screenshot(
                    tabs,
                    topo,
                    out,
                    ScreenshotScope::SelectedOrFocused,
                );
            }
            ChanCommand::ScreenshotThread => {
                return self.trigger_active_screenshot(
                    tabs,
                    topo,
                    out,
                    ScreenshotScope::EntireThread,
                );
            }
            ChanCommand::ScreenshotSaveAs => {
                return self.trigger_active_screenshot_save_as(tabs, topo, out);
            }
            ChanCommand::ToggleArchiveThread => {
                if let Some(id) = active_id {
                    return self.toggle_archive_thread_on_tab(tabs, topo, out, id);
                }
            }
            ChanCommand::ArchiveThreadFullMedia => {
                if let Some(id) = active_id {
                    return self.archive_thread_full_media_on_tab(tabs, topo, out, id);
                }
            }
            ChanCommand::OpenInBrowser => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let url_opt = {
                        let state = tabs.entry_or_default(id, is_priv);
                        if let Some((post, thread_no, board_code)) =
                            state.focused_post_with_context(&tab_kind, &self.compiled_filters)
                        {
                            let site_id = post
                                .site_id
                                .clone()
                                .unwrap_or_else(|| self.tab_site_id(topo, Some(id)));
                            let chan_site = self
                                .settings
                                .site_registry
                                .get_by_id(&site_id)
                                .cloned()
                                .unwrap_or_else(|| self.repo.resolve_site(&site_id));
                            let post_frag =
                                (post.no > 0 && post.no != thread_no).then_some(post.no);
                            Some(chan_site.canonical_thread_uri(
                                &board_code,
                                thread_no,
                                post_frag,
                            ))
                        } else if let TabKind::View(ref route) = tab_kind {
                            route
                                .canonical_uri_with_registry(&self.settings.site_registry)
                                .filter(|u| {
                                    u.starts_with("https://") || u.starts_with("http://")
                                })
                        } else {
                            None
                        }
                    };
                    if let Some(url) = url_opt {
                        out.cross_url_actions.push(CrossUrlRequest {
                            source_tab: Some(id),
                            url,
                            mode: CrossUrlMode::ForceExternal,
                        });
                    }
                }
            }
            ChanCommand::QrToggleSage => {
                if let Some(target_id) = Self::open_quick_reply_target_tab_id(tabs, topo) {
                    return self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        Some(target_id),
                        QuickReplyMessage::ToggleSage,
                    );
                }
            }
            ChanCommand::QrToggleSpoiler => {
                if let Some(target_id) = Self::open_quick_reply_target_tab_id(tabs, topo) {
                    let cur = tabs
                        .get(target_id)
                        .map(|s| s.draft().spoiler)
                        .unwrap_or(false);
                    return self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        Some(target_id),
                        QuickReplyMessage::ToggleSpoiler(!cur),
                    );
                }
            }
            ChanCommand::QrToggleRandomizeFilename => {
                if let Some(target_id) = Self::open_quick_reply_target_tab_id(tabs, topo) {
                    let cur = tabs
                        .get(target_id)
                        .map(|s| s.draft().randomize_filename)
                        .unwrap_or(false);
                    return self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        Some(target_id),
                        QuickReplyMessage::ToggleRandomizeFilename(!cur),
                    );
                }
            }
            ChanCommand::QrTogglePin => {
                if let Some(target_id) = Self::open_quick_reply_target_tab_id(tabs, topo) {
                    return self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        Some(target_id),
                        QuickReplyMessage::ToggleKeepOpen,
                    );
                }
            }
            ChanCommand::QrToggleDetach => {
                if let Some(target_id) = Self::open_quick_reply_target_tab_id(tabs, topo) {
                    out.panel_actions.push(PluginPanelAction::ToggleDetach {
                        panel_key: QUICK_REPLY_PANEL_KEY.to_string(),
                        tab_id: Some(target_id),
                    });
                }
            }
        }
        PluginTask::none()
    }

    pub(crate) fn toggle_post_nesting_with_cross_quotes(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: scry_core::TabId,
        tab_kind: &TabKind,
        target: crate::model::session::NestingTarget,
    ) -> PluginTask<Message> {
        use crate::model::api::RequestPriority;

        let is_priv = self.is_tab_private(tabs, topo, tab_id);
        let focus_site = self.resolve_path_site_id(tabs, topo, tab_id, &[]);
        let cross_requests = tabs
            .entry_or_default(tab_id, is_priv)
            .toggle_post_nesting_resolved(tab_kind, target);

        let mut tasks = Vec::new();
        for (b, t_opt, pk) in cross_requests {
            let t = self.request_cross_quote_resolution_for_site(
                tabs,
                topo,
                tab_id,
                Some(focus_site.clone()),
                b,
                t_opt,
                pk,
                RequestPriority::Background,
            );
            if !t.is_empty() {
                tasks.push(t);
            }
        }
        PluginTask::batch(tasks)
    }

    /// Dispatches 2D `VimGrid` navigation when the active tab is in a grid view (`Catalog` or
    /// `ThreadViewMode::Gallery`), `VimGrid` mode is active, and no archive picker overlay is open.
    #[allow(clippy::too_many_arguments)]
    fn try_navigate_grid(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        id: scry_core::TabId,
        tab_kind: &TabKind,
        dir: crate::model::session::CatalogGridDirection,
        count: usize,
    ) -> Option<PluginTask<Message>> {
        let is_priv = self.is_tab_private(tabs, topo, id);
        let default_nav = self.settings.catalog_navigation_mode;
        let sess = tabs.entry_or_default(id, is_priv);
        if !sess.is_grid_view(tab_kind)
            || sess.archive_site_picker_open()
            || sess.archive_board_picker_open()
            || sess.effective_catalog_navigation_mode(default_nav)
                != scry_core::CatalogNavigationMode::VimGrid
        {
            return None;
        }
        let tr = sess.navigate_catalog_grid_with_count(tab_kind, &self.compiled_filters, dir, count);
        if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
            self.sync_tab_unread_badges(tabs, topo, out, id);
        }
        Some(self.apply_session_transition(tabs, topo, out, tab_kind, tr))
    }

    pub(crate) fn build_lightbox_request(
        &self,
        state: &TabSession,
        tab_kind: &TabKind,
        is_priv: bool,
    ) -> Option<MediaLightboxRequest> {
        let default_site_id = match tab_kind {
            TabKind::View(route) => self.route_site_id(route),
            TabKind::Container | TabKind::Blank => self.repo.site().id.clone(),
        };
        let resolve_site = |site_opt: Option<&crate::model::api::SiteId>| {
            let sid = site_opt.unwrap_or(&default_site_id);
            self.settings
                .site_registry
                .get(sid.as_str())
                .cloned()
                .unwrap_or_else(crate::model::api::ChanSite::four_chan)
        };
        let tile_kind_for = |att: &crate::model::api::PostAttachment| -> CardMediaTileKind {
            if att.is_video() {
                CardMediaTileKind::Video
            } else if att.ext.eq_ignore_ascii_case(".gif") {
                CardMediaTileKind::Gif
            } else {
                CardMediaTileKind::Image
            }
        };
        let format_subtitle = |att: &crate::model::api::PostAttachment,
                               eff_b: &str,
                               thread_no: u64|
         -> String {
            let kb = att.fsize.saturating_add(512) / 1024;
            match att.w.zip(att.h).filter(|&(w, h)| w > 0 && h > 0) {
                Some((w, h)) if !att.filename.is_empty() => {
                    format!("{}{} ({kb} KB, {w}×{h})", att.filename, att.ext)
                }
                Some((w, h)) => format!("{kb} KB, {w}×{h} · /{eff_b}/ #{thread_no}"),
                None if !att.filename.is_empty() => {
                    format!("{}{} ({kb} KB)", att.filename, att.ext)
                }
                None => format!("/{eff_b}/ #{thread_no}"),
            }
        };
        let suggested_name_for =
            |att: &crate::model::api::PostAttachment, post_no: u64, ai: usize| -> String {
                if !att.filename.is_empty() {
                    format!("{}{}", att.filename, att.ext)
                } else if !att.file_id.is_empty() {
                    format!("{}{}", att.file_id, att.ext)
                } else {
                    format!("chan_{}_{}{}", post_no, ai + 1, att.ext)
                }
            };

        let focused_ctx = state.focused_post_with_context(tab_kind, &self.compiled_filters);
        let focused_att_idx = state
            .focused_active_attachment_post(tab_kind, &self.compiled_filters)
            .map(|(_, att_idx, _, _)| att_idx)
            .unwrap_or(0);

        let mut items: Vec<MediaLightboxItem> = Vec::new();
        let mut initial_index = 0usize;

        let resolve_op_time = |site_id: &crate::model::api::SiteId,
                               eff_b: &str,
                               thread_no: u64,
                               fallback: u64|
         -> u64 {
            let clean = crate::model::repository::ChanRepository::clean_board(eff_b);
            if let Some(op_item) = state.merged_posts().iter().find(|i| {
                i.site_id == *site_id
                    && i.thread_no == thread_no
                    && i.post.no == thread_no
                    && i.board_code.eq_ignore_ascii_case(&clean)
            }) && op_item.post.time > 0
            {
                return op_item.post.time;
            }
            if let Some(op) = state.thread_data().and_then(|t| t.op())
                && op.no == thread_no
                && op.time > 0
            {
                return op.time;
            }
            fallback
        };

        let mut push_post_attachments = |post: &crate::model::api::Post,
                                         thread_no: u64,
                                         board_code: &str,
                                         is_board_index: bool,
                                         is_focused_post: bool|
         -> bool {
            let mut matched = false;
            let eff_b = post.effective_board(board_code);
            let chan_site = resolve_site(post.site_id.as_ref());
            let eff_atts = post.effective_attachments();
            let clamped_focus_att = focused_att_idx.min(eff_atts.len().saturating_sub(1));
            for (ai, att) in eff_atts.iter().enumerate() {
                let (tk, fk) = if is_board_index {
                    let tk = self.repo.peek_media(
                        is_priv,
                        &att.board_thumb_ref(post.site_id.clone(), eff_b, post.time),
                    );
                    let fk = self.repo.peek_media(
                        is_priv,
                        &att.board_original_ref(post.site_id.clone(), eff_b, post.time),
                    );
                    (tk, fk)
                } else {
                    let tk = self
                        .repo
                        .peek_media(is_priv, &post.thread_thumb_ref_at(eff_b, thread_no, ai));
                    let fk = self.repo.peek_media(
                        is_priv,
                        &post.thread_original_ref_at(eff_b, thread_no, ai),
                    );
                    (tk, fk)
                };
                let orig_url = att.resolved_original_url(&chan_site, eff_b);
                let (media_key, original_fetcher) = if let Some(full_key) = fk {
                    (full_key, None)
                } else if !att.is_video() && !orig_url.trim().is_empty() {
                    let fetcher = if !is_board_index && thread_no > 0 {
                        // Reuse the canonical ScopedChanRepo download + ArchiveStore / rolling-cache
                        // (or private EphemeralMediaBytes) pipeline so lightbox-viewed originals are
                        // cached locally just like inline expansion and immediately show `Local` in
                        // Gallery view.
                        let scoped_repo = self.repo.scoped_for_site(&chan_site.id, is_priv);
                        let board = eff_b.to_string();
                        let op_time = resolve_op_time(&chan_site.id, eff_b, thread_no, post.time);
                        let single_post = post
                            .single_attachment_post(ai)
                            .unwrap_or_else(|| post.clone());
                        scry_plugin_sdk::LightboxOriginalFetcher::new(move || {
                            let scoped_repo = scoped_repo.clone();
                            let board = board.clone();
                            let single_post = single_post.clone();
                            async move {
                                scoped_repo
                                    .fetch_or_read_post_original_bytes(
                                        board,
                                        thread_no,
                                        op_time,
                                        single_post,
                                    )
                                    .await
                            }
                        })
                    } else {
                        let ext_owned = (!att.ext.trim().is_empty()).then(|| att.ext.clone());
                        let expected_digest =
                            crate::model::api::ChanClient::expected_original_digest_for_attachment(
                                att,
                            );
                        self.repo.lightbox_original_fetcher(
                            &chan_site.id,
                            is_priv,
                            orig_url.clone(),
                            ext_owned,
                            post.archive_source_domain.clone(),
                            expected_digest,
                        )
                    };
                    (
                        MediaKey::Ephemeral(format!("lightbox:chan:{orig_url}")),
                        Some(fetcher),
                    )
                } else if let Some(thumb_key) = tk.clone() {
                    (thumb_key, None)
                } else {
                    continue;
                };
                if is_focused_post && ai == clamped_focus_att {
                    initial_index = items.len();
                    matched = true;
                }
                let title = post
                    .clean_sub()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("/{eff_b}/ No.{}", post.no));
                items.push(MediaLightboxItem {
                    media_key,
                    fallback_thumbnail: tk,
                    kind: tile_kind_for(att),
                    title,
                    subtitle: format_subtitle(att, eff_b, thread_no),
                    suggested_filename: suggested_name_for(att, post.no, ai),
                    external_url: (!orig_url.trim().is_empty()).then_some(orig_url),
                    natural_dims: att
                        .w
                        .zip(att.h)
                        .filter(|&(w, h)| w > 0 && h > 0)
                        .or_else(|| att.tn_w.zip(att.tn_h).filter(|&(w, h)| w > 0 && h > 0)),
                    original_fetcher,
                    source_item_key: Some(
                        crate::model::session::TabSession::gallery_tile_item_key(
                            post.stream_key(),
                            ai,
                        ),
                    ),
                });
            }
            matched
        };

        if let Some(stream) = state.post_stream(tab_kind) {
            let focused_key = focused_ctx.as_ref().map(|(p, _, _)| p.stream_key());
            let mut matched_focus = false;
            for item in stream
                .iter()
                .filter(|i| state.is_post_visible_in_tab(i.post, i.board_code, &self.compiled_filters))
            {
                let is_focused = focused_key.is_some_and(|fk| fk == item.post.stream_key());
                if push_post_attachments(
                    item.post,
                    item.thread_no,
                    item.board_code,
                    false,
                    is_focused,
                ) {
                    matched_focus = true;
                }
            }
            if !matched_focus
                && let Some((ref fp, f_tno, ref f_board)) = focused_ctx
            {
                let _ = push_post_attachments(fp, f_tno, f_board, false, true);
            }
        } else {
            match tab_kind {
                TabKind::View(ChanRoute::Board { board_code, .. }) => {
                    if let Some(index) = state.board_data() {
                        let focused_no = focused_ctx.as_ref().map(|(p, _, _)| p.no);
                        let mut matched_focus = false;
                        for thread in index.threads.iter().filter(|t| {
                            crate::model::session::is_thread_visible(
                                t,
                                board_code,
                                state.search_filter(),
                                &self.compiled_filters,
                            )
                        }) {
                            let Some(op) = thread.op() else {
                                continue;
                            };
                            let is_focused = focused_no == Some(op.no);
                            if push_post_attachments(op, op.no, board_code, true, is_focused) {
                                matched_focus = true;
                            }
                        }
                        if !matched_focus
                            && let Some((ref fp, f_tno, ref f_board)) = focused_ctx
                        {
                            let _ = push_post_attachments(fp, f_tno, f_board, true, true);
                        }
                    }
                }
                TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                    let focused_no = focused_ctx.as_ref().map(|(p, _, _)| p.no);
                    for ct in state.visible_catalog_threads(board_code, &self.compiled_filters) {
                        let eff_b = ct.effective_board(board_code);
                        let Some(tk) = self.repo.peek_media(is_priv, &ct.thumb_ref(eff_b)) else {
                            continue;
                        };
                        if focused_no == Some(ct.no) {
                            initial_index = items.len();
                        }
                        let ext = ct.ext.as_deref().unwrap_or(".jpg");
                        let kind = if ext.eq_ignore_ascii_case(".webm")
                            || ext.eq_ignore_ascii_case(".mp4")
                        {
                            CardMediaTileKind::Video
                        } else if ext.eq_ignore_ascii_case(".gif") {
                            CardMediaTileKind::Gif
                        } else {
                            CardMediaTileKind::Image
                        };
                        let title = ct
                            .sub
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("/{eff_b}/ #{}", ct.no));
                        let suggested_filename = ct
                            .filename
                            .as_deref()
                            .filter(|s| !s.is_empty())
                            .map(|f| format!("{f}{ext}"))
                            .or_else(|| ct.tim.map(|tim| format!("{tim}{ext}")))
                            .unwrap_or_else(|| format!("catalog_{}{ext}", ct.no));
                        let chan_site = resolve_site(ct.site_id.as_ref());
                        let external_url = ct
                            .tim
                            .map(|tim| chan_site.image_url(eff_b, tim, ext));
                        let natural_dims = ct
                            .w
                            .zip(ct.h)
                            .filter(|&(w, h)| w > 0 && h > 0)
                            .or_else(|| ct.tn_w.zip(ct.tn_h).filter(|&(w, h)| w > 0 && h > 0));
                        let (media_key, original_fetcher) = if kind != CardMediaTileKind::Video
                            && let Some(ref orig_url) = external_url
                            && !orig_url.trim().is_empty()
                        {
                            let ext_owned = (!ext.trim().is_empty()).then(|| ext.to_string());
                            let fetcher = self.repo.lightbox_original_fetcher(
                                &chan_site.id,
                                is_priv,
                                orig_url.clone(),
                                ext_owned,
                                None,
                                None,
                            );
                            (
                                MediaKey::Ephemeral(format!("lightbox:chan:{orig_url}")),
                                Some(fetcher),
                            )
                        } else {
                            (tk.clone(), None)
                        };
                        items.push(MediaLightboxItem {
                            media_key,
                            fallback_thumbnail: Some(tk),
                            kind,
                            title,
                            subtitle: format!("/{eff_b}/ #{}", ct.no),
                            suggested_filename,
                            external_url,
                            natural_dims,
                            original_fetcher,
                            source_item_key: Some(ct.no),
                        });
                    }
                }
                _ => {}
            }
        }

        if items.is_empty() {
            return None;
        }
        Some(MediaLightboxRequest {
            items,
            initial_index,
            is_private: is_priv,
        })
    }
}
