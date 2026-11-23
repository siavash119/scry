use bough_core::PluginTabStore;
use bough_runtime::{ClipboardPayload, FocusTarget, MediaStore, PluginTask, open_local_folder};

use crate::core::message::{
    ArchiveMessage, BoardMessage, CatalogMessage, Message, PostStreamMessage, QuickReplyMessage,
};
use crate::core::tasks::{
    download_and_load_clipboard_media_payload, download_thread_post_original,
    load_media_clipboard_payload, open_resolved_chan_media_in_player,
};
use crate::core::{ChanCore, ChanOutcome, ChanTopology, TabSession};
use crate::model::command::AppCommand;
use crate::model::session::{
    CatalogSort, ExternalAction, NavTarget, ScreenshotScope, SelectionAction, ThreadViewMode,
};
use crate::model::tab::{ChanRoute, TabKind};

impl ChanCore {
    pub(crate) fn handle_command(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        media: &mut MediaStore,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        cmd: AppCommand,
    ) -> PluginTask<Message> {
        let active_id = topo.active_tab;
        let active_kind = active_id.and_then(|id| Self::tab_kind(topo, id));

        match cmd {
            AppCommand::NavigateNext => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let nav = state.navigate_next(&tab_kind, &self.compiled_filters);
                        (nav, state.view_mode)
                    };
                    if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                        self.sync_tab_unread_badges(tabs, topo, out, id);
                    }
                    return self.scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                }
            }
            AppCommand::NavigatePrev => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let nav = state.navigate_prev(&tab_kind, &self.compiled_filters);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                }
            }
            AppCommand::NavigateTop => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let nav = state.navigate_top(&tab_kind, &self.compiled_filters);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                }
            }
            AppCommand::NavigateBottom => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let nav = state.navigate_bottom(&tab_kind, &self.compiled_filters);
                        (nav, state.view_mode)
                    };
                    if matches!(tab_kind, TabKind::View(ChanRoute::Thread { .. })) {
                        self.sync_tab_unread_badges(tabs, topo, out, id);
                    }
                    return self.scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                }
            }
            AppCommand::ScrollSelectedToTop => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let nav =
                            state.selected_scroll_target(&tab_kind, &self.compiled_filters, true);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                }
            }
            AppCommand::ScrollSelectedToBottom => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let nav =
                            state.selected_scroll_target(&tab_kind, &self.compiled_filters, false);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                }
            }
            AppCommand::OpenSelected => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (view_mode, gallery_post_no, action) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let view_mode = state.view_mode;
                        let gallery_post_no = if view_mode == ThreadViewMode::Gallery
                            && state.focused_nested_path().is_none()
                            && matches!(
                                tab_kind,
                                TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container
                            ) {
                            state
                                .focused_post_with_context(&tab_kind, &self.compiled_filters)
                                .filter(|(p, _, _)| p.has_file())
                                .map(|(p, _, _)| p.no)
                        } else {
                            None
                        };
                        let action = if gallery_post_no.is_some() {
                            SelectionAction::None
                        } else {
                            state.activate_selected(&tab_kind, &self.compiled_filters)
                        };
                        (view_mode, gallery_post_no, action)
                    };
                    if view_mode == ThreadViewMode::Gallery
                        && let Some(p_no) = gallery_post_no
                    {
                        return self.update_inner(
                            tabs,
                            media,
                            topo,
                            out,
                            Message::PostStream(PostStreamMessage::OpenMediaExternal(p_no)),
                        );
                    }
                    match action {
                        SelectionAction::None => {}
                        SelectionAction::SelectArchiveBoard(choice) => {
                            let label = choice.unwrap_or_else(|| "All Boards".to_string());
                            return self.handle_archive_message(
                                tabs,
                                topo,
                                out,
                                ArchiveMessage::BoardSelected(label),
                            );
                        }
                        SelectionAction::OpenThread {
                            board_code,
                            thread_no,
                            subject,
                        } => {
                            let title = format!("/{}/ - {}", board_code, subject);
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
            AppCommand::OpenThreadBackground => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let target = tabs
                        .entry_or_default(id, is_priv)
                        .resolve_open_thread_target(&tab_kind, &self.compiled_filters);
                    if let Some((board_code, thread_no, subject)) = target {
                        let title = format!("/{}/ - {}", board_code, subject);
                        return self.open_child_thread_tab_in_background(
                            topo, out, board_code, thread_no, title,
                        );
                    }
                }
            }
            AppCommand::OpenImageExternal => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let nested_jump = {
                        let state = tabs.entry_or_default(id, is_priv);
                        if let Some(ref path) = state.stream.sub_focus.clone() {
                            if let Some(&target_no) = path.last()
                                && state.jump_to_local_post(target_no).is_some()
                            {
                                Some(Some((target_no, state.view_mode)))
                            } else {
                                Some(None)
                            }
                        } else {
                            None
                        }
                    };
                    if let Some(res) = nested_jump {
                        if let Some((target_no, view_mode)) = res {
                            return self.scroll_to_nav_target(
                                tabs,
                                topo,
                                out,
                                &tab_kind,
                                view_mode,
                                NavTarget::AlignCard {
                                    item_no: target_no,
                                    nested_path: None,
                                    align_top: true,
                                },
                            );
                        }
                        return PluginTask::none();
                    }

                    if matches!(tab_kind, TabKind::Container) {
                        let target = {
                            let state = tabs.entry_or_default(id, is_priv);
                            state
                                .post_stream(&tab_kind)
                                .and_then(|s| s.get(state.focused_idx))
                                .map(|item| {
                                    (item.board_code.to_string(), item.thread_no, item.post.no)
                                })
                        };
                        if let Some((b_code, t_no, p_no)) = target {
                            return self.open_cross_thread_tab(topo, out, b_code, t_no, Some(p_no));
                        }
                        return PluginTask::none();
                    }

                    let gallery_switch_post = {
                        let state = tabs.entry_or_default(id, is_priv);
                        if state.view_mode == ThreadViewMode::Gallery {
                            state
                                .post_stream(&tab_kind)
                                .and_then(|s| s.get(state.focused_idx))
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
                            board_code,
                            thread_no,
                            post_no,
                        } => {
                            return self.open_cross_thread_tab(
                                topo,
                                out,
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
                            let is_sandboxed = self.is_sandboxed();
                            let store = self.archive_for_tab(tabs, topo, id);
                            if let Some(target) =
                                self.client
                                    .resolve_thread_media(store, &board_code, thread_no, &post)
                            {
                                let _ = open_resolved_chan_media_in_player(
                                    &self.client,
                                    &target,
                                    is_sandboxed,
                                );
                            } else {
                                let client = self.client.for_tab(is_priv);
                                let open_client = client.clone();
                                let store_cloned = store
                                    .filter(|s| {
                                        self.settings.auto_archive
                                            || s.find_thread_dir(&board_code, thread_no).is_some()
                                    })
                                    .cloned();
                                let op_time = self.op_time_for_tab(tabs, id, post.time);
                                return PluginTask::perform(
                                    download_thread_post_original(
                                        client,
                                        store_cloned,
                                        board_code,
                                        thread_no,
                                        op_time,
                                        post,
                                    ),
                                    move |(p_no, result)| {
                                        if let Ok(key) = &result {
                                            let _ = open_resolved_chan_media_in_player(
                                                &open_client,
                                                key,
                                                is_sandboxed,
                                            );
                                        }
                                        Message::OriginalMediaDownloaded {
                                            tab_id: id,
                                            post_no: p_no,
                                            result,
                                        }
                                    },
                                );
                            }
                        }
                    }
                }
            }
            AppCommand::OpenFileExplorer => {
                if !self.is_active_context_private(tabs, topo) {
                    let target_dir = self.active_target_archive_dir(tabs, topo);
                    let _ = std::fs::create_dir_all(&target_dir);
                    if !self.is_sandboxed() {
                        let _ = open_local_folder(&target_dir);
                    }
                }
            }
            AppCommand::ToggleImagesOnly => {
                if let (Some(id), Some(_)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let new_mode = match tabs.entry_or_default(id, is_priv).view_mode {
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
            AppCommand::ToggleGallery => {
                if let (Some(id), Some(_)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let new_mode = match tabs.entry_or_default(id, is_priv).view_mode {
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
            AppCommand::ToggleSelectedOnly => {
                if let (Some(id), Some(_)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let new_mode = match tabs.entry_or_default(id, is_priv).view_mode {
                        ThreadViewMode::SelectedOnly => ThreadViewMode::All,
                        _ => ThreadViewMode::SelectedOnly,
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
            AppCommand::ToggleInlineExpand => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind)
                    && matches!(
                        tab_kind,
                        TabKind::View(ChanRoute::Thread { .. })
                            | TabKind::Container
                            | TabKind::View(ChanRoute::Board { .. })
                            | TabKind::View(ChanRoute::Archive { .. })
                    )
                {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let target_path = {
                        let state = tabs.entry_or_default(id, is_priv);
                        if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
                            state
                                .focused_post_with_context(&tab_kind, &self.compiled_filters)
                                .map(|(p, _, _)| vec![p.no])
                        } else {
                            state.stream.sub_focus.clone().or_else(|| {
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
            AppCommand::ToggleMediaZoom => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind)
                    && matches!(
                        tab_kind,
                        TabKind::View(ChanRoute::Thread { .. })
                            | TabKind::Container
                            | TabKind::View(ChanRoute::Archive { .. })
                    )
                {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let target_path = {
                        let state = tabs.entry_or_default(id, is_priv);
                        state.stream.sub_focus.clone().or_else(|| {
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
            AppCommand::ToggleAllInlineExpand => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let to_download = tabs
                        .entry_or_default(id, is_priv)
                        .toggle_all_inline_media(&tab_kind);
                    self.push_view_hint(crate::core::ViewSyncHint::InvalidateTabAllLayouts(id));
                    if !to_download.is_empty() {
                        let store_template = self.archive_for_tab(tabs, topo, id).cloned();
                        let tasks: Vec<_> = to_download
                            .into_iter()
                            .map(|(post, t_no, b_code)| {
                                let client = self.client.for_tab(is_priv);
                                let store = store_template.clone();
                                let op_time = self.op_time_for_tab(tabs, id, post.time);
                                PluginTask::perform(
                                    download_thread_post_original(
                                        client, store, b_code, t_no, op_time, post,
                                    ),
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
            AppCommand::ToggleCatalog => {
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
            AppCommand::ToggleVideoPlayback | AppCommand::ToggleVideoMute => {
                tracing::debug!("external OS media player manages playback state");
            }
            AppCommand::RefreshView => {
                return self.manual_refresh_active_tab(tabs, topo, out);
            }
            AppCommand::RefreshAllThreads => {
                return self.refresh_all_threads(tabs, topo);
            }
            AppCommand::ToggleAutoUpdate => {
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
            AppCommand::NextPage => {
                return self.handle_board_message(tabs, media, topo, out, BoardMessage::NextPage);
            }
            AppCommand::PrevPage => {
                return self.handle_board_message(tabs, media, topo, out, BoardMessage::PrevPage);
            }
            AppCommand::FocusFilterInput => {
                if let Some(tid) = active_id {
                    out.focus_target = Some(FocusTarget::FilterPostsInput(tid));
                }
            }
            AppCommand::OpenArchive => {
                let current_board = active_kind.and_then(|k| match k {
                    TabKind::View(ChanRoute::Board { board_code, .. })
                    | TabKind::View(ChanRoute::Catalog { board_code, .. })
                    | TabKind::View(ChanRoute::Thread { board_code, .. }) => Some(board_code),
                    _ => None,
                });
                return self.update_inner(
                    tabs,
                    media,
                    topo,
                    out,
                    Message::OpenArchive {
                        board_code: current_board,
                    },
                );
            }
            AppCommand::ArchiveCycleBoard => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    if let TabKind::View(ChanRoute::Archive { board_code }) = &tab_kind {
                        let current = board_code
                            .as_ref()
                            .map(|b| b.trim_start_matches('/').to_string());
                        tabs.entry_or_default(id, is_priv)
                            .toggle_archive_board_picker(current.as_deref());
                    } else {
                        let (nav, view_mode) = {
                            let state = tabs.entry_or_default(id, is_priv);
                            let nav = state.selected_post_body_scroll_target(
                                &tab_kind,
                                &self.compiled_filters,
                                false,
                            );
                            (nav, state.view_mode)
                        };
                        return self.scroll_to_nav_target(
                            tabs, topo, out, &tab_kind, view_mode, nav,
                        );
                    }
                }
            }
            AppCommand::ArchiveRescan => {
                if matches!(active_kind, Some(TabKind::View(ChanRoute::Archive { .. }))) {
                    return self.handle_archive_message(
                        tabs,
                        topo,
                        out,
                        ArchiveMessage::RescanArchive,
                    );
                }
            }
            AppCommand::ArchiveToggleFullMedia => {
                if matches!(active_kind, Some(TabKind::View(ChanRoute::Archive { .. }))) {
                    return self.handle_archive_message(
                        tabs,
                        topo,
                        out,
                        ArchiveMessage::ToggleFullMediaOnly,
                    );
                }
            }
            AppCommand::TogglePostNesting => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    if matches!(
                        tab_kind,
                        TabKind::View(ChanRoute::Board { .. })
                            | TabKind::View(ChanRoute::Archive { .. })
                    ) {
                        tabs.entry_or_default(id, is_priv)
                            .toggle_focused_op_comment_expansion(
                                &tab_kind,
                                &self.compiled_filters,
                            );
                        self.push_view_hint(crate::core::ViewSyncHint::EnsureTab {
                            tab_id: id,
                            is_private: is_priv,
                        });
                    } else {
                        return self.toggle_post_nesting_with_cross_quotes(
                            tabs, topo, id, &tab_kind, false,
                        );
                    }
                }
            }
            AppCommand::NavigateNextNested => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let nav = state.navigate_nested(&tab_kind, true);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                }
            }
            AppCommand::NavigatePrevNested => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let nav = state.navigate_nested(&tab_kind, false);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                }
            }
            AppCommand::ToggleSubNesting => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    if matches!(
                        tab_kind,
                        TabKind::View(ChanRoute::Board { .. })
                            | TabKind::View(ChanRoute::Archive { .. })
                    ) {
                        tabs.entry_or_default(id, is_priv)
                            .toggle_all_op_comment_expansion(&tab_kind, &self.compiled_filters);
                        self.push_view_hint(crate::core::ViewSyncHint::EnsureTab {
                            tab_id: id,
                            is_private: is_priv,
                        });
                    } else {
                        return self.toggle_post_nesting_with_cross_quotes(
                            tabs, topo, id, &tab_kind, true,
                        );
                    }
                }
            }
            AppCommand::CloseFocusedNestedPost => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let closed = {
                        let state = tabs.entry_or_default(id, is_priv);
                        state
                            .close_focused_nested_post()
                            .map(|nav| (nav, state.view_mode))
                    };
                    if let Some((nav, view_mode)) = closed {
                        self.push_view_hint(crate::core::ViewSyncHint::EnsureTab {
                            tab_id: id,
                            is_private: is_priv,
                        });
                        self.push_view_hint(crate::core::ViewSyncHint::InvalidateTabAllLayouts(id));
                        return self
                            .scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                    }
                }
            }
            AppCommand::ScrollViewUp => {
                return self.scroll_active_view(tabs, topo, out, -80.0);
            }
            AppCommand::ScrollViewDown => {
                return self.scroll_active_view(tabs, topo, out, 80.0);
            }
            AppCommand::ScrollViewPageUp => {
                let page_delta = if let Some(id) = active_id {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    -(state.viewport_height * 0.85).max(200.0)
                } else {
                    -500.0
                };
                return self.scroll_active_view(tabs, topo, out, page_delta);
            }
            AppCommand::ScrollViewPageDown => {
                let page_delta = if let Some(id) = active_id {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    (state.viewport_height * 0.85).max(200.0)
                } else {
                    500.0
                };
                return self.scroll_active_view(tabs, topo, out, page_delta);
            }
            AppCommand::CycleCatalogSort => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    match tab_kind {
                        TabKind::View(ChanRoute::Catalog { .. }) => {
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
                        TabKind::View(ChanRoute::Thread { .. }) | TabKind::Container => {
                            let state = tabs.entry_or_default(id, is_priv);
                            state.toggle_focused_post_selection(&tab_kind, &self.compiled_filters);
                            state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
                        }
                        _ => {}
                    }
                }
            }
            AppCommand::JumpBackward => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let nav = state.jump_backward_in_tab(&tab_kind);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                }
            }
            AppCommand::JumpForward => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let nav = state.jump_forward_in_tab(&tab_kind);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                }
            }
            AppCommand::CopyPostText => {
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
                        return PluginTask::none();
                    }
                }
            }
            AppCommand::CopyPostMedia => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let target = {
                        let state = tabs.entry_or_default(id, is_priv);
                        state
                            .focused_post_with_context(&tab_kind, &self.compiled_filters)
                            .filter(|(p, _, _)| p.has_file())
                    };

                    if let Some((post, thread_no, board_code)) = target {
                        let store = self.archive_for_tab(tabs, topo, id);

                        if let Some(target_path) =
                            self.client
                                .resolve_thread_media(store, &board_code, thread_no, &post)
                        {
                            if let Ok(payload) =
                                load_media_clipboard_payload(&self.client, store, &target_path)
                            {
                                self.last_clipboard_payload = Some(payload.clone());
                                out.clipboard_write = Some(payload);
                                return PluginTask::none();
                            }
                        } else {
                            let client = self.client.for_tab(is_priv);
                            let store_cloned = store.cloned();
                            let op_time = self.op_time_for_tab(tabs, id, post.time);
                            return PluginTask::perform(
                                download_and_load_clipboard_media_payload(
                                    client,
                                    store_cloned,
                                    board_code,
                                    thread_no,
                                    op_time,
                                    post,
                                ),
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
            AppCommand::QuoteSelectedPost => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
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
            AppCommand::ToggleQuickReply => {
                if let Some(target_id) = Self::quick_reply_target_tab_id(topo) {
                    let is_currently_open = tabs
                        .get(target_id)
                        .map(|s| s.draft.is_open)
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
            AppCommand::LoadCaptcha => {
                if let Some(target_id) = Self::quick_reply_target_tab_id(topo)
                    && tabs
                        .get(target_id)
                        .map(|s| s.draft.is_open)
                        .unwrap_or(false)
                {
                    return self.handle_quick_reply_message(
                        tabs,
                        topo,
                        out,
                        QuickReplyMessage::LoadCaptcha,
                    );
                }
            }
            AppCommand::SubmitPost => {
                if let Some(target_id) = Self::quick_reply_target_tab_id(topo)
                    && tabs
                        .get(target_id)
                        .map(|s| s.draft.is_open)
                        .unwrap_or(false)
                {
                    return self.handle_quick_reply_message(
                        tabs,
                        topo,
                        out,
                        QuickReplyMessage::Submit,
                    );
                }
            }
            AppCommand::DeleteSelectedPost => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    if matches!(tab_kind, TabKind::View(ChanRoute::Archive { .. })) {
                        let archive_target = {
                            let state = tabs.entry_or_default(id, is_priv);
                            state
                                .archive_threads()
                                .and_then(|threads| threads.get(state.focused_idx))
                                .map(|r| (r.board.clone(), r.thread_no))
                        };
                        if let Some((board_code, thread_no)) = archive_target {
                            return self.handle_archive_message(
                                tabs,
                                topo,
                                out,
                                ArchiveMessage::DeleteThread {
                                    board_code,
                                    thread_no,
                                },
                            );
                        }
                    }

                    let target = {
                        let state = tabs.entry_or_default(id, is_priv);
                        state
                            .focused_post_with_context(&tab_kind, &self.compiled_filters)
                            .filter(|(p, _, _)| state.is_you_post(p.no))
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
            AppCommand::TogglePostYou => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let target_post_no = {
                        let state = tabs.entry_or_default(id, is_priv);
                        state
                            .focused_post_with_context(&tab_kind, &self.compiled_filters)
                            .map(|(p, _, _)| p.no)
                    };
                    if let Some(post_no) = target_post_no {
                        self.toggle_post_you_on_tab(tabs, topo, out, id, post_no);
                    }
                }
            }
            AppCommand::TogglePostPreview => {
                if let Some(target_id) = Self::quick_reply_target_tab_id(topo)
                    && tabs
                        .get(target_id)
                        .map(|s| s.draft.is_open)
                        .unwrap_or(false)
                {
                    return self.handle_quick_reply_message(
                        tabs,
                        topo,
                        out,
                        QuickReplyMessage::TogglePreviewMode,
                    );
                }
            }
            AppCommand::ToggleCaptchaFocus => {
                if let Some(target_id) = Self::quick_reply_target_tab_id(topo)
                    && tabs
                        .get(target_id)
                        .map(|s| s.draft.is_open)
                        .unwrap_or(false)
                {
                    return self.handle_quick_reply_message(
                        tabs,
                        topo,
                        out,
                        QuickReplyMessage::ToggleCaptchaFocus,
                    );
                }
            }
            AppCommand::NavigateNextYouReply => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let nav = state.jump_to_you_reply(&tab_kind, &self.compiled_filters, true);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                }
            }
            AppCommand::NavigatePrevYouReply => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        let nav = state.jump_to_you_reply(&tab_kind, &self.compiled_filters, false);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                }
            }
            AppCommand::JumpToNewPosts => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let node_unread = Self::tab_unread_count(topo, id);
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let (nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_priv);
                        if state.unread_count == 0 && node_unread > 0 {
                            state.unread_count = node_unread;
                        }
                        let nav = state.jump_to_new_posts(&tab_kind, &self.compiled_filters);
                        (nav, state.view_mode)
                    };
                    self.sync_tab_unread_badges(tabs, topo, out, id);
                    return self.scroll_to_nav_target(tabs, topo, out, &tab_kind, view_mode, nav);
                }
            }
            AppCommand::TogglePostSelection => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    state.toggle_focused_post_selection(&tab_kind, &self.compiled_filters);
                    state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
                }
            }
            AppCommand::ScreenshotSelectedPosts => {
                return self.trigger_active_screenshot(
                    tabs,
                    topo,
                    out,
                    ScreenshotScope::SelectedOrFocused,
                );
            }
            AppCommand::ScreenshotThread => {
                return self.trigger_active_screenshot(
                    tabs,
                    topo,
                    out,
                    ScreenshotScope::EntireThread,
                );
            }
        }
        PluginTask::none()
    }

    pub(crate) fn toggle_post_nesting_with_cross_quotes(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: bough_core::TabId,
        tab_kind: &TabKind,
        sub_only: bool,
    ) -> PluginTask<Message> {
        use crate::core::ViewSyncHint;
        use crate::model::api::RequestPriority;
        use crate::model::api::post::{
            QuoteTarget, ResolvedQuote, encode_cross_thread_child_key, is_cross_thread_child_key,
        };
        use crate::model::archive_store::ArchiveStore;
        use crate::model::session::PostStream;

        let is_priv = self.is_tab_private(tabs, topo, tab_id);
        let root_single_thread = match tab_kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => Some((ArchiveStore::clean_board(board_code), *thread_no)),
            _ => None,
        };

        let cross_requests: Vec<(String, Option<u64>, u64)> = {
            let state = tabs.entry_or_default(tab_id, is_priv);

            if !sub_only {
                let Some((root_key, mut local_targets, cross_items)) =
                    state.post_stream(tab_kind).and_then(|stream| {
                        let item = stream.get(state.focused_idx)?;
                        let root_key = item.post.stream_key();
                        let mut local_targets = Vec::new();
                        match stream {
                            PostStream::SingleThread { thread, .. } => {
                                for reply_no in thread.replies_to(root_key) {
                                    if reply_no != root_key
                                        && thread.find_post(reply_no).is_some()
                                        && !local_targets.contains(&reply_no)
                                    {
                                        local_targets.push(reply_no);
                                    }
                                }
                            }
                            PostStream::MergedContainer(items) => {
                                for other in items {
                                    let other_key = other.post.stream_key();
                                    for quote in other.post.extract_quote_targets() {
                                        if let QuoteTarget::Local(q_no) = quote
                                            && q_no == root_key
                                            && other_key != root_key
                                            && !local_targets.contains(&other_key)
                                        {
                                            local_targets.push(other_key);
                                        }
                                    }
                                }
                            }
                        }
                        let mut cross_items: Vec<(u64, String, Option<u64>, u64)> = Vec::new();
                        for rq in item.post.extract_resolved_quotes(
                            item.board_code,
                            item.thread_no,
                            |k| stream.find_by_no(k).is_some(),
                        ) {
                            match rq {
                                ResolvedQuote::Local(q_no) => {
                                    if q_no != root_key
                                        && stream.find_by_no(q_no).is_some()
                                        && !local_targets.contains(&q_no)
                                    {
                                        local_targets.push(q_no);
                                    }
                                }
                                ResolvedQuote::CrossThread {
                                    board_code,
                                    thread_no,
                                    post_key,
                                } => {
                                    let ck = encode_cross_thread_child_key(&board_code, post_key);
                                    if !cross_items.iter().any(|(existing, ..)| *existing == ck) {
                                        cross_items.push((ck, board_code, thread_no, post_key));
                                    }
                                }
                                ResolvedQuote::CrossBoard(_) | ResolvedQuote::Url(_) => {}
                            }
                        }
                        Some((root_key, local_targets, cross_items))
                    })
                else {
                    return PluginTask::none();
                };

                let has_nested = state
                    .nested_quotes
                    .iter()
                    .any(|(p, _)| p.first() == Some(&root_key));

                if has_nested {
                    state
                        .nested_quotes
                        .retain(|(p, _)| p.first() != Some(&root_key));
                    state.retain_media_paths(|p| p == [root_key] || p.first() != Some(&root_key));
                    state.set_focused_nested_path(None);
                    state.set_pending_collapse_check(vec![root_key]);
                    state.cross_quote_generation = state.cross_quote_generation.wrapping_add(1);
                    self.push_view_hint(ViewSyncHint::EnsureTab {
                        tab_id,
                        is_private: is_priv,
                    });
                    self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
                    return PluginTask::none();
                }

                local_targets.sort_unstable();
                let added = !local_targets.is_empty() || !cross_items.is_empty();
                for t_no in local_targets {
                    state.nested_quotes.push((vec![root_key], t_no));
                }
                let mut reqs = Vec::with_capacity(cross_items.len());
                for (ck, b, t_opt, pk) in cross_items {
                    state.nested_quotes.push((vec![root_key], ck));
                    reqs.push((b, t_opt, pk));
                }
                if added {
                    state.set_pending_expand_check(vec![root_key]);
                    state.cross_quote_generation = state.cross_quote_generation.wrapping_add(1);
                }
                reqs
            } else {
                let Some(root_key) = state
                    .post_stream(tab_kind)
                    .and_then(|s| s.get(state.focused_idx))
                    .map(|item| item.post.stream_key())
                else {
                    return PluginTask::none();
                };
                let target_path = state
                    .stream
                    .sub_focus
                    .clone()
                    .unwrap_or_else(|| vec![root_key]);

                let has_sub = state.nested_quotes.iter().any(|(p, _)| p == &target_path);
                if has_sub {
                    state
                        .nested_quotes
                        .retain(|(p, _)| !p.starts_with(&target_path));
                    state.retain_media_paths(|p| {
                        !p.starts_with(&target_path) || p == target_path.as_slice()
                    });
                    if state
                        .focused_nested_path()
                        .is_some_and(|fp| fp.starts_with(&target_path) && fp != target_path.as_slice())
                    {
                        state.set_focused_nested_path(
                            (target_path.len() > 1).then(|| target_path.clone()),
                        );
                    }
                    state.set_pending_collapse_check(target_path);
                    state.cross_quote_generation = state.cross_quote_generation.wrapping_add(1);
                    self.push_view_hint(ViewSyncHint::EnsureTab {
                        tab_id,
                        is_private: is_priv,
                    });
                    self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
                    return PluginTask::none();
                }

                let expanded = state
                    .post_and_thread_at_path(tab_kind, &target_path)
                    .map(|(post, post_board, post_thread_no, opt_thread)| {
                        let clean_pb = ArchiveStore::clean_board(&post_board);
                        let is_cross_parent = target_path
                            .last()
                            .is_some_and(|&k| is_cross_thread_child_key(k))
                            && root_single_thread.as_ref()
                                != Some(&(clean_pb.clone(), post_thread_no));
                        let p_key = post.stream_key();
                        let mut local_targets = Vec::new();
                        let mut cross_items: Vec<(u64, String, Option<u64>, u64)> = Vec::new();

                        if let Some(t) = opt_thread {
                            let replies: Vec<u64> = if is_cross_parent {
                                state
                                    .cross_threads_replies
                                    .get(&(clean_pb.clone(), post_thread_no))
                                    .and_then(|m| m.get(&p_key))
                                    .cloned()
                                    .unwrap_or_else(|| t.replies_to(p_key))
                            } else {
                                t.replies_to(p_key)
                            };
                            for reply_key in replies {
                                if t.find_post(reply_key).is_none() {
                                    continue;
                                }
                                if is_cross_parent {
                                    let ck = encode_cross_thread_child_key(&clean_pb, reply_key);
                                    if !target_path.contains(&ck)
                                        && !cross_items.iter().any(|(e, ..)| *e == ck)
                                    {
                                        cross_items.push((
                                            ck,
                                            clean_pb.clone(),
                                            Some(post_thread_no),
                                            reply_key,
                                        ));
                                    }
                                } else if !target_path.contains(&reply_key)
                                    && !local_targets.contains(&reply_key)
                                {
                                    local_targets.push(reply_key);
                                }
                            }
                        } else if let Some(PostStream::MergedContainer(items)) =
                            state.post_stream(tab_kind)
                        {
                            for other in items {
                                let other_key = other.post.stream_key();
                                for quote in other.post.extract_quote_targets() {
                                    if let QuoteTarget::Local(q_no) = quote
                                        && q_no == p_key
                                        && !target_path.contains(&other_key)
                                        && !local_targets.contains(&other_key)
                                    {
                                        local_targets.push(other_key);
                                    }
                                }
                            }
                        }

                        for rq in post.extract_resolved_quotes(
                            &clean_pb,
                            post_thread_no,
                            |k| {
                                if let Some(t) = opt_thread {
                                    t.find_post(k).is_some()
                                } else {
                                    state
                                        .post_stream(tab_kind)
                                        .is_some_and(|s| s.find_by_no(k).is_some())
                                }
                            },
                        ) {
                            match rq {
                                ResolvedQuote::Local(q_key) => {
                                    if is_cross_parent {
                                        let ck = encode_cross_thread_child_key(&clean_pb, q_key);
                                        if !target_path.contains(&ck)
                                            && !cross_items.iter().any(|(e, ..)| *e == ck)
                                        {
                                            cross_items.push((
                                                ck,
                                                clean_pb.clone(),
                                                Some(post_thread_no),
                                                q_key,
                                            ));
                                        }
                                    } else if !target_path.contains(&q_key)
                                        && !local_targets.contains(&q_key)
                                    {
                                        local_targets.push(q_key);
                                    }
                                }
                                ResolvedQuote::CrossThread {
                                    board_code,
                                    thread_no,
                                    post_key,
                                } => {
                                    let ck = encode_cross_thread_child_key(&board_code, post_key);
                                    if !target_path.contains(&ck)
                                        && !cross_items.iter().any(|(e, ..)| *e == ck)
                                    {
                                        cross_items.push((ck, board_code, thread_no, post_key));
                                    }
                                }
                                ResolvedQuote::CrossBoard(_) | ResolvedQuote::Url(_) => {}
                            }
                        }

                        (local_targets, cross_items)
                    });

                let Some((mut local_targets, cross_items)) = expanded else {
                    return PluginTask::none();
                };
                local_targets.sort_unstable();
                let added = !local_targets.is_empty() || !cross_items.is_empty();
                for t_no in local_targets {
                    state.nested_quotes.push((target_path.clone(), t_no));
                }
                let mut reqs = Vec::with_capacity(cross_items.len());
                for (ck, b, t_opt, pk) in cross_items {
                    state.nested_quotes.push((target_path.clone(), ck));
                    reqs.push((b, t_opt, pk));
                }
                if added {
                    state.set_pending_expand_check(target_path);
                    state.cross_quote_generation = state.cross_quote_generation.wrapping_add(1);
                }
                reqs
            }
        };

        let mut tasks = Vec::new();
        for (b, t_opt, pk) in cross_requests {
            let t = self.request_cross_quote_resolution(
                tabs,
                topo,
                tab_id,
                b,
                t_opt,
                pk,
                RequestPriority::Background,
            );
            if !t.is_empty() {
                tasks.push(t);
            }
        }
        self.push_view_hint(ViewSyncHint::EnsureTab {
            tab_id,
            is_private: is_priv,
        });
        self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
        PluginTask::batch(tasks)
    }
}
