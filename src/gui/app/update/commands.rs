use iced::widget::operation::focus;
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::state::{ExternalAction, SelectionAction};
use crate::gui::app::tasks::download_thread_post_original;
use crate::gui::app::IcedApp;
use crate::gui::components::board_view::BoardMessage;
use crate::gui::components::container_merged_view::{container_post_card_id, CONTAINER_SCROLLABLE_ID};
use crate::gui::components::search_bar::BOTTOM_SEARCH_INPUT_ID;
use crate::gui::components::sidebar::{SIDEBAR_URL_INPUT_ID, TAB_RENAME_INPUT_ID};
use crate::gui::components::thread_view::{post_card_id, ThreadViewMode, THREAD_SCROLLABLE_ID};
use crate::gui::components::PostStreamMessage;
use crate::gui::operation::find_bounds;
use crate::model::command::AppCommand;
use crate::model::session::NavTarget;
use crate::model::tab::TabKind;

impl IcedApp {
    pub(crate) fn handle_command(&mut self, cmd: AppCommand) -> Task<Message> {
        let active_id = self.tab_tree.active_tab_id;
        match cmd {
            AppCommand::SelectNextTab => {
                self.tab_tree.select_next();
                return self.switch_to_active_tab();
            }
            AppCommand::SelectPrevTab => {
                self.tab_tree.select_prev();
                return self.switch_to_active_tab();
            }
            AppCommand::SwitchParentTab => {
                if self.tab_tree.select_parent() {
                    return self.switch_to_active_tab();
                }
            }
            AppCommand::SwitchChildTab => {
                if self.tab_tree.select_child() {
                    return self.switch_to_active_tab();
                }
            }
            AppCommand::SwitchNextSiblingTab => {
                if self.tab_tree.select_next_sibling() {
                    return self.switch_to_active_tab();
                }
            }
            AppCommand::SwitchPrevSiblingTab => {
                if self.tab_tree.select_prev_sibling() {
                    return self.switch_to_active_tab();
                }
            }
            AppCommand::NewTab => {
                let parent_id = self.tab_tree.active_tab_id;
                let tab_id = self.tab_tree.add_tab(
                    parent_id,
                    "New Tab".to_string(),
                    TabKind::Blank,
                );
                self.tab_tree.select_tab(tab_id);
                self.sidebar_visible = true;
                return focus(Id::new(SIDEBAR_URL_INPUT_ID));
            }
            AppCommand::NewContainer => {
                let parent_id = self.tab_tree.active_tab_id;
                let tab_id = self.tab_tree.add_container(parent_id, "Container".to_string());
                self.tab_tree.select_tab(tab_id);
                self.renaming_tab = Some(tab_id);
                self.renaming_title = "Container".to_string();
                self.sidebar_visible = true;
                return focus(Id::new(TAB_RENAME_INPUT_ID));
            }
            AppCommand::CloseActiveTab => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let visible = self.tab_tree.flatten_visible();
                    let next_tab_id = if let Some(idx) = visible.iter().position(|t| t.id == id) {
                        if idx + 1 < visible.len() {
                            Some(visible[idx + 1].id)
                        } else if idx > 0 {
                            Some(visible[idx - 1].id)
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    self.tab_tree.remove_tab(id);
                    if let Some(next_id) = next_tab_id {
                        self.tab_tree.select_tab(next_id);
                        return self.switch_to_active_tab();
                    }
                }
            }
            AppCommand::ToggleSidebar => {
                self.sidebar_visible = !self.sidebar_visible;
            }
            AppCommand::MoveTabUp => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.move_up(id);
                }
            }
            AppCommand::MoveTabDown => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.move_down(id);
                }
            }
            AppCommand::IncreaseIndent => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.increase_indent(id);
                }
            }
            AppCommand::DecreaseIndent => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.decrease_indent(id);
                }
            }
            AppCommand::CollapseActiveTab => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.set_collapsed(id, true);
                }
            }
            AppCommand::ExpandActiveTab => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_tree.set_collapsed(id, false);
                }
            }
            AppCommand::NavigateNext => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let (nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let nav = state.navigate_next(&tab_kind, &self.compiled_filters);
                        if let NavTarget::FocusCard { item_no, .. } = nav {
                            if matches!(tab_kind, TabKind::Catalog { .. }) {
                                state.ensure_comment_content_for_post_no(item_no);
                            } else {
                                let idx = state.focused_idx;
                                state.ensure_comment_content_at(idx);
                            }
                        }
                        (nav, state.view_mode)
                    };
                    if matches!(tab_kind, TabKind::Thread { .. }) {
                        self.sync_tab_unread_badges(id);
                    }
                    return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                }
            }
            AppCommand::NavigatePrev => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let (nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let nav = state.navigate_prev(&tab_kind, &self.compiled_filters);
                        if let NavTarget::FocusCard { item_no, .. } = nav {
                            if matches!(tab_kind, TabKind::Catalog { .. }) {
                                state.ensure_comment_content_for_post_no(item_no);
                            } else {
                                let idx = state.focused_idx;
                                state.ensure_comment_content_at(idx);
                            }
                        }
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                }
            }
            AppCommand::NavigateTop => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let (nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let nav = state.navigate_top(&tab_kind, &self.compiled_filters);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                }
            }
            AppCommand::NavigateBottom => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let (nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let nav = state.navigate_bottom(&tab_kind, &self.compiled_filters);
                        (nav, state.view_mode)
                    };
                    if matches!(tab_kind, TabKind::Thread { .. }) {
                        self.sync_tab_unread_badges(id);
                    }
                    return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                }
            }
            AppCommand::ScrollSelectedToTop => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let (nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let nav = state.selected_scroll_target(&tab_kind, &self.compiled_filters, true);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                }
            }
            AppCommand::ScrollSelectedToBottom => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let (nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let nav = state.selected_scroll_target(&tab_kind, &self.compiled_filters, false);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                }
            }
            AppCommand::OpenSelected => {
                if let Some(id) = active_id
                    && let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone())
                {
                    let (view_mode, gallery_post_no, action) = {
                        let state = self.tab_states.entry(id).or_default();
                        let view_mode = state.view_mode;
                        let gallery_post_no = if view_mode == ThreadViewMode::Gallery
                            && state.focused_nested_path.is_none()
                            && matches!(tab_kind, TabKind::Thread { .. } | TabKind::Container)
                        {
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
                        return self.update(Message::PostStream(
                            PostStreamMessage::OpenMediaExternal(p_no),
                        ));
                    }
                    match action {
                        SelectionAction::None => {}
                        SelectionAction::SelectArchiveBoard(choice) => {
                            let label = choice.unwrap_or_else(|| "All Boards".to_string());
                            return self.handle_archive_message(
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
                            return self.open_child_thread_tab(board_code, thread_no, title);
                        }
                        SelectionAction::MediaToggled(outcome) => {
                            return self.dispatch_media_toggle_outcome(id, outcome);
                        }
                    }
                }
            }
            AppCommand::OpenThreadBackground => {
                if let Some(id) = active_id
                    && let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone())
                {
                    let target = self
                        .tab_states
                        .entry(id)
                        .or_default()
                        .resolve_open_thread_target(&tab_kind, &self.compiled_filters);
                    if let Some((board_code, thread_no, subject)) = target {
                        let clean_sub: String = subject.chars().take(36).collect();
                        let title = format!("/{}/ - {}", board_code, clean_sub);
                        return self.open_child_thread_tab_in_background(
                            board_code, thread_no, title,
                        );
                    }
                }
            }
            AppCommand::OpenImageExternal => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(ref path) = state.focused_nested_path.clone() {
                        let target_no = *path.last().unwrap();
                        if let Some(tab) = self.tab_tree.get_active_tab() {
                            match &tab.kind {
                                TabKind::Thread { .. } => {
                                    if let Some(thread) = &state.thread_data
                                        && let Some(idx) = thread.posts.iter().position(|p| p.no == target_no) {
                                            let cur_no = thread.posts[state.focused_idx].no;
                                            state.jump_list.record_jump(crate::gui::app::state::JumpPosition {
                                                post_no: cur_no,
                                                nested_path: Some(path.clone()),
                                            });
                                            state.focused_idx = idx;
                                            state.focused_nested_path = None;
                                            let target_id = post_card_id(target_no);
                                            return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                Message::ScrollSelectedToTopResolved {
                                                    placement,
                                                    scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                                }
                                            });
                                        }
                                }
                                TabKind::Container => {
                                    if let Some(idx) = state.merged_posts.iter().position(|i| i.post.no == target_no) {
                                        let cur_no = state.merged_posts[state.focused_idx].post.no;
                                        state.jump_list.record_jump(crate::gui::app::state::JumpPosition {
                                            post_no: cur_no,
                                            nested_path: Some(path.clone()),
                                        });
                                        state.focused_idx = idx;
                                        state.focused_nested_path = None;
                                        let target_id = if state.view_mode == ThreadViewMode::Gallery {
                                            crate::gui::components::container_merged_view::container_gallery_post_card_id(target_no)
                                        } else {
                                            container_post_card_id(target_no)
                                        };
                                        return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                            Message::ScrollSelectedToTopResolved {
                                                placement,
                                                scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                                            }
                                        });
                                    }

                                    let target_info = state.merged_posts.iter().find(|i| i.post.no == target_no)
                                        .map(|item| (item.board_code.clone(), item.thread_no));
                                    if let Some((b_code, t_no)) = target_info {
                                        let cur_no = state.merged_posts[state.focused_idx].post.no;
                                        state.jump_list.record_jump(crate::gui::app::state::JumpPosition {
                                            post_no: cur_no,
                                            nested_path: Some(path.clone()),
                                        });
                                        state.focused_nested_path = None;
                                        return self.open_cross_thread_tab(b_code, t_no, Some(target_no));
                                    }
                                }
                                _ => {}
                            }
                        }
                        return Task::none();
                    }
                    if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Container = &tab.kind {
                            let target = state.merged_posts.get(state.focused_idx).map(|item| (item.board_code.clone(), item.thread_no, item.post.no));
                            if let Some((b_code, t_no, p_no)) = target {
                                return self.open_cross_thread_tab(b_code, t_no, Some(p_no));
                            }
                            return Task::none();
                        }
                    if state.view_mode == ThreadViewMode::Gallery
                        && let Some(thread) = &state.thread_data
                            && let Some(post) = thread.posts.get(state.focused_idx) {
                                let p_no = post.no;
                                return self.update(Message::PostStream(PostStreamMessage::SelectPostAndSwitchView {
                                    post_no: p_no,
                                    mode: ThreadViewMode::All,
                                }));
                            }
                    let storage_dir = self.settings.storage_directory.clone();
                    if let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone()) {
                        match state.activate_external_or_origin(&tab_kind, &self.compiled_filters) {
                            ExternalAction::None => {}
                            ExternalAction::VisitOriginThread {
                                board_code,
                                thread_no,
                                post_no,
                            } => {
                                return self.open_cross_thread_tab(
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
                                let store =
                                    crate::model::archive_store::ArchiveStore::new(&storage_dir);
                                if let Some(target) =
                                    store.get_existing_thread_media(&board_code, thread_no, &post)
                                {
                                    let _ = crate::gui::video::open_native_player(
                                        &target.to_string_lossy(),
                                    );
                                } else {
                                    return Task::perform(
                                        download_thread_post_original(
                                            storage_dir,
                                            board_code,
                                            thread_no,
                                            post,
                                        ),
                                        move |(p_no, result)| {
                                            if let Ok(p) = &result {
                                                let _ = crate::gui::video::open_native_player(
                                                    &p.to_string_lossy(),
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
            }
            AppCommand::OpenFileExplorer => {
                let target_dir = self.active_target_archive_dir();
                let _ = std::fs::create_dir_all(&target_dir);
                let _ = crate::gui::video::open_native_player(&target_dir.to_string_lossy());
            }
            AppCommand::ToggleImagesOnly => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    let new_mode = match state.view_mode {
                        ThreadViewMode::ImagesOnly => ThreadViewMode::All,
                        _ => ThreadViewMode::ImagesOnly,
                    };
                    if self.tab_tree.get_active_tab().is_some() {
                        return self.update(Message::PostStream(PostStreamMessage::ViewModeChanged(new_mode)));
                    }
                }
            }
            AppCommand::ToggleGallery => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    let new_mode = match state.view_mode {
                        ThreadViewMode::Gallery => ThreadViewMode::All,
                        _ => ThreadViewMode::Gallery,
                    };
                    if self.tab_tree.get_active_tab().is_some() {
                        return self.update(Message::PostStream(PostStreamMessage::ViewModeChanged(new_mode)));
                    }
                }
            }
            AppCommand::ToggleSelectedOnly => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    let new_mode = match state.view_mode {
                        ThreadViewMode::SelectedOnly => ThreadViewMode::All,
                        _ => ThreadViewMode::SelectedOnly,
                    };
                    if self.tab_tree.get_active_tab().is_some() {
                        return self.update(Message::PostStream(PostStreamMessage::ViewModeChanged(new_mode)));
                    }
                }
            }
            AppCommand::ToggleInlineExpand => {
                if let Some(id) = active_id
                    && let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone())
                    && matches!(
                        tab_kind,
                        TabKind::Thread { .. }
                            | TabKind::Container
                            | TabKind::Board { .. }
                            | TabKind::Archive { .. }
                    )
                {
                    let target_path = {
                        let state = self.tab_states.entry(id).or_default();
                        if matches!(tab_kind, TabKind::Board { .. }) {
                            state
                                .focused_post_with_context(&tab_kind, &self.compiled_filters)
                                .map(|(p, _, _)| vec![p.no])
                        } else {
                            state
                                .focused_nested_path
                                .clone()
                                .or_else(|| {
                                    state
                                        .focused_post_with_context(&tab_kind, &self.compiled_filters)
                                        .map(|(p, _, _)| vec![p.no])
                                })
                        }
                    };
                    if let Some(path) = target_path {
                        return self.toggle_media_at_path(id, &tab_kind, path, true);
                    }
                }
            }
            AppCommand::ToggleAllInlineExpand => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    let storage_dir = self.settings.storage_directory.clone();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        let to_download = state.toggle_all_inline_media(&tab.kind);
                        if !to_download.is_empty() {
                            let tasks: Vec<_> = to_download
                                .into_iter()
                                .map(|(post, t_no, b_code)| {
                                    let s_dir = storage_dir.clone();
                                    Task::perform(
                                        download_thread_post_original(s_dir, b_code, t_no, post),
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
            }
            AppCommand::ToggleCatalog => {
                if let Some(tab) = self.tab_tree.get_active_tab().cloned() {
                    match tab.kind {
                        TabKind::Board { board_code, .. } => {
                            return self.update(Message::Board(BoardMessage::OpenCatalog(board_code)));
                        }
                        TabKind::Catalog { .. } => {
                            return self.update(Message::Catalog(
                                crate::gui::components::catalog_view::CatalogMessage::BackToBoard,
                            ));
                        }
                        TabKind::Thread { .. } => {
                            return self.update(Message::PostStream(PostStreamMessage::BackToBoard));
                        }
                        _ => {}
                    }
                }
            }
            AppCommand::ToggleVideoPlayback => {
                if let Some(player) = &self.video_player {
                    let _ = player.toggle_pause();
                }
            }
            AppCommand::ToggleVideoMute => {
                if let Some(player) = &self.video_player {
                    let _ = player.toggle_mute();
                }
            }
            AppCommand::RefreshView => {
                return self.manual_refresh_active_tab();
            }
            AppCommand::RefreshAllThreads => {
                return self.refresh_all_threads();
            }
            AppCommand::ToggleAutoUpdate => {
                if let Some(id) = active_id
                    && let Some(tab) = self.tab_tree.get_active_tab()
                    && matches!(tab.kind, TabKind::Thread { .. })
                {
                    let global_default = self.settings.auto_update_threads;
                    let state = self.tab_states.entry(id).or_default();
                    state.toggle_auto_update(global_default);
                } else {
                    self.settings.auto_update_threads = !self.settings.auto_update_threads;
                    let _ = self.settings.save();
                }
            }
            AppCommand::NextPage => {
                return self.handle_board_message(BoardMessage::NextPage);
            }
            AppCommand::PrevPage => {
                return self.handle_board_message(BoardMessage::PrevPage);
            }
            AppCommand::OpenSearch => {
                self.is_search_open = true;
                return focus(Id::new(BOTTOM_SEARCH_INPUT_ID));
            }
            AppCommand::FindNext => {
                return self.navigate_search_match(true);
            }
            AppCommand::FindPrev => {
                return self.navigate_search_match(false);
            }
            AppCommand::RenameActiveTab => {
                if let Some(id) = self.tab_tree.active_tab_id
                    && let Some(node) = self.tab_tree.get_node(id) {
                        self.renaming_tab = Some(id);
                        self.renaming_title = node.title.clone();
                        self.context_menu_tab = None;
                        return focus(Id::new(TAB_RENAME_INPUT_ID));
                    }
            }
            AppCommand::FocusUrlInput => {
                self.sidebar_visible = true;
                return focus(Id::new(SIDEBAR_URL_INPUT_ID));
            }
            AppCommand::FocusFilterInput => {
                self.is_search_open = false;
                return focus(Id::new(crate::gui::components::toolbar::FILTER_POSTS_INPUT_ID));
            }
            AppCommand::OpenSettings => {
                return self.open_settings();
            }
            AppCommand::OpenArchive => {
                let current_board = self.tab_tree.get_active_tab().and_then(|t| match &t.kind {
                    TabKind::Board { board_code, .. }
                    | TabKind::Catalog { board_code, .. }
                    | TabKind::Thread { board_code, .. } => Some(board_code.clone()),
                    _ => None,
                });
                return self.update(Message::OpenArchive { board_code: current_board });
            }
            AppCommand::ArchiveCycleBoard => {
                if let Some(id) = active_id
                    && let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone())
                {
                    if let TabKind::Archive { board_code } = &tab_kind {
                        let current =
                            board_code.as_ref().map(|b| b.trim_start_matches('/').to_string());
                        let state = self.tab_states.entry(id).or_default();
                        state.toggle_archive_board_picker(current.as_deref());
                    } else {
                        let (nav, view_mode) = {
                            let state = self.tab_states.entry(id).or_default();
                            let nav = state.selected_post_body_scroll_target(
                                &tab_kind,
                                &self.compiled_filters,
                                false,
                            );
                            (nav, state.view_mode)
                        };
                        return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                    }
                }
            }
            AppCommand::ArchiveRescan => {
                if let Some(tab) = self.tab_tree.get_active_tab()
                    && matches!(tab.kind, TabKind::Archive { .. }) {
                        return self.handle_archive_message(crate::gui::components::archive_view::ArchiveMessage::RescanArchive);
                    }
            }
            AppCommand::ArchiveToggleFullMedia => {
                if let Some(tab) = self.tab_tree.get_active_tab()
                    && matches!(tab.kind, TabKind::Archive { .. }) {
                        return self.handle_archive_message(crate::gui::components::archive_view::ArchiveMessage::ToggleFullMediaOnly);
                    }
            }
            AppCommand::CloseOverlay => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if state.delete_confirm.is_some() {
                        state.delete_confirm = None;
                        return Task::none();
                    }
                    if state.archive_board_picker_open {
                        state.archive_board_picker_open = false;
                        return Task::none();
                    }
                }
                if self.settings_modal.is_open {
                    self.settings_modal.close();
                    return Task::none();
                }
                if let Some(target_id) = self.quick_reply_target_tab_id()
                    && self
                        .tab_states
                        .get(&target_id)
                        .map(|s| s.draft.is_open)
                        .unwrap_or(false)
                {
                    return self.handle_quick_reply_message(
                        crate::gui::components::quick_reply::QuickReplyMessage::Close,
                    );
                }
                if self.renaming_tab.is_some() {
                    self.renaming_tab = None;
                    self.renaming_title.clear();
                    return Task::none();
                }
                if self.context_menu_tab.is_some() {
                    self.context_menu_tab = None;
                    return Task::none();
                }
                if self.dragged_tab.is_some() {
                    self.dragged_tab = None;
                    self.drop_target = None;
                    return Task::none();
                }
                let was_search_open = self.is_search_open;
                self.is_search_open = false;
                if let Some(player) = &self.video_player {
                    let _ = player.stop();
                }
                if let Some(id) = active_id {
                    let focus_expanded_comment = self.tab_tree.get_active_tab().and_then(|tab| {
                        let state = self.tab_states.get(&id)?;
                        if state.expanded_comments.is_empty() {
                            return None;
                        }
                        state
                            .focused_post_with_context(&tab.kind, &self.compiled_filters)
                            .map(|(p, _, _)| p.no)
                            .filter(|no| state.expanded_comments.contains(no))
                            .or_else(|| state.expanded_comments.last().copied())
                    });
                    let state = self.tab_states.entry(id).or_default();
                    state.in_page_search_highlight = false;
                    state.screenshot_status = None;
                    if !was_search_open {
                        if !state.selected_posts.is_empty() {
                            state.clear_post_selection();
                            return Task::none();
                        }
                        state.expanded_media.clear();
                        state.expanded_comments.clear();
                        if let Some(no) = focus_expanded_comment {
                            state.pending_collapse_check_path = Some(vec![no]);
                        }
                        if state.view_mode != ThreadViewMode::All {
                            state.view_mode = ThreadViewMode::All;
                        }
                    }
                }
            }
            AppCommand::IncreaseFontSize => {
                let cur = self.settings.post_font_scale;
                self.settings.post_font_scale = ((cur + 0.1).min(2.5) * 10.0).round() / 10.0;
                let _ = self.settings.save();
            }
            AppCommand::DecreaseFontSize => {
                let cur = self.settings.post_font_scale;
                self.settings.post_font_scale = ((cur - 0.1).max(0.6) * 10.0).round() / 10.0;
                let _ = self.settings.save();
            }
            AppCommand::ResetFontSize => {
                self.settings.post_font_scale = 1.0;
                let _ = self.settings.save();
            }
            AppCommand::TogglePostNesting => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let state = self.tab_states.entry(id).or_default();
                    if matches!(tab_kind, TabKind::Board { .. } | TabKind::Archive { .. }) {
                        if let Some(post_no) = state
                            .toggle_focused_op_comment_expansion(&tab_kind, &self.compiled_filters)
                        {
                            state.ensure_comment_content_for_post_no(post_no);
                        }
                    } else if state.toggle_root_post_nesting(&tab_kind) {
                        state.ensure_comment_contents();
                    }
                }
            }
            AppCommand::NavigateNextNested => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let (nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let nav = state.navigate_nested(&tab_kind, true);
                        if let Some(&reply_no) = state.focused_nested_path.as_ref().and_then(|p| p.last()) {
                            state.ensure_comment_content_for_post_no(reply_no);
                        }
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                }
            }
            AppCommand::NavigatePrevNested => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let (nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let nav = state.navigate_nested(&tab_kind, false);
                        if let Some(&reply_no) = state.focused_nested_path.as_ref().and_then(|p| p.last()) {
                            state.ensure_comment_content_for_post_no(reply_no);
                        }
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                }
            }
            AppCommand::ToggleSubNesting => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let state = self.tab_states.entry(id).or_default();
                    if matches!(tab_kind, TabKind::Board { .. } | TabKind::Archive { .. }) {
                        if state.toggle_all_op_comment_expansion(&tab_kind, &self.compiled_filters) {
                            state.ensure_comment_contents();
                        }
                    } else if state.toggle_sub_post_nesting(&tab_kind) {
                        state.ensure_comment_contents();
                    }
                }
            }
            AppCommand::ScrollViewUp => {
                return self.scroll_active_view(-80.0);
            }
            AppCommand::ScrollViewDown => {
                return self.scroll_active_view(80.0);
            }
            AppCommand::ScrollViewPageUp => {
                let page_delta = if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    -(state.viewport_height * 0.85).max(200.0)
                } else {
                    -500.0
                };
                return self.scroll_active_view(page_delta);
            }
            AppCommand::ScrollViewPageDown => {
                let page_delta = if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    (state.viewport_height * 0.85).max(200.0)
                } else {
                    500.0
                };
                return self.scroll_active_view(page_delta);
            }
            AppCommand::CycleCatalogSort => {
                if let Some(id) = active_id
                    && let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone())
                {
                    match tab_kind {
                        TabKind::Catalog { .. } => {
                            let state = self.tab_states.entry(id).or_default();
                            let next_sort = match state.catalog_sort {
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
                            return self.update(Message::CatalogSortChanged(next_sort));
                        }
                        TabKind::Thread { .. } | TabKind::Container => {
                            let state = self.tab_states.entry(id).or_default();
                            state.toggle_focused_post_selection(&tab_kind, &self.compiled_filters);
                            state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
                        }
                        _ => {}
                    }
                }
            }
            AppCommand::JumpBackward => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let (nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let nav = state.jump_backward_in_tab(&tab_kind);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                }
            }
            AppCommand::JumpForward => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let (nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let nav = state.jump_forward_in_tab(&tab_kind);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                }
            }
            AppCommand::CopyPostText => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    let text_opt = self
                        .tab_tree
                        .get_active_tab()
                        .and_then(|tab| state.focused_text_for_copy(&tab.kind, &self.compiled_filters));

                    if let Some(text) = text_opt
                        && !text.is_empty()
                    {
                        self.last_clipboard_content = Some(iced::clipboard::Content::Text(text.clone()));
                        return iced::clipboard::write(text).discard();
                    }
                }
            }
            AppCommand::CopyPostMedia => {
                if let Some(id) = active_id {
                    let target = self.tab_tree.get_active_tab().and_then(|tab| {
                        let state = self.tab_states.entry(id).or_default();
                        state
                            .focused_post_with_context(&tab.kind, &self.compiled_filters)
                            .filter(|(p, _, _)| p.has_file())
                    });

                    if let Some((post, thread_no, board_code)) = target {
                        let storage_dir = self.settings.storage_directory.clone();
                        let store = crate::model::archive_store::ArchiveStore::new(&storage_dir);

                        if let Some(target_path) = store.get_existing_thread_media(&board_code, thread_no, &post) {
                            if let Ok(content) = crate::gui::app::tasks::load_media_clipboard_content(&target_path) {
                                self.last_clipboard_content = Some(content.clone());
                                return iced::clipboard::write(content).discard();
                            }
                        } else {
                            return Task::perform(
                                crate::gui::app::tasks::download_and_load_clipboard_media(
                                    storage_dir,
                                    board_code,
                                    thread_no,
                                    post,
                                ),
                                move |(post_no, result, clipboard_content)| Message::CopyMediaReady {
                                    tab_id: id,
                                    post_no,
                                    result,
                                    clipboard_content,
                                },
                            );
                        }
                    }
                }
            }
            AppCommand::QuoteSelectedPost => {
                if let Some(id) = active_id {
                    let target_post_no = self.tab_tree.get_active_tab().and_then(|tab| {
                        let state = self.tab_states.entry(id).or_default();
                        state
                            .focused_post_with_context(&tab.kind, &self.compiled_filters)
                            .map(|(p, _, _)| p.no)
                    });
                    if let Some(post_no) = target_post_no {
                        return self.handle_quick_reply_message(
                            crate::gui::components::quick_reply::QuickReplyMessage::QuotePost(
                                post_no,
                            ),
                        );
                    }
                }
            }
            AppCommand::ToggleQuickReply => {
                if let Some(target_id) = self.quick_reply_target_tab_id() {
                    let is_currently_open = self
                        .tab_states
                        .get(&target_id)
                        .map(|s| s.draft.is_open)
                        .unwrap_or(false);
                    if is_currently_open {
                        return self.handle_quick_reply_message(
                            crate::gui::components::quick_reply::QuickReplyMessage::Close,
                        );
                    } else {
                        return self.handle_quick_reply_message(
                            crate::gui::components::quick_reply::QuickReplyMessage::Open,
                        );
                    }
                }
            }
            AppCommand::LoadCaptcha => {
                if let Some(target_id) = self.quick_reply_target_tab_id()
                    && self
                        .tab_states
                        .get(&target_id)
                        .map(|s| s.draft.is_open)
                        .unwrap_or(false)
                {
                    return self.handle_quick_reply_message(
                        crate::gui::components::quick_reply::QuickReplyMessage::LoadCaptcha,
                    );
                }
            }
            AppCommand::SubmitPost => {
                if let Some(target_id) = self.quick_reply_target_tab_id()
                    && self
                        .tab_states
                        .get(&target_id)
                        .map(|s| s.draft.is_open)
                        .unwrap_or(false)
                {
                    return self.handle_quick_reply_message(
                        crate::gui::components::quick_reply::QuickReplyMessage::Submit,
                    );
                }
            }
            AppCommand::DeleteSelectedPost => {
                if let Some(id) = active_id {
                    let archive_target = self.tab_tree.get_active_tab().and_then(|tab| {
                        if matches!(tab.kind, TabKind::Archive { .. }) {
                            let state = self.tab_states.entry(id).or_default();
                            state
                                .archive_threads
                                .as_ref()
                                .and_then(|threads| threads.get(state.focused_idx))
                                .map(|r| (r.board.clone(), r.thread_no))
                        } else {
                            None
                        }
                    });
                    if let Some((board_code, thread_no)) = archive_target {
                        return self.handle_archive_message(
                            crate::gui::components::archive_view::ArchiveMessage::DeleteThread {
                                board_code,
                                thread_no,
                            },
                        );
                    }

                    let target = self.tab_tree.get_active_tab().and_then(|tab| {
                        let state = self.tab_states.entry(id).or_default();
                        state
                            .focused_post_with_context(&tab.kind, &self.compiled_filters)
                            .filter(|(p, _, _)| state.is_you_post(p.no))
                            .map(|(p, _, b)| (p.no, b, p.has_file()))
                    });
                    if let Some((post_no, board_code, has_file)) = target {
                        return self.handle_quick_reply_message(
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
                if let Some(id) = active_id {
                    let target_post_no = self.tab_tree.get_active_tab().and_then(|tab| {
                        let state = self.tab_states.entry(id).or_default();
                        state
                            .focused_post_with_context(&tab.kind, &self.compiled_filters)
                            .map(|(p, _, _)| p.no)
                    });
                    if let Some(post_no) = target_post_no {
                        self.toggle_post_you_on_tab(id, post_no);
                    }
                }
            }
            AppCommand::TogglePostPreview => {
                if let Some(target_id) = self.quick_reply_target_tab_id()
                    && self
                        .tab_states
                        .get(&target_id)
                        .map(|s| s.draft.is_open)
                        .unwrap_or(false)
                {
                    return self.handle_quick_reply_message(
                        crate::gui::components::quick_reply::QuickReplyMessage::TogglePreviewMode,
                    );
                }
            }
            AppCommand::ToggleCaptchaFocus => {
                if let Some(target_id) = self.quick_reply_target_tab_id()
                    && self
                        .tab_states
                        .get(&target_id)
                        .map(|s| s.draft.is_open)
                        .unwrap_or(false)
                {
                    return self.handle_quick_reply_message(
                        crate::gui::components::quick_reply::QuickReplyMessage::ToggleCaptchaFocus,
                    );
                }
            }
            AppCommand::NavigateNextYouReply => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let (nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let nav = state.jump_to_you_reply(&tab_kind, &self.compiled_filters, true);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                }
            }
            AppCommand::NavigatePrevYouReply => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let (nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let nav = state.jump_to_you_reply(&tab_kind, &self.compiled_filters, false);
                        (nav, state.view_mode)
                    };
                    return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                }
            }
            AppCommand::JumpToNewPosts => {
                if let Some(id) = active_id {
                    let tab_kind = match self.tab_tree.get_active_tab() {
                        Some(tab) => tab.kind.clone(),
                        None => return Task::none(),
                    };
                    let node_unread = self
                        .tab_tree
                        .get_node(id)
                        .map(|n| n.unread_count)
                        .unwrap_or(0);
                    let (nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        if state.unread_count == 0 && node_unread > 0 {
                            state.unread_count = node_unread;
                        }
                        let nav = state.jump_to_new_posts(&tab_kind, &self.compiled_filters);
                        (nav, state.view_mode)
                    };
                    self.sync_tab_unread_badges(id);
                    return self.scroll_to_nav_target(&tab_kind, view_mode, nav);
                }
            }
            AppCommand::TogglePostSelection => {
                if let Some(id) = active_id
                    && let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone())
                {
                    let state = self.tab_states.entry(id).or_default();
                    state.toggle_focused_post_selection(&tab_kind, &self.compiled_filters);
                    state.ensure_focused_visible(&tab_kind, &self.compiled_filters);
                }
            }
            AppCommand::ScreenshotSelectedPosts => {
                return self.trigger_active_screenshot(
                    crate::gui::app::state::ScreenshotScope::SelectedOrFocused,
                );
            }
            AppCommand::ScreenshotThread => {
                return self.trigger_active_screenshot(
                    crate::gui::app::state::ScreenshotScope::EntireThread,
                );
            }
        }
        Task::none()
    }
}
