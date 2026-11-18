use bough_core::PluginTabStore;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::state::{ExternalAction, SelectionAction, TabSession};
use crate::gui::app::tasks::download_thread_post_original;
use crate::gui::app::{ChanOutcome, ChanPlugin, ChanTopology};
use crate::gui::components::PostStreamMessage;
use crate::gui::components::board_view::BoardMessage;
use crate::gui::components::thread_view::ThreadViewMode;
use crate::model::command::AppCommand;
use crate::model::session::NavTarget;
use crate::model::tab::{ChanRoute, TabKind};

impl ChanPlugin {
    pub(crate) fn handle_command(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        media: &mut bough_iced::MediaCache,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        cmd: AppCommand,
    ) -> Task<Message> {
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
                            && state.focused_nested_path.is_none()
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
                                crate::gui::components::archive_view::ArchiveMessage::BoardSelected(
                                    label,
                                ),
                            );
                        }
                        SelectionAction::OpenThread {
                            board_code,
                            thread_no,
                            subject,
                        } => {
                            let clean_sub: String = subject.chars().take(36).collect();
                            let title = format!("/{}/ - {}", board_code, clean_sub);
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
                        let clean_sub: String = subject.chars().take(36).collect();
                        let title = format!("/{}/ - {}", board_code, clean_sub);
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
                        if let Some(ref path) = state.focused_nested_path.clone() {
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
                        return Task::none();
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
                        return Task::none();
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
                                if let Some(disk_path) = target.as_disk_path() {
                                    let _ = bough_iced::open_native_media_player(
                                        &disk_path.to_string_lossy(),
                                        is_sandboxed,
                                    );
                                }
                            } else {
                                let client = self.client.clone();
                                let store_cloned = store.cloned();
                                let op_time = self.op_time_for_tab(tabs, id, post.time);
                                return Task::perform(
                                    download_thread_post_original(
                                        client,
                                        store_cloned,
                                        board_code,
                                        thread_no,
                                        op_time,
                                        post,
                                    ),
                                    move |(p_no, result)| {
                                        if let Ok(key) = &result
                                            && let Some(disk_path) = key.as_disk_path()
                                        {
                                            let _ = bough_iced::open_native_media_player(
                                                &disk_path.to_string_lossy(),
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
                        let _ = bough_iced::open_local_folder(&target_dir);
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
                            state.focused_nested_path.clone().or_else(|| {
                                state
                                    .focused_post_with_context(&tab_kind, &self.compiled_filters)
                                    .map(|(p, _, _)| vec![p.no])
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
                            state.focused_nested_path.clone().or_else(|| {
                                state
                                    .focused_post_with_context(&tab_kind, &self.compiled_filters)
                                    .map(|(p, _, _)| vec![p.no])
                            })
                        }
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
                    if !to_download.is_empty() {
                        let store_template = self.archive_for_tab(tabs, topo, id).cloned();
                        let tasks: Vec<_> = to_download
                            .into_iter()
                            .map(|(post, t_no, b_code)| {
                                let client = self.client.clone();
                                let store = store_template.clone();
                                let op_time = self.op_time_for_tab(tabs, id, post.time);
                                Task::perform(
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
                        return Task::batch(tasks);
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
                                Message::Catalog(
                                    crate::gui::components::catalog_view::CatalogMessage::BackToBoard,
                                ),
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
            AppCommand::ToggleVideoPlayback => {
                tracing::debug!("external OS media player manages playback state");
            }
            AppCommand::ToggleVideoMute => {
                tracing::debug!("external OS media player manages playback state");
            }
            AppCommand::RefreshView => {
                return self.manual_refresh_active_tab(tabs, topo);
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
                return bough_iced::focus_and_select_all(bough_iced::filter_posts_input_id(
                    active_id,
                ));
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
                        crate::gui::components::archive_view::ArchiveMessage::RescanArchive,
                    );
                }
            }
            AppCommand::ArchiveToggleFullMedia => {
                if matches!(active_kind, Some(TabKind::View(ChanRoute::Archive { .. }))) {
                    return self.handle_archive_message(
                        tabs,
                        topo,
                        out,
                        crate::gui::components::archive_view::ArchiveMessage::ToggleFullMediaOnly,
                    );
                }
            }
            AppCommand::IncreaseFontSize => {
                self.settings.step_font_scale(0.1);
                out.save_settings = true;
            }
            AppCommand::DecreaseFontSize => {
                self.settings.step_font_scale(-0.1);
                out.save_settings = true;
            }
            AppCommand::ResetFontSize => {
                self.settings.reset_font_scale();
                out.save_settings = true;
            }
            AppCommand::TogglePostNesting => {
                if let (Some(id), Some(tab_kind)) = (active_id, active_kind) {
                    let is_priv = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_priv);
                    if matches!(
                        tab_kind,
                        TabKind::View(ChanRoute::Board { .. })
                            | TabKind::View(ChanRoute::Archive { .. })
                    ) {
                        state.toggle_focused_op_comment_expansion(
                            &tab_kind,
                            &self.compiled_filters,
                        );
                    } else {
                        state.toggle_root_post_nesting(&tab_kind);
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
                    let state = tabs.entry_or_default(id, is_priv);
                    if matches!(
                        tab_kind,
                        TabKind::View(ChanRoute::Board { .. })
                            | TabKind::View(ChanRoute::Archive { .. })
                    ) {
                        state.toggle_all_op_comment_expansion(&tab_kind, &self.compiled_filters);
                    } else {
                        state.toggle_sub_post_nesting(&tab_kind);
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
                                crate::gui::app::state::CatalogSort::BumpOrder => {
                                    crate::gui::app::state::CatalogSort::Date
                                }
                                crate::gui::app::state::CatalogSort::Date => {
                                    crate::gui::app::state::CatalogSort::Replies
                                }
                                crate::gui::app::state::CatalogSort::Replies => {
                                    crate::gui::app::state::CatalogSort::Images
                                }
                                crate::gui::app::state::CatalogSort::Images => {
                                    crate::gui::app::state::CatalogSort::BumpOrder
                                }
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
                        let clip = iced::clipboard::Content::Text(text);
                        self.last_clipboard_content = Some(clip.clone());
                        out.clipboard_write = Some(clip);
                        return Task::none();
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
                            if let Ok(content) =
                                crate::gui::app::tasks::load_media_clipboard_content(
                                    &self.client,
                                    store,
                                    &target_path,
                                )
                            {
                                self.last_clipboard_content = Some(content.clone());
                                out.clipboard_write = Some(content);
                                return Task::none();
                            }
                        } else {
                            let client = self.client.clone();
                            let store_cloned = store.cloned();
                            let op_time = self.op_time_for_tab(tabs, id, post.time);
                            return Task::perform(
                                crate::gui::app::tasks::download_and_load_clipboard_media(
                                    client,
                                    store_cloned,
                                    board_code,
                                    thread_no,
                                    op_time,
                                    post,
                                ),
                                move |(post_no, result, clipboard_content)| {
                                    Message::CopyMediaReady {
                                        tab_id: id,
                                        post_no,
                                        result,
                                        clipboard_content,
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
                            .map(|(p, thread_no, board_code)| (board_code, thread_no, p.no))
                    };
                    if let Some((board_code, thread_no, post_no)) = target_ctx {
                        return self.handle_quick_reply_message(
                            tabs,
                            topo,
                            out,
                            crate::gui::components::quick_reply::QuickReplyMessage::QuotePostWithContext {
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
                            crate::gui::components::quick_reply::QuickReplyMessage::Close,
                        );
                    } else {
                        return self.handle_quick_reply_message(
                            tabs,
                            topo,
                            out,
                            crate::gui::components::quick_reply::QuickReplyMessage::Open,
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
                        crate::gui::components::quick_reply::QuickReplyMessage::LoadCaptcha,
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
                        crate::gui::components::quick_reply::QuickReplyMessage::Submit,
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
                                crate::gui::components::archive_view::ArchiveMessage::DeleteThread {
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
                            crate::gui::components::quick_reply::QuickReplyMessage::OpenDeleteConfirm {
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
                        crate::gui::components::quick_reply::QuickReplyMessage::TogglePreviewMode,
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
                        crate::gui::components::quick_reply::QuickReplyMessage::ToggleCaptchaFocus,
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
                    crate::gui::app::state::ScreenshotScope::SelectedOrFocused,
                );
            }
            AppCommand::ScreenshotThread => {
                return self.trigger_active_screenshot(
                    tabs,
                    topo,
                    crate::gui::app::state::ScreenshotScope::EntireThread,
                );
            }
        }
        Task::none()
    }
}
