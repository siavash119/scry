use iced::widget::operation::focus;
use iced::widget::operation::scrollable::{scroll_to, snap_to, AbsoluteOffset, RelativeOffset};
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::state::{is_post_visible, is_thread_visible};
use crate::gui::app::tasks::{download_thread_post_original, fetch_board};
use crate::gui::app::IcedApp;
use crate::gui::components::archive_view::{archive_thread_card_id, ARCHIVE_SCROLLABLE_ID};
use crate::gui::components::board_view::{thread_card_id, BoardMessage, BOARD_SCROLLABLE_ID};
use crate::gui::components::catalog_view::{catalog_thread_card_id, CATALOG_SCROLLABLE_ID};
use crate::gui::components::container_merged_view::{container_post_card_id, CONTAINER_SCROLLABLE_ID};
use crate::gui::components::search_bar::BOTTOM_SEARCH_INPUT_ID;
use crate::gui::components::sidebar::{SIDEBAR_URL_INPUT_ID, TAB_RENAME_INPUT_ID};
use crate::gui::components::thread_view::{post_card_id, post_path_card_id, ThreadMessage, ThreadViewMode, THREAD_SCROLLABLE_ID};
use crate::gui::operation::find_bounds;
use crate::model::api::post::QuoteTarget;
use crate::model::command::AppCommand;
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
                    let state = self.tab_states.entry(id).or_default();
                    if state.archive_board_picker_open {
                        let total = 1 + state.archive_boards.len();
                        state.archive_board_picker_idx = (state.archive_board_picker_idx + 1) % total;
                        return Task::none();
                    }
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { board_code, .. } => {
                                let filters = &self.compiled_filters;
                                if let Some(thread) = &state.thread_data
                                    && !thread.posts.is_empty() {
                                        let start_idx = if is_post_visible(&thread.posts[state.focused_idx.min(thread.posts.len() - 1)], board_code, state.view_mode, &state.search_filter, filters) {
                                            state.focused_idx + 1
                                        } else {
                                            state.focused_idx
                                        };
                                        let next_idx = (start_idx..thread.posts.len())
                                            .find(|&i| is_post_visible(&thread.posts[i], board_code, state.view_mode, &state.search_filter, filters));

                                        if let Some(idx) = next_idx {
                                            let post_no = thread.posts[idx].no;
                                            let total_posts = thread.posts.len();
                                            state.focused_idx = idx;
                                            state.focused_nested_path = None;
                                            state.ensure_comment_content_at(idx);
                                            let first_unread = total_posts.saturating_sub(state.unread_count);
                                            if idx >= first_unread {
                                                let remaining = total_posts.saturating_sub(idx + 1);
                                                state.unread_count = state.unread_count.min(remaining);
                                                if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                                                    node.unread_count = state.unread_count;
                                                }
                                            }
                                            let target_id = if state.view_mode == ThreadViewMode::Gallery {
                                                crate::gui::components::thread_view::gallery_post_card_id(post_no)
                                            } else {
                                                post_card_id(post_no)
                                            };
                                            return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                Message::PostBoundsResolved {
                                                    placement,
                                                    is_nav_down: true,
                                                    scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                                }
                                            });
                                        } else {
                                            state.unread_count = 0;
                                            if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                                                node.unread_count = 0;
                                            }
                                            return snap_to(Id::new(THREAD_SCROLLABLE_ID), RelativeOffset::END, iced::widget::operation::Animation::Instant);
                                        }
                                    }
                            }
                            TabKind::Board { board_code, .. } => {
                                let filters = &self.compiled_filters;
                                if let Some(index) = &state.board_data
                                    && !index.threads.is_empty() {
                                        let start_idx = if is_thread_visible(&index.threads[state.focused_idx.min(index.threads.len() - 1)], board_code, &state.search_filter, filters) {
                                            state.focused_idx + 1
                                        } else {
                                            state.focused_idx
                                        };
                                        let next_idx = (start_idx..index.threads.len())
                                            .find(|&i| is_thread_visible(&index.threads[i], board_code, &state.search_filter, filters));

                                        if let Some(idx) = next_idx {
                                            state.focused_idx = idx;
                                            if let Some(thread) = index.threads.get(idx)
                                                && let Some(op) = thread.op() {
                                                    let target_id = thread_card_id(op.no);
                                                    return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                        Message::PostBoundsResolved {
                                                            placement,
                                                            is_nav_down: true,
                                                            scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                                        }
                                                    });
                                                }
                                        } else {
                                            return snap_to(Id::new(BOARD_SCROLLABLE_ID), RelativeOffset::END, iced::widget::operation::Animation::Instant);
                                        }
                                    }
                            }
                            TabKind::Container
                                if !state.merged_posts.is_empty() => {
                                    let filters = &self.compiled_filters;
                                    let start_idx = if is_post_visible(&state.merged_posts[state.focused_idx.min(state.merged_posts.len() - 1)].post, &state.merged_posts[state.focused_idx.min(state.merged_posts.len() - 1)].board_code, state.view_mode, &state.search_filter, filters) {
                                        state.focused_idx + 1
                                    } else {
                                        state.focused_idx
                                    };
                                    let next_idx = (start_idx..state.merged_posts.len())
                                        .find(|&i| {
                                            let item = &state.merged_posts[i];
                                            is_post_visible(&item.post, &item.board_code, state.view_mode, &state.search_filter, filters)
                                        });

                                    if let Some(idx) = next_idx {
                                        state.focused_idx = idx;
                                        state.focused_nested_path = None;
                                        let post_no = state.merged_posts[idx].post.no;
                                        let target_id = if state.view_mode == ThreadViewMode::Gallery {
                                            crate::gui::components::container_merged_view::container_gallery_post_card_id(post_no)
                                        } else {
                                            container_post_card_id(post_no)
                                        };
                                        return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                            Message::PostBoundsResolved {
                                                placement,
                                                is_nav_down: true,
                                                scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                                            }
                                        });
                                    } else {
                                        return snap_to(Id::new(CONTAINER_SCROLLABLE_ID), RelativeOffset::END, iced::widget::operation::Animation::Instant);
                                    }
                                }
                            TabKind::Catalog { board_code, .. } => {
                                let target_info = {
                                    let visible = state.visible_catalog_threads(board_code, &self.compiled_filters);
                                    if visible.is_empty() {
                                        None
                                    } else {
                                        let next_idx = (state.focused_idx + 1).min(visible.len() - 1);
                                        if next_idx != state.focused_idx {
                                            Some((next_idx, visible[next_idx].no))
                                        } else {
                                            None
                                        }
                                    }
                                };
                                if let Some((next_idx, thread_no)) = target_info {
                                    state.focused_idx = next_idx;
                                    state.ensure_comment_content_for_post_no(thread_no);
                                    let target_id = catalog_thread_card_id(thread_no);
                                    return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                        Message::PostBoundsResolved {
                                            placement,
                                            is_nav_down: true,
                                            scroller_id: Id::new(CATALOG_SCROLLABLE_ID),
                                        }
                                    });
                                } else {
                                    return snap_to(Id::new(CATALOG_SCROLLABLE_ID), RelativeOffset::END, iced::widget::operation::Animation::Instant);
                                }
                            }
                            TabKind::Archive { .. } => {
                                if let Some(threads) = &state.archive_threads {
                                    let next = (state.focused_idx + 1..threads.len()).find(|&i| {
                                        let r = &threads[i];
                                        let no_str = r.thread_no.to_string();
                                        crate::gui::app::state::matches_filter(&state.search_filter, &[
                                            &r.board,
                                            &no_str,
                                            r.subject.as_deref().unwrap_or_default(),
                                            r.comment.as_deref().unwrap_or_default(),
                                            r.author.as_deref().unwrap_or_default(),
                                        ])
                                    });
                                    if let Some(next_idx) = next {
                                        state.focused_idx = next_idx;
                                        let target_id = archive_thread_card_id(threads[next_idx].thread_no);
                                        return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                            Message::PostBoundsResolved {
                                                placement,
                                                is_nav_down: true,
                                                scroller_id: Id::new(ARCHIVE_SCROLLABLE_ID),
                                            }
                                        });
                                    } else {
                                        return snap_to(Id::new(ARCHIVE_SCROLLABLE_ID), RelativeOffset::END, iced::widget::operation::Animation::Instant);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::NavigatePrev => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if state.archive_board_picker_open {
                        let total = 1 + state.archive_boards.len();
                        state.archive_board_picker_idx = state.archive_board_picker_idx.checked_sub(1).unwrap_or(total.saturating_sub(1));
                        return Task::none();
                    }
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { board_code, .. } => {
                                let filters = &self.compiled_filters;
                                if let Some(thread) = &state.thread_data
                                    && !thread.posts.is_empty() && state.focused_idx > 0 {
                                        let prev_idx = (0..state.focused_idx)
                                            .rfind(|&i| is_post_visible(&thread.posts[i], board_code, state.view_mode, &state.search_filter, filters));

                                        if let Some(idx) = prev_idx {
                                            let post_no = thread.posts[idx].no;
                                            state.focused_idx = idx;
                                            state.focused_nested_path = None;
                                            state.ensure_comment_content_at(idx);
                                            let target_id = if state.view_mode == ThreadViewMode::Gallery {
                                                crate::gui::components::thread_view::gallery_post_card_id(post_no)
                                            } else {
                                                post_card_id(post_no)
                                            };
                                            return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                Message::PostBoundsResolved {
                                                    placement,
                                                    is_nav_down: false,
                                                    scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                                }
                                            });
                                        } else {
                                            state.scroll_y = 0.0;
                                            return scroll_to(Id::new(THREAD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                                        }
                                    } else {
                                        state.scroll_y = 0.0;
                                        return scroll_to(Id::new(THREAD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                                    }
                            }
                            TabKind::Board { board_code, .. } => {
                                let filters = &self.compiled_filters;
                                if let Some(index) = &state.board_data
                                    && !index.threads.is_empty() && state.focused_idx > 0 {
                                        let prev_idx = (0..state.focused_idx)
                                            .rfind(|&i| is_thread_visible(&index.threads[i], board_code, &state.search_filter, filters));

                                        if let Some(idx) = prev_idx {
                                            state.focused_idx = idx;
                                            if let Some(thread) = index.threads.get(idx)
                                                && let Some(op) = thread.op() {
                                                    let target_id = thread_card_id(op.no);
                                                    return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                        Message::PostBoundsResolved {
                                                            placement,
                                                            is_nav_down: false,
                                                            scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                                        }
                                                    });
                                                }
                                        } else {
                                            state.scroll_y = 0.0;
                                            return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                                        }
                                    } else {
                                        state.scroll_y = 0.0;
                                        return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                                    }
                            }
                            TabKind::Container => {
                                let filters = &self.compiled_filters;
                                if !state.merged_posts.is_empty() && state.focused_idx > 0 {
                                    let prev_idx = (0..state.focused_idx)
                                        .rfind(|&i| {
                                            let item = &state.merged_posts[i];
                                            is_post_visible(&item.post, &item.board_code, state.view_mode, &state.search_filter, filters)
                                        });

                                    if let Some(idx) = prev_idx {
                                        state.focused_idx = idx;
                                        state.focused_nested_path = None;
                                        let post_no = state.merged_posts[idx].post.no;
                                        let target_id = if state.view_mode == ThreadViewMode::Gallery {
                                            crate::gui::components::container_merged_view::container_gallery_post_card_id(post_no)
                                        } else {
                                            container_post_card_id(post_no)
                                        };
                                        return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                            Message::PostBoundsResolved {
                                                placement,
                                                is_nav_down: false,
                                                scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                                            }
                                        });
                                    } else {
                                        state.scroll_y = 0.0;
                                        return scroll_to(Id::new(CONTAINER_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                                    }
                                } else {
                                    state.scroll_y = 0.0;
                                    return scroll_to(Id::new(CONTAINER_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                                }
                            }
                            TabKind::Catalog { board_code, .. } => {
                                let target_info = {
                                    let visible = state.visible_catalog_threads(board_code, &self.compiled_filters);
                                    if !visible.is_empty() && state.focused_idx > 0 {
                                        let prev_idx = state.focused_idx - 1;
                                        Some((prev_idx, visible[prev_idx].no))
                                    } else {
                                        None
                                    }
                                };
                                if let Some((prev_idx, thread_no)) = target_info {
                                    state.focused_idx = prev_idx;
                                    state.ensure_comment_content_for_post_no(thread_no);
                                    let target_id = catalog_thread_card_id(thread_no);
                                    return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                        Message::PostBoundsResolved {
                                            placement,
                                            is_nav_down: false,
                                            scroller_id: Id::new(CATALOG_SCROLLABLE_ID),
                                        }
                                    });
                                } else {
                                    state.scroll_y = 0.0;
                                    return scroll_to(Id::new(CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                                }
                            }
                            TabKind::Archive { .. } => {
                                if let Some(threads) = &state.archive_threads {
                                    let prev = (0..state.focused_idx).rfind(|&i| {
                                        let r = &threads[i];
                                        let no_str = r.thread_no.to_string();
                                        crate::gui::app::state::matches_filter(&state.search_filter, &[
                                            &r.board,
                                            &no_str,
                                            r.subject.as_deref().unwrap_or_default(),
                                            r.comment.as_deref().unwrap_or_default(),
                                            r.author.as_deref().unwrap_or_default(),
                                        ])
                                    });
                                    if let Some(prev_idx) = prev {
                                        state.focused_idx = prev_idx;
                                        let target_id = archive_thread_card_id(threads[prev_idx].thread_no);
                                        return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                            Message::PostBoundsResolved {
                                                placement,
                                                is_nav_down: false,
                                                scroller_id: Id::new(ARCHIVE_SCROLLABLE_ID),
                                            }
                                        });
                                    } else {
                                        state.scroll_y = 0.0;
                                        return scroll_to(Id::new(ARCHIVE_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::NavigateTop => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.scroll_y = 0.0;
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { board_code, .. } => {
                                let filters = &self.compiled_filters;
                                if let Some(thread) = &state.thread_data
                                    && let Some(first_idx) = (0..thread.posts.len()).find(|&i| is_post_visible(&thread.posts[i], board_code, state.view_mode, &state.search_filter, filters)) {
                                        state.focused_idx = first_idx;
                                    }
                                return scroll_to(Id::new(THREAD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                            }
                            TabKind::Board { board_code, .. } => {
                                let filters = &self.compiled_filters;
                                if let Some(index) = &state.board_data
                                    && let Some(first_idx) = (0..index.threads.len()).find(|&i| is_thread_visible(&index.threads[i], board_code, &state.search_filter, filters)) {
                                        state.focused_idx = first_idx;
                                    }
                                return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                            }
                            TabKind::Container => {
                                state.focused_idx = 0;
                                return scroll_to(Id::new(CONTAINER_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                            }
                            TabKind::Catalog { .. } => {
                                state.focused_idx = 0;
                                return scroll_to(Id::new(CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                            }
                            TabKind::Archive { .. } => {
                                state.focused_idx = 0;
                                return scroll_to(Id::new(ARCHIVE_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::NavigateBottom => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { board_code, .. } => {
                                let filters = &self.compiled_filters;
                                if let Some(thread) = &state.thread_data {
                                    if let Some(last_idx) = (0..thread.posts.len()).rfind(|&i| is_post_visible(&thread.posts[i], board_code, state.view_mode, &state.search_filter, filters)) {
                                        state.focused_idx = last_idx;
                                    }
                                    state.unread_count = 0;
                                    if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                                        node.unread_count = 0;
                                    }
                                    return snap_to(
                                        Id::new(THREAD_SCROLLABLE_ID),
                                        RelativeOffset::END, iced::widget::operation::Animation::Instant);
                                }
                            }
                            TabKind::Board { board_code, .. } => {
                                let filters = &self.compiled_filters;
                                if let Some(index) = &state.board_data {
                                    if let Some(last_idx) = (0..index.threads.len()).rfind(|&i| is_thread_visible(&index.threads[i], board_code, &state.search_filter, filters)) {
                                        state.focused_idx = last_idx;
                                    }
                                    return snap_to(
                                        Id::new(BOARD_SCROLLABLE_ID),
                                        RelativeOffset::END, iced::widget::operation::Animation::Instant);
                                }
                            }
                            TabKind::Container => {
                                if !state.merged_posts.is_empty() {
                                    state.focused_idx = state.merged_posts.len().saturating_sub(1);
                                }
                                return snap_to(
                                    Id::new(CONTAINER_SCROLLABLE_ID),
                                    RelativeOffset::END, iced::widget::operation::Animation::Instant);
                            }
                            TabKind::Catalog { board_code, .. } => {
                                let visible = state.visible_catalog_threads(board_code, &self.compiled_filters);
                                if !visible.is_empty() {
                                    state.focused_idx = visible.len() - 1;
                                }
                                return snap_to(
                                    Id::new(CATALOG_SCROLLABLE_ID),
                                    RelativeOffset::END, iced::widget::operation::Animation::Instant);
                            }
                            TabKind::Archive { .. } => {
                                if let Some(threads) = &state.archive_threads && !threads.is_empty() {
                                    state.focused_idx = threads.len() - 1;
                                }
                                return snap_to(
                                    Id::new(ARCHIVE_SCROLLABLE_ID),
                                    RelativeOffset::END, iced::widget::operation::Animation::Instant);
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::ScrollSelectedToTop => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { board_code, .. } => {
                                let filters = &self.compiled_filters;
                                if let Some(thread) = &state.thread_data
                                    && let Some(post) = thread.posts.get(state.focused_idx).filter(|p| is_post_visible(p, board_code, state.view_mode, &state.search_filter, filters)).or_else(|| thread.posts.iter().find(|p| is_post_visible(p, board_code, state.view_mode, &state.search_filter, filters))) {
                                        let target_id = post_card_id(post.no);
                                        return iced::advanced::widget::operate(find_bounds(target_id))
                                            .map(|placement| Message::ScrollSelectedToTopResolved {
                                                placement,
                                                scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                            });
                                    }
                            }
                            TabKind::Board { board_code, .. } => {
                                let filters = &self.compiled_filters;
                                if let Some(index) = &state.board_data
                                    && let Some(thread) = index.threads.get(state.focused_idx).filter(|t| is_thread_visible(t, board_code, &state.search_filter, filters)).or_else(|| index.threads.iter().find(|t| is_thread_visible(t, board_code, &state.search_filter, filters)))
                                        && let Some(op) = thread.op() {
                                            let target_id = thread_card_id(op.no);
                                            return iced::advanced::widget::operate(find_bounds(target_id))
                                                .map(|placement| Message::ScrollSelectedToTopResolved {
                                                    placement,
                                                    scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                                });
                                        }
                            }
                            TabKind::Container => {
                                let filters = &self.compiled_filters;
                                if let Some(item) = state.merged_posts.get(state.focused_idx).filter(|i| is_post_visible(&i.post, &i.board_code, state.view_mode, &state.search_filter, filters)).or_else(|| state.merged_posts.iter().find(|i| is_post_visible(&i.post, &i.board_code, state.view_mode, &state.search_filter, filters))) {
                                    let target_id = if state.view_mode == ThreadViewMode::Gallery {
                                        crate::gui::components::container_merged_view::container_gallery_post_card_id(item.post.no)
                                    } else {
                                        container_post_card_id(item.post.no)
                                    };
                                    return iced::advanced::widget::operate(find_bounds(target_id))
                                        .map(|placement| Message::ScrollSelectedToTopResolved {
                                            placement,
                                            scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                                        });
                                }
                            }
                            TabKind::Catalog { board_code, .. } => {
                                let visible = state.visible_catalog_threads(board_code, &self.compiled_filters);
                                if let Some(thread) = visible.get(state.focused_idx).or_else(|| visible.first()) {
                                    let target_id = catalog_thread_card_id(thread.no);
                                    return iced::advanced::widget::operate(find_bounds(target_id))
                                        .map(|placement| Message::ScrollSelectedToTopResolved {
                                            placement,
                                            scroller_id: Id::new(CATALOG_SCROLLABLE_ID),
                                        });
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::ScrollSelectedToBottom => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { board_code, .. } => {
                                let filters = &self.compiled_filters;
                                if let Some(thread) = &state.thread_data
                                    && let Some(post) = thread.posts.get(state.focused_idx).filter(|p| is_post_visible(p, board_code, state.view_mode, &state.search_filter, filters)).or_else(|| thread.posts.iter().rfind(|p| is_post_visible(p, board_code, state.view_mode, &state.search_filter, filters))) {
                                        let target_id = post_card_id(post.no);
                                        return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                            Message::ScrollSelectedToBottomResolved {
                                                placement,
                                                scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                            }
                                        });
                                    }
                            }
                            TabKind::Board { board_code, .. } => {
                                let filters = &self.compiled_filters;
                                if let Some(index) = &state.board_data
                                    && let Some(thread) = index.threads.get(state.focused_idx).filter(|t| is_thread_visible(t, board_code, &state.search_filter, filters)).or_else(|| index.threads.iter().rfind(|t| is_thread_visible(t, board_code, &state.search_filter, filters)))
                                        && let Some(op) = thread.op() {
                                            let target_id = thread_card_id(op.no);
                                            return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                                Message::ScrollSelectedToBottomResolved {
                                                    placement,
                                                    scroller_id: Id::new(BOARD_SCROLLABLE_ID),
                                                }
                                            });
                                        }
                            }
                            TabKind::Container => {
                                let filters = &self.compiled_filters;
                                if let Some(item) = state.merged_posts.get(state.focused_idx).filter(|i| is_post_visible(&i.post, &i.board_code, state.view_mode, &state.search_filter, filters)).or_else(|| state.merged_posts.iter().rfind(|i| is_post_visible(&i.post, &i.board_code, state.view_mode, &state.search_filter, filters))) {
                                    let target_id = if state.view_mode == ThreadViewMode::Gallery {
                                        crate::gui::components::container_merged_view::container_gallery_post_card_id(item.post.no)
                                    } else {
                                        container_post_card_id(item.post.no)
                                    };
                                    return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                        Message::ScrollSelectedToBottomResolved {
                                            placement,
                                            scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                                        }
                                    });
                                }
                            }
                            TabKind::Catalog { board_code, .. } => {
                                let visible = state.visible_catalog_threads(board_code, &self.compiled_filters);
                                if let Some(thread) = visible.get(state.focused_idx).or_else(|| visible.last()) {
                                    let target_id = catalog_thread_card_id(thread.no);
                                    return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                        Message::ScrollSelectedToBottomResolved {
                                            placement,
                                            scroller_id: Id::new(CATALOG_SCROLLABLE_ID),
                                        }
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::OpenSelected => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if state.archive_board_picker_open {
                        let mut options = vec!["All Boards".to_string()];
                        for b in &state.archive_boards {
                            options.push(b.trim_start_matches('/').to_string());
                        }
                        if let Some(choice) = options.get(state.archive_board_picker_idx).cloned() {
                            return self.handle_archive_message(crate::gui::components::archive_view::ArchiveMessage::BoardSelected(choice));
                        }
                    }
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Board { board_code, .. } => {
                                if let Some(index) = &state.board_data
                                    && let Some(thread) = index.threads.get(state.focused_idx)
                                        && let Some(op) = thread.op() {
                                            let thread_no = op.no;
                                            let title = format!("/{}/ - {}", board_code, op.tab_title(36));
                                            let b_code = board_code.clone();
                                            return self.update(Message::Board(BoardMessage::OpenThread {
                                                board_code: b_code,
                                                thread_no,
                                                title,
                                            }));
                                        }
                            }
                            TabKind::Container => {
                                if let Some(ref path) = state.focused_nested_path.clone() {
                                    let target_no = *path.last().unwrap();
                                    if let Some(item) = state.merged_posts.iter().find(|i| i.post.no == target_no)
                                        && item.post.has_file() {
                                            if state.expanded_media.contains(path) {
                                                state.expanded_media.retain(|p| p != path);
                                                state.pending_media_check_path = Some(path.clone());
                                                return Task::none();
                                            } else {
                                                state.expanded_media.push(path.clone());
                                                state.pending_media_check_path = Some(path.clone());
                                                let s_dir = self.settings.storage_directory.clone();
                                                let b_code = item.board_code.clone();
                                                let t_no = item.thread_no;
                                                let post_cloned = item.post.clone();
                                                return Task::perform(
                                                    download_thread_post_original(s_dir, b_code, t_no, post_cloned),
                                                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                        tab_id: id,
                                                        post_no: p_no,
                                                        result,
                                                    },
                                                );
                                            }
                                        }
                                    return Task::none();
                                }
                                if state.view_mode == ThreadViewMode::Gallery {
                                    if let Some(item) = state.merged_posts.get(state.focused_idx)
                                        && item.post.has_file() {
                                            let p_no = item.post.no;
                                            return self.update(Message::Container(crate::gui::components::container_merged_view::ContainerMessage::OpenPostExternal(p_no)));
                                        }
                                } else {
                                    let filters = &self.compiled_filters;
                                    let target = state.merged_posts.get(state.focused_idx)
                                        .filter(|item| is_post_visible(&item.post, &item.board_code, state.view_mode, &state.search_filter, filters))
                                        .or_else(|| state.merged_posts.iter().find(|item| is_post_visible(&item.post, &item.board_code, state.view_mode, &state.search_filter, filters)))
                                        .map(|item| (item.post.clone(), item.thread_no, item.board_code.clone()));
                                    if let Some((p, t_no, b_code)) = target {
                                        return self.toggle_media_for_post(id, p, t_no, b_code);
                                    }
                                }
                            }
                            TabKind::Thread { board_code, thread_no, .. } => {
                                if let Some(ref path) = state.focused_nested_path.clone() {
                                    let target_no = *path.last().unwrap();
                                    if let Some(thread) = &state.thread_data
                                        && let Some(post) = thread.find_post(target_no)
                                        && post.has_file() {
                                            if state.expanded_media.contains(path) {
                                                state.expanded_media.retain(|p| p != path);
                                                state.pending_media_check_path = Some(path.clone());
                                                return Task::none();
                                            } else {
                                                state.expanded_media.push(path.clone());
                                                state.pending_media_check_path = Some(path.clone());
                                                let s_dir = self.settings.storage_directory.clone();
                                                let b_code = board_code.clone();
                                                let t_no = *thread_no;
                                                let post_cloned = post.clone();
                                                return Task::perform(
                                                    download_thread_post_original(s_dir, b_code, t_no, post_cloned),
                                                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                        tab_id: id,
                                                        post_no: p_no,
                                                        result,
                                                    },
                                                );
                                            }
                                        }
                                    return Task::none();
                                }
                                if state.view_mode == ThreadViewMode::Gallery {
                                    if let Some(thread) = &state.thread_data
                                        && let Some(post) = thread.posts.get(state.focused_idx)
                                        && post.has_file() {
                                            let p_no = post.no;
                                            return self.update(Message::Thread(crate::gui::components::thread_view::ThreadMessage::OpenMediaExternal(p_no)));
                                        }
                                } else {
                                    let filters = &self.compiled_filters;
                                    let target = state.thread_data.as_ref()
                                        .and_then(|t| t.posts.get(state.focused_idx))
                                        .filter(|p| is_post_visible(p, board_code, state.view_mode, &state.search_filter, filters))
                                        .map(|p| (p.clone(), *thread_no, board_code.clone()));
                                    if let Some((p, t_no, b_code)) = target {
                                        return self.toggle_media_for_post(id, p, t_no, b_code);
                                    }
                                }
                            }
                            TabKind::Catalog { board_code, .. } => {
                                let visible = state.visible_catalog_threads(board_code, &self.compiled_filters);
                                if let Some(thread) = visible.get(state.focused_idx) {
                                    let thread_no = thread.no;
                                    let b_code = board_code.clone();
                                    let title = format!("/{}/ - {}", board_code, thread.display_title());
                                    return self.open_child_thread_tab(b_code, thread_no, title);
                                }
                            }
                            TabKind::Archive { .. } => {
                                if let Some(threads) = &state.archive_threads
                                    && let Some(record) = threads.get(state.focused_idx) {
                                        let b_code = record.board.clone();
                                        let t_no = record.thread_no;
                                        let title = format!("/{}/ - {}", b_code, record.subject.as_deref().or(record.comment.as_deref()).unwrap_or("Thread"));
                                        return self.open_child_thread_tab(b_code, t_no, title);
                                    }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::OpenThreadBackground => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Catalog { board_code, .. } => {
                                let visible = state.visible_catalog_threads(board_code, &self.compiled_filters);
                                if let Some(thread) = visible.get(state.focused_idx) {
                                    let thread_no = thread.no;
                                    let b_code = board_code.clone();
                                    let title = format!("/{}/ - {}", board_code, thread.display_title());
                                    return self.open_child_thread_tab_in_background(b_code, thread_no, title);
                                }
                            }
                            TabKind::Board { board_code, .. } => {
                                if let Some(index) = &state.board_data
                                    && let Some(thread) = index.threads.get(state.focused_idx)
                                        && let Some(op) = thread.op() {
                                            let thread_no = op.no;
                                            let b_code = board_code.clone();
                                            let title = format!("/{}/ - {}", board_code, op.tab_title(36));
                                            return self.open_child_thread_tab_in_background(b_code, thread_no, title);
                                        }
                            }
                            TabKind::Archive { .. } => {
                                if let Some(threads) = &state.archive_threads
                                    && let Some(record) = threads.get(state.focused_idx) {
                                        let b_code = record.board.clone();
                                        let t_no = record.thread_no;
                                        let title = format!("/{}/ - {}", b_code, record.subject.as_deref().or(record.comment.as_deref()).unwrap_or("Thread"));
                                        return self.open_child_thread_tab_in_background(b_code, t_no, title);
                                    }
                            }
                            _ => {}
                        }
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
                                return self.update(Message::Thread(crate::gui::components::thread_view::ThreadMessage::SelectPostAndSwitchView {
                                    post_no: p_no,
                                    mode: ThreadViewMode::All,
                                }));
                            }
                    let storage_dir = self.settings.storage_directory.clone();
                    if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Thread { board_code, thread_no, .. } = &tab.kind
                            && let Some(thread) = &state.thread_data
                                && let Some(post) = thread.posts.get(state.focused_idx)
                                    && post.has_file()
                                    && is_post_visible(post, board_code, state.view_mode, &state.search_filter, &self.compiled_filters) {
                                        let clean_board = board_code.trim_matches('/').to_lowercase();
                                        let tim = post.tim.unwrap_or(post.no);
                                        let ext = post.ext.as_deref().unwrap_or(".jpg");
                                        let clean_ext = if ext.starts_with('.') { ext.to_string() } else { format!(".{}", ext) };
                                        let filename = format!("{}{}", tim, clean_ext);
                                        let target = crate::model::api::client::find_thread_archive_dir(&storage_dir, &clean_board, *thread_no)
                                            .unwrap_or_else(|| crate::model::api::client::thread_archive_dir(&storage_dir, &clean_board, post.time, *thread_no))
                                            .join(&filename);
                                        if target.exists() && crate::model::api::client::is_real_media_file(&target) {
                                            let _ = crate::gui::video::open_native_player(&target.to_string_lossy());
                                        } else {
                                            let b_code = board_code.clone();
                                            let t_no = *thread_no;
                                            let post_cloned = post.clone();
                                            return Task::perform(
                                                download_thread_post_original(storage_dir, b_code, t_no, post_cloned),
                                                move |(p_no, result)| {
                                                    if let Ok(p) = &result {
                                                        let _ = crate::gui::video::open_native_player(&p.to_string_lossy());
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
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Container => return self.update(Message::Container(crate::gui::components::container_merged_view::ContainerMessage::ViewModeChanged(new_mode))),
                            _ => return self.update(Message::Thread(ThreadMessage::ViewModeChanged(new_mode))),
                        }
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
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Container => return self.update(Message::Container(crate::gui::components::container_merged_view::ContainerMessage::ViewModeChanged(new_mode))),
                            _ => return self.update(Message::Thread(ThreadMessage::ViewModeChanged(new_mode))),
                        }
                    }
                }
            }
            AppCommand::ToggleInlineExpand => {
                if let Some(id) = active_id {
                    let target = if let Some(tab) = self.tab_tree.get_active_tab() {
                        let filters = &self.compiled_filters;
                        let state = self.tab_states.entry(id).or_default();
                        if let TabKind::Thread { board_code, thread_no, .. } = &tab.kind {
                            state.thread_data.as_ref()
                                .and_then(|t| t.posts.get(state.focused_idx).filter(|p| is_post_visible(p, board_code, state.view_mode, &state.search_filter, filters)).or_else(|| t.posts.iter().find(|p| is_post_visible(p, board_code, state.view_mode, &state.search_filter, filters))))
                                .map(|p| (p.clone(), *thread_no, board_code.clone()))
                        } else if let TabKind::Container = &tab.kind {
                            state.merged_posts.get(state.focused_idx)
                                .filter(|item| is_post_visible(&item.post, &item.board_code, state.view_mode, &state.search_filter, filters))
                                .map(|item| (item.post.clone(), item.thread_no, item.board_code.clone()))
                        } else if let TabKind::Board { board_code, .. } = &tab.kind {
                            state.board_data.as_ref()
                                .and_then(|index| index.threads.get(state.focused_idx))
                                .filter(|thread| is_thread_visible(thread, board_code, &state.search_filter, filters))
                                .and_then(|thread| thread.op())
                                .map(|op| (op.clone(), op.no, board_code.clone()))
                        } else if let TabKind::Archive { .. } = &tab.kind {
                            state.archive_threads.as_ref()
                                .and_then(|threads| threads.get(state.focused_idx))
                                .map(|record| (record.to_op_post(), record.thread_no, record.board.clone()))
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    if let Some((post, thread_no, board_code)) = target {
                        return self.toggle_media_for_post(id, post, thread_no, board_code);
                    }
                }
            }
            AppCommand::ToggleAllInlineExpand => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    let storage_dir = self.settings.storage_directory.clone();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { board_code, thread_no, .. } => {
                                let b_code = board_code.clone();
                                let t_no = *thread_no;
                                if let Some(t) = &state.thread_data {
                                    let all_images: Vec<u64> = t.posts.iter().filter(|p| p.has_file() && !p.is_video()).map(|p| p.no).collect();
                                    let all_already_expanded = !all_images.is_empty() && all_images.iter().all(|no| state.expanded_media.contains(&vec![*no]));
                                    let focused_post_no = t.posts.get(state.focused_idx).or_else(|| t.posts.first()).map(|p| p.no);

                                    if all_already_expanded {
                                        state.expanded_media.clear();
                                        if let Some(p_no) = focused_post_no {
                                            state.pending_media_check_path = Some(vec![p_no]);
                                        }
                                        return Task::none();
                                    } else {
                                        let mut to_expand = Vec::new();
                                        let mut tasks = Vec::new();

                                        for p in &t.posts {
                                            if p.has_file() {
                                                if !p.is_video() {
                                                    to_expand.push(vec![p.no]);
                                                }
                                                let s_dir = storage_dir.clone();
                                                let b_code_cloned = b_code.clone();
                                                let post_cloned = p.clone();
                                                tasks.push(Task::perform(
                                                    download_thread_post_original(s_dir, b_code_cloned, t_no, post_cloned),
                                                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                        tab_id: id,
                                                        post_no: p_no,
                                                        result,
                                                    },
                                                ));
                                            }
                                        }

                                        state.expanded_media = to_expand;

                                        if let Some(p_no) = focused_post_no {
                                            state.pending_media_check_path = Some(vec![p_no]);
                                        }

                                        if !tasks.is_empty() {
                                            return Task::batch(tasks);
                                        }
                                    }
                                }
                            }
                            TabKind::Container => {
                                let all_images: Vec<u64> = state.merged_posts.iter().filter(|i| i.post.has_file() && !i.post.is_video()).map(|i| i.post.no).collect();
                                let all_already_expanded = !all_images.is_empty() && all_images.iter().all(|no| state.expanded_media.contains(&vec![*no]));

                                if all_already_expanded {
                                    state.expanded_media.clear();
                                } else {
                                    let mut to_expand = Vec::new();
                                    let mut tasks = Vec::new();

                                    for item in &state.merged_posts {
                                        if item.post.has_file() && !item.post.is_video() {
                                            to_expand.push(vec![item.post.no]);
                                            let s_dir = storage_dir.clone();
                                            let b_code = item.board_code.clone();
                                            let t_no = item.thread_no;
                                            let post_cloned = item.post.clone();
                                            tasks.push(Task::perform(
                                                download_thread_post_original(s_dir, b_code, t_no, post_cloned),
                                                move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                    tab_id: id,
                                                    post_no: p_no,
                                                    result,
                                                },
                                            ));
                                        }
                                    }

                                    state.expanded_media = to_expand;

                                    if !tasks.is_empty() {
                                        return Task::batch(tasks);
                                    }
                                }
                            }
                            TabKind::Archive { .. } => {
                                if let Some(threads) = &state.archive_threads {
                                    let all_images: Vec<u64> = threads
                                        .iter()
                                        .filter(|r| {
                                            r.op_media_tim.is_some()
                                                && r.op_media_ext
                                                    .as_deref()
                                                    .map(|e| !e.eq_ignore_ascii_case(".webm") && !e.eq_ignore_ascii_case(".mp4"))
                                                    .unwrap_or(false)
                                        })
                                        .map(|r| r.thread_no)
                                        .collect();
                                    let all_already_expanded = !all_images.is_empty()
                                        && all_images.iter().all(|no| state.expanded_media.contains(&vec![*no]));

                                    if all_already_expanded {
                                        state.expanded_media.clear();
                                    } else {
                                        let mut to_expand = Vec::new();
                                        let mut tasks = Vec::new();
                                        for record in threads {
                                            let post = record.to_op_post();
                                            if post.has_file() && !post.is_video() {
                                                to_expand.push(vec![post.no]);
                                                let s_dir = storage_dir.clone();
                                                let b_code = record.board.clone();
                                                let t_no = record.thread_no;
                                                tasks.push(Task::perform(
                                                    download_thread_post_original(s_dir, b_code, t_no, post),
                                                    move |(p_no, result)| Message::OriginalMediaDownloaded {
                                                        tab_id: id,
                                                        post_no: p_no,
                                                        result,
                                                    },
                                                ));
                                            }
                                        }
                                        state.expanded_media = to_expand;
                                        if !tasks.is_empty() {
                                            return Task::batch(tasks);
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::ExpandImage => {
                return self.update(Message::CommandTriggered(AppCommand::ToggleInlineExpand));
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
            AppCommand::ToggleAutoUpdate => {
                self.settings.auto_update_threads = !self.settings.auto_update_threads;
                let _ = self.settings.save();
            }
            AppCommand::NextPage => {
                if let Some(active_id) = active_id
                    && let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Board { board_code, page, site } = &tab.kind {
                            let next_page = *page + 1;
                            let b = board_code.clone();
                            let s = site.clone();
                            self.tab_tree.rename_tab(active_id, format!("/{}/ - Page {}", b, next_page));
                            if let Some(node) = self.tab_tree.get_node_mut(active_id) {
                                node.kind = TabKind::Board {
                                    board_code: b.clone(),
                                    page: next_page,
                                    site: s,
                                };
                            }
                            {
                                let state = self.tab_states.entry(active_id).or_default();
                                state.scroll_y = 0.0;
                                self.ensure_focused_item_visible(active_id);
                            }
                            self.is_refreshing = true;
                            if let Some(t_id) = self.tab_tree.active_tab_id {
                                let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                                let fetch_task = fetch_board(t_id, &b, next_page, self.settings.storage_directory.clone());
                                return Task::batch(vec![scroll_task, fetch_task]);
                            }
                        }
            }
            AppCommand::PrevPage => {
                if let Some(active_id) = active_id
                    && let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Board { board_code, page, site } = &tab.kind
                            && *page > 1 {
                                let prev_page = *page - 1;
                                let b = board_code.clone();
                                let s = site.clone();
                                let title = if prev_page == 1 {
                                    format!("/{}/ - Index", b)
                                } else {
                                    format!("/{}/ - Page {}", b, prev_page)
                                };
                                self.tab_tree.rename_tab(active_id, title);
                                if let Some(node) = self.tab_tree.get_node_mut(active_id) {
                                    node.kind = TabKind::Board {
                                        board_code: b.clone(),
                                        page: prev_page,
                                        site: s,
                                    };
                                }
                                {
                                    let state = self.tab_states.entry(active_id).or_default();
                                    state.scroll_y = 0.0;
                                    self.ensure_focused_item_visible(active_id);
                                }
                                self.is_refreshing = true;
                                if let Some(t_id) = self.tab_tree.active_tab_id {
                                    let scroll_task = scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                                    let fetch_task = fetch_board(t_id, &b, prev_page, self.settings.storage_directory.clone());
                                    return Task::batch(vec![scroll_task, fetch_task]);
                                }
                            }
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
                    && let Some(tab) = self.tab_tree.get_active_tab()
                    && let TabKind::Archive { board_code } = &tab.kind {
                        let state = self.tab_states.entry(id).or_default();
                        state.archive_board_picker_open = !state.archive_board_picker_open;
                        if state.archive_board_picker_open {
                            let mut options = vec!["All Boards".to_string()];
                            for b in &state.archive_boards {
                                options.push(b.trim_start_matches('/').to_string());
                            }
                            let current_display = board_code.as_ref().map(|b| b.trim_start_matches('/').to_string()).unwrap_or_else(|| "All Boards".to_string());
                            state.archive_board_picker_idx = options.iter().position(|o| o == &current_display).unwrap_or(0);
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
                    if state.archive_board_picker_open {
                        state.archive_board_picker_open = false;
                        return Task::none();
                    }
                }
                if self.is_settings_open {
                    self.is_settings_open = false;
                    self.settings_status_message = None;
                    return Task::none();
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
                    let state = self.tab_states.entry(id).or_default();
                    state.in_page_search_highlight = false;
                    if !was_search_open {
                        state.expanded_media.clear();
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
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { .. } => {
                                if let Some(thread) = &state.thread_data
                                    && let Some(post) = thread.posts.get(state.focused_idx) {
                                        let post_no = post.no;
                                        let has_nested = state.nested_quotes.iter().any(|(p, _)| p.first() == Some(&post_no));

                                        if has_nested {
                                            state.nested_quotes.retain(|(p, _)| p.first() != Some(&post_no));
                                            state.expanded_media.retain(|p| p == &vec![post_no] || p.first() != Some(&post_no));
                                            state.comment_contents.retain(|p, _| p == &vec![post_no] || p.first() != Some(&post_no));
                                            state.focused_nested_path = None;
                                        } else {
                                            let mut targets = Vec::new();

                                            for reply_no in thread.replies_to(post_no) {
                                                if reply_no != post_no && thread.find_post(reply_no).is_some() && !targets.contains(&reply_no) {
                                                    targets.push(reply_no);
                                                }
                                            }

                                            for target in post.extract_quote_targets() {
                                                if let QuoteTarget::Local(q_no) = target
                                                    && q_no != post_no && thread.find_post(q_no).is_some() && !targets.contains(&q_no) {
                                                        targets.push(q_no);
                                                    }
                                            }

                                            targets.sort_unstable();
                                            for target_no in targets {
                                                state.nested_quotes.push((vec![post_no], target_no));
                                            }
                                            state.ensure_comment_contents();
                                        }
                                    }
                            }
                            TabKind::Container => {
                                if let Some(item) = state.merged_posts.get(state.focused_idx) {
                                    let post_no = item.post.no;
                                    let has_nested = state.nested_quotes.iter().any(|(p, _)| p.first() == Some(&post_no));

                                    if has_nested {
                                        state.nested_quotes.retain(|(p, _)| p.first() != Some(&post_no));
                                        state.expanded_media.retain(|p| p == &vec![post_no] || p.first() != Some(&post_no));
                                        state.comment_contents.retain(|p, _| p == &vec![post_no] || p.first() != Some(&post_no));
                                        state.focused_nested_path = None;
                                    } else {
                                        let mut targets = Vec::new();

                                        for other in &state.merged_posts {
                                            for target in other.post.extract_quote_targets() {
                                                if let QuoteTarget::Local(q_no) = target
                                                    && q_no == post_no && other.post.no != post_no && !targets.contains(&other.post.no) {
                                                        targets.push(other.post.no);
                                                    }
                                            }
                                        }

                                        for target in item.post.extract_quote_targets() {
                                            if let QuoteTarget::Local(q_no) = target
                                                && q_no != post_no && !targets.contains(&q_no) {
                                                    targets.push(q_no);
                                                }
                                        }

                                        targets.sort_unstable();
                                        for target_no in targets {
                                            state.nested_quotes.push((vec![post_no], target_no));
                                        }
                                        state.ensure_comment_contents();
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            AppCommand::NavigateNextNested => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        let (root_post_no, scroller_id) = match &tab.kind {
                            TabKind::Thread { .. } => {
                                let no = state.thread_data.as_ref()
                                    .and_then(|t| t.posts.get(state.focused_idx))
                                    .map(|p| p.no);
                                (no, Id::new(THREAD_SCROLLABLE_ID))
                            }
                            TabKind::Container => {
                                let no = state.merged_posts.get(state.focused_idx).map(|i| i.post.no);
                                (no, Id::new(CONTAINER_SCROLLABLE_ID))
                            }
                            _ => (None, Id::new(THREAD_SCROLLABLE_ID)),
                        };

                        if let Some(root_no) = root_post_no {
                            let nested_paths = crate::gui::components::nested_replies::collect_nested_paths_in_order(
                                root_no,
                                &state.nested_quotes,
                            );

                            if !nested_paths.is_empty() {
                                let next_target = match &state.focused_nested_path {
                                    None => Some(nested_paths[0].clone()),
                                    Some(cur_path) => {
                                        if let Some(pos) = nested_paths.iter().position(|p| p == cur_path) {
                                            if pos + 1 < nested_paths.len() {
                                                Some(nested_paths[pos + 1].clone())
                                            } else {
                                                None // Loop back to root post
                                            }
                                        } else {
                                            Some(nested_paths[0].clone())
                                        }
                                    }
                                };

                                let target_id = if let Some(ref path) = next_target {
                                    state.focused_nested_path = Some(path.clone());
                                    post_path_card_id(path)
                                } else {
                                    state.focused_nested_path = None;
                                    post_card_id(root_no)
                                };

                                return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                                    Message::PostBoundsResolved {
                                        placement,
                                        is_nav_down: true,
                                        scroller_id: scroller_id.clone(),
                                    }
                                });
                            }
                        }
                    }
                }
            }
            AppCommand::NavigatePrevNested => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        let (root_post_no, scroller_id) = match &tab.kind {
                            TabKind::Thread { .. } => {
                                let no = state.thread_data.as_ref()
                                    .and_then(|t| t.posts.get(state.focused_idx))
                                    .map(|p| p.no);
                                (no, Id::new(THREAD_SCROLLABLE_ID))
                            }
                            TabKind::Container => {
                                let no = state.merged_posts.get(state.focused_idx).map(|i| i.post.no);
                                (no, Id::new(CONTAINER_SCROLLABLE_ID))
                            }
                            _ => (None, Id::new(THREAD_SCROLLABLE_ID)),
                        };

                        if let Some(root_no) = root_post_no {
                            let nested_paths = crate::gui::components::nested_replies::collect_nested_paths_in_order(
                                root_no,
                                &state.nested_quotes,
                            );

                            if !nested_paths.is_empty() {
                                let prev_target = match &state.focused_nested_path {
                                    None => Some(nested_paths.last().unwrap().clone()), // Loop to last nested
                                    Some(cur_path) => {
                                        if let Some(pos) = nested_paths.iter().position(|p| p == cur_path) {
                                            if pos > 0 {
                                                Some(nested_paths[pos - 1].clone())
                                            } else {
                                                None // Loop to root post
                                            }
                                        } else {
                                            None
                                        }
                                    }
                                };

                                let target_id = if let Some(ref path) = prev_target {
                                    state.focused_nested_path = Some(path.clone());
                                    post_path_card_id(path)
                                } else {
                                    state.focused_nested_path = None;
                                    post_card_id(root_no)
                                };

                                return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                                    Message::PostBoundsResolved {
                                        placement,
                                        is_nav_down: false,
                                        scroller_id: scroller_id.clone(),
                                    }
                                });
                            }
                        }
                    }
                }
            }
            AppCommand::ToggleSubNesting => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { .. } => {
                                if let Some(thread) = &state.thread_data {
                                    let root_no = thread.posts.get(state.focused_idx).map(|p| p.no);
                                    if let Some(r_no) = root_no {
                                        let target_path = state.focused_nested_path.clone().unwrap_or_else(|| vec![r_no]);
                                        let target_no = *target_path.last().unwrap();
                                        let has_sub = state.nested_quotes.iter().any(|(p, _)| p == &target_path);

                                        if has_sub {
                                            state.nested_quotes.retain(|(p, _)| !p.starts_with(&target_path));
                                            state.expanded_media.retain(|p| !p.starts_with(&target_path) || p == &target_path);
                                            state.comment_contents.retain(|p, _| !p.starts_with(&target_path) || p == &target_path);
                                        } else if let Some(post) = thread.find_post(target_no) {
                                            let mut targets = Vec::new();
                                            for reply_no in thread.replies_to(target_no) {
                                                if !target_path.contains(&reply_no) && thread.find_post(reply_no).is_some() && !targets.contains(&reply_no) {
                                                    targets.push(reply_no);
                                                }
                                            }
                                            for target in post.extract_quote_targets() {
                                                if let QuoteTarget::Local(q_no) = target
                                                    && !target_path.contains(&q_no) && thread.find_post(q_no).is_some() && !targets.contains(&q_no) {
                                                        targets.push(q_no);
                                                    }
                                            }
                                            targets.sort_unstable();
                                            for target_item in targets {
                                                state.nested_quotes.push((target_path.clone(), target_item));
                                            }
                                            state.ensure_comment_contents();
                                        }
                                    }
                                }
                            }
                            TabKind::Container => {
                                let root_no = state.merged_posts.get(state.focused_idx).map(|i| i.post.no);
                                if let Some(r_no) = root_no {
                                    let target_path = state.focused_nested_path.clone().unwrap_or_else(|| vec![r_no]);
                                    let target_no = *target_path.last().unwrap();
                                    let has_sub = state.nested_quotes.iter().any(|(p, _)| p == &target_path);

                                    if has_sub {
                                        state.nested_quotes.retain(|(p, _)| !p.starts_with(&target_path));
                                        state.expanded_media.retain(|p| !p.starts_with(&target_path) || p == &target_path);
                                        state.comment_contents.retain(|p, _| !p.starts_with(&target_path) || p == &target_path);
                                    } else if let Some(item) = state.merged_posts.iter().find(|i| i.post.no == target_no) {
                                        let mut targets = Vec::new();
                                        for other in &state.merged_posts {
                                            for target in other.post.extract_quote_targets() {
                                                if let QuoteTarget::Local(q_no) = target
                                                    && q_no == target_no && !target_path.contains(&other.post.no) && !targets.contains(&other.post.no) {
                                                        targets.push(other.post.no);
                                                    }
                                            }
                                        }
                                        for target in item.post.extract_quote_targets() {
                                            if let QuoteTarget::Local(q_no) = target
                                                && !target_path.contains(&q_no) && !targets.contains(&q_no) {
                                                    targets.push(q_no);
                                                }
                                        }
                                        targets.sort_unstable();
                                        for target_item in targets {
                                            state.nested_quotes.push((target_path.clone(), target_item));
                                        }
                                        state.ensure_comment_contents();
                                    }
                                }
                            }
                            _ => {}
                        }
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
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Catalog { .. } = &tab.kind {
                            let next_sort = match state.catalog_sort {
                                crate::gui::app::state::CatalogSort::BumpOrder => crate::gui::app::state::CatalogSort::Date,
                                crate::gui::app::state::CatalogSort::Date => crate::gui::app::state::CatalogSort::Replies,
                                crate::gui::app::state::CatalogSort::Replies => crate::gui::app::state::CatalogSort::Images,
                                crate::gui::app::state::CatalogSort::Images => crate::gui::app::state::CatalogSort::BumpOrder,
                            };
                            return self.update(Message::CatalogSortChanged(next_sort));
                        }
                }
            }
            AppCommand::JumpBackward => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    let cur_pos = if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { .. } => {
                                state.thread_data.as_ref()
                                    .and_then(|t| t.posts.get(state.focused_idx))
                                    .map(|p| crate::gui::app::state::JumpPosition {
                                        post_no: p.no,
                                        nested_path: state.focused_nested_path.clone(),
                                    })
                            }
                            TabKind::Container => {
                                state.merged_posts.get(state.focused_idx).map(|i| crate::gui::app::state::JumpPosition {
                                    post_no: i.post.no,
                                    nested_path: state.focused_nested_path.clone(),
                                })
                            }
                            _ => None,
                        }
                    } else {
                        None
                    };

                    if let Some(cur) = cur_pos
                        && let Some(target) = state.jump_list.jump_backward(cur) {
                            return self.jump_to_position(id, target);
                        }
                }
            }
            AppCommand::JumpForward => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(target) = state.jump_list.jump_forward() {
                        return self.jump_to_position(id, target);
                    }
                }
            }
            AppCommand::CopyPostText => {
                if let Some(id) = active_id {
                    let state = self.tab_states.entry(id).or_default();
                    let filters = &self.compiled_filters;
                    let text_opt = if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Thread { board_code, .. } => {
                                let post_opt = if let Some(ref path) = state.focused_nested_path
                                    && let Some(&target_no) = path.last()
                                {
                                    state.thread_data.as_ref().and_then(|t| t.find_post(target_no))
                                } else {
                                    state.thread_data.as_ref().and_then(|t| {
                                        t.posts
                                            .get(state.focused_idx)
                                            .filter(|p| is_post_visible(p, board_code, state.view_mode, &state.search_filter, filters))
                                            .or_else(|| t.posts.iter().find(|p| is_post_visible(p, board_code, state.view_mode, &state.search_filter, filters)))
                                    })
                                };
                                post_opt.map(|p| {
                                    p.clean_com()
                                        .filter(|s| !s.is_empty())
                                        .or_else(|| p.clean_sub())
                                        .unwrap_or_default()
                                })
                            }
                            TabKind::Container => {
                                let post_opt = if let Some(ref path) = state.focused_nested_path
                                    && let Some(&target_no) = path.last()
                                {
                                    state.merged_posts.iter().find(|i| i.post.no == target_no).map(|i| &i.post)
                                } else {
                                    state
                                        .merged_posts
                                        .get(state.focused_idx)
                                        .filter(|i| is_post_visible(&i.post, &i.board_code, state.view_mode, &state.search_filter, filters))
                                        .or_else(|| state.merged_posts.iter().find(|i| is_post_visible(&i.post, &i.board_code, state.view_mode, &state.search_filter, filters)))
                                        .map(|i| &i.post)
                                };
                                post_opt.map(|p| {
                                    p.clean_com()
                                        .filter(|s| !s.is_empty())
                                        .or_else(|| p.clean_sub())
                                        .unwrap_or_default()
                                })
                            }
                            TabKind::Board { board_code, .. } => {
                                state
                                    .board_data
                                    .as_ref()
                                    .and_then(|index| {
                                        index
                                            .threads
                                            .get(state.focused_idx)
                                            .filter(|t| is_thread_visible(t, board_code, &state.search_filter, filters))
                                            .or_else(|| index.threads.iter().find(|t| is_thread_visible(t, board_code, &state.search_filter, filters)))
                                    })
                                    .and_then(|t| t.op())
                                    .map(|p| {
                                        p.clean_com()
                                            .filter(|s| !s.is_empty())
                                            .or_else(|| p.clean_sub())
                                            .unwrap_or_default()
                                    })
                            }
                            TabKind::Catalog { board_code, .. } => {
                                let visible = state.visible_catalog_threads(board_code, filters);
                                visible
                                    .get(state.focused_idx)
                                    .or_else(|| visible.first())
                                    .map(|t| {
                                        let c = t.clean_com();
                                        if !c.is_empty() {
                                            c.to_string()
                                        } else {
                                            t.clean_sub().to_string()
                                        }
                                    })
                            }
                            TabKind::Archive { .. } => {
                                state
                                    .archive_threads
                                    .as_ref()
                                    .and_then(|threads| threads.get(state.focused_idx))
                                    .map(|r| {
                                        let op = r.to_op_post();
                                        op.clean_com()
                                            .filter(|s| !s.is_empty())
                                            .or_else(|| op.clean_sub())
                                            .unwrap_or_default()
                                    })
                            }
                            _ => None,
                        }
                    } else {
                        None
                    };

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
                    let target = if let Some(tab) = self.tab_tree.get_active_tab() {
                        let filters = &self.compiled_filters;
                        let state = self.tab_states.entry(id).or_default();
                        match &tab.kind {
                            TabKind::Thread { board_code, thread_no, .. } => {
                                let post_opt = if let Some(ref path) = state.focused_nested_path
                                    && let Some(&target_no) = path.last()
                                {
                                    state.thread_data.as_ref().and_then(|t| t.find_post(target_no))
                                } else {
                                    state.thread_data.as_ref().and_then(|t| {
                                        t.posts
                                            .get(state.focused_idx)
                                            .filter(|p| is_post_visible(p, board_code, state.view_mode, &state.search_filter, filters))
                                            .or_else(|| t.posts.iter().find(|p| is_post_visible(p, board_code, state.view_mode, &state.search_filter, filters)))
                                    })
                                };
                                post_opt
                                    .filter(|p| p.has_file())
                                    .map(|p| (p.clone(), *thread_no, board_code.clone()))
                            }
                            TabKind::Container => {
                                let item_opt = if let Some(ref path) = state.focused_nested_path
                                    && let Some(&target_no) = path.last()
                                {
                                    state.merged_posts.iter().find(|i| i.post.no == target_no)
                                } else {
                                    state
                                        .merged_posts
                                        .get(state.focused_idx)
                                        .filter(|i| is_post_visible(&i.post, &i.board_code, state.view_mode, &state.search_filter, filters))
                                        .or_else(|| state.merged_posts.iter().find(|i| is_post_visible(&i.post, &i.board_code, state.view_mode, &state.search_filter, filters)))
                                };
                                item_opt
                                    .filter(|i| i.post.has_file())
                                    .map(|i| (i.post.clone(), i.thread_no, i.board_code.clone()))
                            }
                            TabKind::Board { board_code, .. } => {
                                state
                                    .board_data
                                    .as_ref()
                                    .and_then(|index| {
                                        index
                                            .threads
                                            .get(state.focused_idx)
                                            .filter(|t| is_thread_visible(t, board_code, &state.search_filter, filters))
                                            .or_else(|| index.threads.iter().find(|t| is_thread_visible(t, board_code, &state.search_filter, filters)))
                                    })
                                    .and_then(|t| t.op())
                                    .filter(|op| op.has_file())
                                    .map(|op| (op.clone(), op.no, board_code.clone()))
                            }
                            TabKind::Catalog { board_code, .. } => {
                                let visible = state.visible_catalog_threads(board_code, filters);
                                visible
                                    .get(state.focused_idx)
                                    .or_else(|| visible.first())
                                    .filter(|ct| ct.tim.is_some())
                                    .map(|ct| {
                                        let post = crate::model::api::post::Post {
                                            no: ct.no,
                                            tim: ct.tim,
                                            ext: ct.ext.clone(),
                                            time: ct.time,
                                            ..Default::default()
                                        };
                                        (post, ct.no, board_code.clone())
                                    })
                            }
                            TabKind::Archive { .. } => {
                                state
                                    .archive_threads
                                    .as_ref()
                                    .and_then(|threads| threads.get(state.focused_idx))
                                    .map(|r| (r.to_op_post(), r.thread_no, r.board.clone()))
                                    .filter(|(p, _, _)| p.has_file())
                            }
                            _ => None,
                        }
                    } else {
                        None
                    };

                    if let Some((post, thread_no, board_code)) = target {
                        let storage_dir = self.settings.storage_directory.clone();
                        let clean_board = board_code.trim_matches('/').to_lowercase();
                        let tim = post.tim.unwrap_or(post.no);
                        let ext = post.ext.as_deref().unwrap_or(".jpg");
                        let clean_ext = if ext.starts_with('.') {
                            ext.to_string()
                        } else {
                            format!(".{}", ext)
                        };
                        let filename = format!("{}{}", tim, clean_ext);
                        let target_path = crate::model::api::client::find_thread_archive_dir(&storage_dir, &clean_board, thread_no)
                            .unwrap_or_else(|| crate::model::api::client::thread_archive_dir(&storage_dir, &clean_board, post.time, thread_no))
                            .join(&filename);

                        if target_path.exists() && crate::model::api::client::is_real_media_file(&target_path) {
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
        }
        Task::none()
    }

    pub(crate) fn jump_to_position(
        &mut self,
        tab_id: crate::model::tab::TabId,
        pos: crate::gui::app::state::JumpPosition,
    ) -> Task<Message> {
        let state = self.tab_states.entry(tab_id).or_default();
        if let Some(tab) = self.tab_tree.get_active_tab() {
            match &tab.kind {
                TabKind::Thread { .. } => {
                    if let Some(thread) = &state.thread_data
                        && let Some(idx) = thread.posts.iter().position(|p| p.no == pos.post_no) {
                            state.focused_idx = idx;
                            state.focused_nested_path = pos.nested_path.clone();
                            let target_id = if let Some(ref path) = pos.nested_path {
                                post_path_card_id(path)
                            } else if state.view_mode == ThreadViewMode::Gallery {
                                crate::gui::components::thread_view::gallery_post_card_id(pos.post_no)
                            } else {
                                post_card_id(pos.post_no)
                            };
                            return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                                Message::ScrollSelectedToTopResolved {
                                    placement,
                                    scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                }
                            });
                        }
                }
                TabKind::Container => {
                    if let Some(idx) = state.merged_posts.iter().position(|i| i.post.no == pos.post_no) {
                        state.focused_idx = idx;
                        state.focused_nested_path = pos.nested_path.clone();
                        let target_id = if let Some(ref path) = pos.nested_path {
                            post_path_card_id(path)
                        } else if state.view_mode == ThreadViewMode::Gallery {
                            crate::gui::components::container_merged_view::container_gallery_post_card_id(pos.post_no)
                        } else {
                            container_post_card_id(pos.post_no)
                        };
                        return iced::advanced::widget::operate(find_bounds(target_id)).map(|placement| {
                            Message::ScrollSelectedToTopResolved {
                                placement,
                                scroller_id: Id::new(CONTAINER_SCROLLABLE_ID),
                            }
                        });
                    }
                }
                _ => {}
            }
        }
        Task::none()
    }
}
