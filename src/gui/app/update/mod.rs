pub(crate) mod board;
pub(crate) mod commands;
pub(crate) mod media;
pub(crate) mod navigation;
pub(crate) mod post_stream;
pub(crate) mod quick_reply;
pub(crate) mod search;
pub(crate) mod settings;
pub(crate) mod sidebar;

use iced::widget::operation::scrollable::{scroll_by, scroll_to, AbsoluteOffset};
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::IcedApp;
use crate::gui::components::board_view::BOARD_SCROLLABLE_ID;
use crate::gui::components::container_merged_view::CONTAINER_SCROLLABLE_ID;
use crate::gui::components::thread_view::{post_card_id, ThreadViewMode, THREAD_SCROLLABLE_ID};
use crate::gui::operation::find_bounds;
use crate::model::api::client::ChanClient;
use crate::model::api::endpoint::ChanSite;
use crate::model::command::parse_key_command_with_config;
use crate::model::tab::TabKind;

impl IcedApp {
    pub fn update(&mut self, message: Message) -> Task<Message> {
        let prev_tree = self.tab_tree.clone();
        let task = self.update_inner(message);
        if self.tab_tree != prev_tree {
            let _ = self.tab_tree.save_session();
        }
        task
    }

    fn update_inner(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AutoUpdateTick => {
                let storage_dir = self.settings.storage_directory.clone();
                let global_default = self.settings.auto_update_threads;
                let interval_secs = self.settings.effective_auto_update_interval_secs();
                let now = std::time::Instant::now();
                let mut tasks = Vec::new();

                for (&tab_id, node) in &self.tab_tree.nodes {
                    if node.is_dead {
                        continue;
                    }
                    if let TabKind::Thread { board_code, thread_no, .. } = &node.kind {
                        let state = self.tab_states.entry(tab_id).or_default();
                        if !state.is_auto_update_due(global_default, interval_secs, now) {
                            continue;
                        }
                        state.reset_refresh_timer();
                        state.is_auto_updating = true;
                        let b = board_code.clone();
                        let t_no = *thread_no;
                        let s_dir = storage_dir.clone();
                        tasks.push(Task::perform(
                            async move {
                                let client = ChanClient::new(ChanSite::four_chan());
                                let res = client.fetch_thread(&b, t_no, Some(&s_dir)).await.map_err(|e| e.to_string());
                                (tab_id, b, t_no, res)
                            },
                            |(tab_id, board_code, thread_no, result)| {
                                Message::ThreadAutoUpdated {
                                    tab_id,
                                    board_code,
                                    thread_no,
                                    result,
                                }
                            },
                        ));
                    }
                }

                Task::batch(tasks)
            }
            Message::AnimationTick => Task::none(),
            Message::MediaDownloadTick => {
                let _ = crate::model::api::client::take_media_updated();
                Task::none()
            }
            Message::GifLoaded { path, animation } => {
                if let Ok(anim) = animation {
                    self.gif_cache.insert(path, anim);
                }
                Task::none()
            }
            Message::ThreadAutoUpdated { tab_id, result, .. } => {
                match result {
                    Ok(remote_thread) => {
                        self.load_you_posts_for_tab(tab_id);
                        let is_active = self.tab_tree.active_tab_id == Some(tab_id);
                        let node_unread = self
                            .tab_tree
                            .nodes
                            .get(&tab_id)
                            .map(|n| n.unread_count)
                            .unwrap_or(0);
                        let (is_dead, unread, unread_you) = {
                            let state = self.tab_states.entry(tab_id).or_default();
                            let (is_dead, unread, _, _) = state.apply_loaded_thread(remote_thread, is_active, node_unread);
                            state.ensure_comment_contents();
                            (is_dead, unread, state.unread_you_count)
                        };
                        if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                            if is_dead {
                                node.is_dead = true;
                            }
                            node.unread_count = unread;
                            node.unread_you_count = unread_you;
                        }
                        self.ensure_focused_item_visible(tab_id);
                    }
                    Err(err_msg) => {
                        let state = self.tab_states.entry(tab_id).or_default();
                        state.is_auto_updating = false;
                        state.reset_refresh_timer();
                        if err_msg.contains("404") || err_msg.contains("Not Found") {
                            state.is_dead = true;
                            if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                node.is_dead = true;
                            }
                            if state.thread_data.is_none() {
                                let store = crate::model::archive_store::ArchiveStore::new(&self.settings.storage_directory);
                                if let Some(node) = self.tab_tree.nodes.get(&tab_id)
                                    && let TabKind::Thread { board_code, thread_no, .. } = &node.kind
                                    && let Some(cached_thread) = store.load_thread(board_code, *thread_no)
                                {
                                    state.thread_data = Some(cached_thread);
                                    state.ensure_comment_contents();
                                }
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::OriginalMediaDownloaded { result, .. } => {
                if let Ok(path) = &result
                    && path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("gif")).unwrap_or(false)
                        && !self.gif_cache.contains_key(path)
                            && let Ok(anim) = crate::gui::gif::GifAnimation::load_from_file(path) {
                                self.gif_cache.insert(path.clone(), anim);
                            }
                Task::none()
            }
            Message::CopyMediaReady {
                result,
                clipboard_content,
                ..
            } => {
                if let Ok(path) = &result
                    && path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("gif")).unwrap_or(false)
                        && !self.gif_cache.contains_key(path)
                            && let Ok(anim) = crate::gui::gif::GifAnimation::load_from_file(path) {
                                self.gif_cache.insert(path.clone(), anim);
                            }
                if let Some(content) = clipboard_content {
                    self.last_clipboard_content = Some(content.clone());
                    return iced::clipboard::write(content).discard();
                }
                Task::none()
            }
            Message::PostBoundsResolved { placement, is_nav_down, scroller_id } => {
                if let Some(placement) = placement {
                    let card_top = placement.card_screen_bounds.y;
                    let card_bottom = placement.card_screen_bounds.y + placement.card_screen_bounds.height;
                    let card_height = placement.card_screen_bounds.height;
                    let win_top = placement.viewport_screen_bounds.y + 12.0;
                    let win_bottom = placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - 12.0;
                    let win_height = win_bottom - win_top;

                    let delta = if is_nav_down {
                        // Scrolling forward/down using 'j':
                        if card_height > win_height {
                            // If post is larger than view, position post at the top of the view
                            let d = card_top - win_top;
                            if d.abs() > 1.0 { Some(d) } else { None }
                        } else if card_bottom > win_bottom {
                            Some(card_bottom - win_bottom)
                        } else if card_top < win_top {
                            Some(card_top - win_top)
                        } else {
                            None
                        }
                    } else {
                        // Scrolling backward/up using 'k':
                        if card_height > win_height {
                            // If post is larger than view, position bottom of post at the bottom of the view
                            let d = card_bottom - win_bottom;
                            if d.abs() > 1.0 { Some(d) } else { None }
                        } else if card_top < win_top {
                            Some(card_top - win_top)
                        } else if card_bottom > win_bottom {
                            Some(card_bottom - win_bottom)
                        } else {
                            None
                        }
                    };

                    if let Some(delta) = delta {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            state.scroll_y = (state.scroll_y + delta).max(0.0);
                        }
                        return scroll_by(
                            scroller_id,
                            AbsoluteOffset { x: 0.0, y: delta },
                            iced::widget::operation::Animation::Instant,
                        );
                    }
                }
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_states.entry(id).or_default().pending_scroll_realign = None;
                }
                Task::none()
            }
            Message::ProcessPendingFrameLifecycle => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(post_no) = state.pending_scroll_target.take() {
                        let is_container = self.tab_tree.get_active_tab().map(|t| matches!(t.kind, TabKind::Container)).unwrap_or(false);
                        let scroller_id = if is_container {
                            Id::new(crate::gui::components::container_merged_view::CONTAINER_SCROLLABLE_ID)
                        } else {
                            Id::new(crate::gui::components::thread_view::THREAD_SCROLLABLE_ID)
                        };
                        let target_id = if is_container {
                            if state.view_mode == ThreadViewMode::Gallery {
                                crate::gui::components::container_merged_view::container_gallery_post_card_id(post_no)
                            } else {
                                crate::gui::components::container_merged_view::container_post_card_id(post_no)
                            }
                        } else {
                            if state.view_mode == ThreadViewMode::Gallery {
                                crate::gui::components::thread_view::gallery_post_card_id(post_no)
                            } else {
                                crate::gui::components::thread_view::post_card_id(post_no)
                            }
                        };
                        let sid = scroller_id.clone();
                        return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                            Message::ScrollSelectedToTopResolved {
                                placement,
                                scroller_id: sid.clone(),
                            }
                        });
                    }
                    if let Some(path) = state.pending_media_check_path.take() {
                        let target_id = crate::gui::components::post_card::post_media_id(&path);
                        return iced::advanced::widget::operate(find_bounds(target_id))
                            .map(Message::MediaExpandedBoundsResolved);
                    }
                    if let Some(path) = state.pending_collapse_check_path.take() {
                        let view_mode = state.view_mode;
                        if let Some(tab) = self.tab_tree.get_active_tab()
                            && let Some(&item_no) = path.first()
                            && let (Some(target_id), Some(scroller_id)) = (
                                Self::card_id_for_kind(&tab.kind, view_mode, item_no, Some(&path)),
                                Self::scroller_id_for_kind(&tab.kind),
                            )
                        {
                            return iced::advanced::widget::operate(find_bounds(target_id)).map(
                                move |placement| Message::CollapseBoundsResolved {
                                    placement,
                                    scroller_id: scroller_id.clone(),
                                },
                            );
                        }
                    }
                }
                Task::none()
            }
            Message::ProcessPendingScroll => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(post_no) = state.pending_scroll_target.take() {
                        let is_container = self.tab_tree.get_active_tab().map(|t| matches!(t.kind, TabKind::Container)).unwrap_or(false);
                        let scroller_id = if is_container {
                            Id::new(crate::gui::components::container_merged_view::CONTAINER_SCROLLABLE_ID)
                        } else {
                            Id::new(crate::gui::components::thread_view::THREAD_SCROLLABLE_ID)
                        };
                        let target_id = if is_container {
                            if state.view_mode == ThreadViewMode::Gallery {
                                crate::gui::components::container_merged_view::container_gallery_post_card_id(post_no)
                            } else {
                                crate::gui::components::container_merged_view::container_post_card_id(post_no)
                            }
                        } else {
                            if state.view_mode == ThreadViewMode::Gallery {
                                crate::gui::components::thread_view::gallery_post_card_id(post_no)
                            } else {
                                crate::gui::components::thread_view::post_card_id(post_no)
                            }
                        };
                        let sid = scroller_id.clone();
                        return iced::advanced::widget::operate(find_bounds(target_id)).map(move |placement| {
                            Message::ScrollSelectedToTopResolved {
                                placement,
                                scroller_id: sid.clone(),
                            }
                        });
                    }
                }
                Task::none()
            }
            Message::CheckMediaExpandedBounds(path) => {
                let target_id = crate::gui::components::post_card::post_media_id(&path);
                iced::advanced::widget::operate(find_bounds(target_id))
                    .map(Message::MediaExpandedBoundsResolved)
            }
            Message::MediaExpandedBoundsResolved(placement) => {
                if let Some(placement) = placement {
                    let scroller_id = if let Some(tab) = self.tab_tree.get_active_tab() {
                        match &tab.kind {
                            TabKind::Container => Id::new(CONTAINER_SCROLLABLE_ID),
                            TabKind::Board { .. } => Id::new(BOARD_SCROLLABLE_ID),
                            _ => Id::new(THREAD_SCROLLABLE_ID),
                        }
                    } else {
                        Id::new(THREAD_SCROLLABLE_ID)
                    };
                    let media_top = placement.card_screen_bounds.y;
                    let media_bottom = placement.card_screen_bounds.y + placement.card_screen_bounds.height;
                    let media_height = placement.card_screen_bounds.height;
                    let win_top = placement.viewport_screen_bounds.y + 12.0;
                    let win_bottom = placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - 12.0;
                    let win_height = win_bottom - win_top;

                    let delta = if media_height >= win_height {
                        // Media is as tall or taller than viewport: position top of media at win_top
                        media_top - win_top
                    } else if media_top < win_top {
                        // Media extends above viewport: scroll so top of media is at win_top
                        media_top - win_top
                    } else if media_bottom > win_bottom {
                        // Media extends below viewport: scroll so bottom of media is at win_bottom
                        // This prioritizes keeping the full image in frame even if scrolling below post card header
                        media_bottom - win_bottom
                    } else {
                        // Media is already fully in view!
                        0.0
                    };

                    if delta.abs() > 1.0 {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            state.scroll_y = (state.scroll_y + delta).max(0.0);
                        }
                        return scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                    }
                }
                Task::none()
            }
            Message::CollapseBoundsResolved {
                placement,
                scroller_id,
            } => {
                if let Some(placement) = placement
                    && let Some(delta) =
                        crate::gui::operation::compute_collapse_scroll_delta(&placement)
                {
                    if let Some(id) = self.tab_tree.active_tab_id {
                        let state = self.tab_states.entry(id).or_default();
                        state.scroll_y = (state.scroll_y + delta).max(0.0);
                    }
                    return scroll_by(
                        scroller_id,
                        AbsoluteOffset { x: 0.0, y: delta },
                        iced::widget::operation::Animation::Instant,
                    );
                }
                Task::none()
            }
            Message::ScrollSelectedToTopResolved { placement, scroller_id } => {
                if let Some(placement) = placement {
                    let card_top = placement.card_screen_bounds.y;
                    let win_top = placement.viewport_screen_bounds.y + 12.0;
                    let delta = card_top - win_top;
                    if delta.abs() > 0.5 {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            state.scroll_y = (state.scroll_y + delta).max(0.0);
                        }
                        return scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                    }
                }
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_states.entry(id).or_default().pending_scroll_realign = None;
                }
                Task::none()
            }
            Message::ScrollSelectedToBottomResolved { placement, scroller_id } => {
                if let Some(placement) = placement {
                    let card_bottom = placement.card_screen_bounds.y + placement.card_screen_bounds.height;
                    let win_bottom = placement.viewport_screen_bounds.y + placement.viewport_screen_bounds.height - 12.0;
                    let delta = card_bottom - win_bottom;
                    if delta.abs() > 0.5 {
                        if let Some(id) = self.tab_tree.active_tab_id {
                            let state = self.tab_states.entry(id).or_default();
                            state.scroll_y = (state.scroll_y + delta).max(0.0);
                        }
                        return scroll_by(scroller_id, AbsoluteOffset { x: 0.0, y: delta }, iced::widget::operation::Animation::Instant);
                    }
                }
                if let Some(id) = self.tab_tree.active_tab_id {
                    self.tab_states.entry(id).or_default().pending_scroll_realign = None;
                }
                Task::none()
            }
            Message::KeyPressed {
                key,
                code,
                modifiers,
                is_input_focused,
            } => {
                self.current_modifiers = modifiers;
                let ctrl = modifiers.control() || modifiers.command();

                // 1. Settings Modal keyboard navigation & background isolation
                if self.settings_modal.is_open {
                    if matches!(
                        key.as_ref(),
                        iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape)
                    ) || code == iced::keyboard::key::Code::Escape
                    {
                        return self.update(Message::CommandTriggered(
                            crate::model::command::AppCommand::CloseOverlay,
                        ));
                    }
                    let is_tab_key = code == iced::keyboard::key::Code::Tab
                        || matches!(
                            key.as_ref(),
                            iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab)
                        )
                        || matches!(
                            key.as_ref(),
                            iced::keyboard::Key::Character(s)
                                if s.eq_ignore_ascii_case("tab")
                                    || s.eq_ignore_ascii_case("backtab")
                                    || s == "ISO_Left_Tab"
                        );
                    let is_backtab = modifiers.shift()
                        || matches!(
                            key.as_ref(),
                            iced::keyboard::Key::Character(s)
                                if s.eq_ignore_ascii_case("backtab") || s == "ISO_Left_Tab"
                        );

                    if ctrl && !modifiers.alt() {
                        if is_tab_key {
                            let next_tab = if is_backtab {
                                self.settings_modal.active_tab.prev()
                            } else {
                                self.settings_modal.active_tab.next()
                            };
                            return self.update(Message::Settings(
                                crate::gui::components::settings_modal::SettingsMessage::TabSelected(
                                    next_tab,
                                ),
                            ));
                        }
                        if matches!(
                            key.as_ref(),
                            iced::keyboard::Key::Named(iced::keyboard::key::Named::PageDown)
                        ) || code == iced::keyboard::key::Code::PageDown
                        {
                            let next_tab = self.settings_modal.active_tab.next();
                            return self.update(Message::Settings(
                                crate::gui::components::settings_modal::SettingsMessage::TabSelected(
                                    next_tab,
                                ),
                            ));
                        }
                        if matches!(
                            key.as_ref(),
                            iced::keyboard::Key::Named(iced::keyboard::key::Named::PageUp)
                        ) || code == iced::keyboard::key::Code::PageUp
                        {
                            let prev_tab = self.settings_modal.active_tab.prev();
                            return self.update(Message::Settings(
                                crate::gui::components::settings_modal::SettingsMessage::TabSelected(
                                    prev_tab,
                                ),
                            ));
                        }
                    }

                    if modifiers.alt() && !ctrl && !modifiers.shift() {
                        let digit_idx = match code {
                            iced::keyboard::key::Code::Digit1 | iced::keyboard::key::Code::Numpad1 => Some(0),
                            iced::keyboard::key::Code::Digit2 | iced::keyboard::key::Code::Numpad2 => Some(1),
                            iced::keyboard::key::Code::Digit3 | iced::keyboard::key::Code::Numpad3 => Some(2),
                            iced::keyboard::key::Code::Digit4 | iced::keyboard::key::Code::Numpad4 => Some(3),
                            iced::keyboard::key::Code::Digit5 | iced::keyboard::key::Code::Numpad5 => Some(4),
                            iced::keyboard::key::Code::Digit6 | iced::keyboard::key::Code::Numpad6 => Some(5),
                            _ => match key.as_ref() {
                                iced::keyboard::Key::Character(c) if c.len() == 1 => {
                                    let ch = c.chars().next().unwrap_or('\0');
                                    ('1'..='6').contains(&ch).then(|| (ch as u8 - b'1') as usize)
                                }
                                _ => None,
                            },
                        };
                        if let Some(idx) = digit_idx
                            && let Some(tab) =
                                crate::gui::components::settings_modal::SettingsTab::from_index(idx)
                        {
                            return self.update(Message::Settings(
                                crate::gui::components::settings_modal::SettingsMessage::TabSelected(
                                    tab,
                                ),
                            ));
                        }
                    }

                    if !ctrl && !modifiers.alt() && is_tab_key {
                        return if is_backtab {
                            iced::widget::operation::focus_previous()
                        } else {
                            iced::widget::operation::focus_next()
                        };
                    }

                    return Task::none();
                }

                // 2. Inline Post Delete Confirmation Bar keyboard handling
                if let Some(active_id) = self.tab_tree.active_tab_id
                    && let Some(confirm) = self
                        .tab_states
                        .get(&active_id)
                        .and_then(|s| s.delete_confirm.as_ref())
                {
                    let has_file = confirm.has_file;
                    if matches!(
                        key.as_ref(),
                        iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape)
                    ) || code == iced::keyboard::key::Code::Escape
                    {
                        return self.update(Message::CommandTriggered(
                            crate::model::command::AppCommand::CloseOverlay,
                        ));
                    }
                    if matches!(
                        key.as_ref(),
                        iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter)
                    ) || code == iced::keyboard::key::Code::Enter
                    {
                        let image_only = modifiers.alt() && has_file;
                        return self.handle_quick_reply_message(
                            crate::gui::components::quick_reply::QuickReplyMessage::ConfirmDelete {
                                image_only,
                            },
                        );
                    }
                }

                let qr_target = self.quick_reply_target_tab_id();
                let (qr_open, qr_captcha_focused, qr_captcha_complete) = qr_target
                    .and_then(|id| self.tab_states.get(&id))
                    .map(|s| {
                        (
                            s.draft.is_open,
                            s.draft.is_open && s.draft.captcha_focused,
                            s.draft.is_captcha_complete(),
                        )
                    })
                    .unwrap_or((false, false, false));

                if qr_open {
                    if !ctrl
                        && !modifiers.alt()
                        && matches!(
                            key.as_ref(),
                            iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab)
                        )
                    {
                        return if modifiers.shift() {
                            iced::widget::operation::focus_previous()
                        } else {
                            iced::widget::operation::focus_next()
                        };
                    }
                    if ctrl
                        && !modifiers.alt()
                        && !modifiers.shift()
                        && !is_input_focused
                        && matches!(code, iced::keyboard::key::Code::KeyV)
                    {
                        return self.handle_quick_reply_message(
                            crate::gui::components::quick_reply::QuickReplyMessage::PasteOrAttachClipboard,
                        );
                    }
                    if modifiers.alt() && !ctrl && !modifiers.shift() {
                        use crate::gui::components::quick_reply::QuickReplyMessage;
                        let alt_ch = match code {
                            iced::keyboard::key::Code::KeyS => Some('s'),
                            iced::keyboard::key::Code::KeyP => Some('p'),
                            iced::keyboard::key::Code::KeyF => Some('f'),
                            iced::keyboard::key::Code::KeyI => Some('i'),
                            iced::keyboard::key::Code::KeyD => Some('d'),
                            _ => match key.as_ref() {
                                iced::keyboard::Key::Character(s) if s.len() == 1 => {
                                    s.chars().next().map(|c| c.to_ascii_lowercase())
                                }
                                _ => None,
                            },
                        };
                        match alt_ch {
                            Some('s') => {
                                return self.handle_quick_reply_message(QuickReplyMessage::ToggleSage);
                            }
                            Some('p') => {
                                let cur = qr_target
                                    .and_then(|id| self.tab_states.get(&id))
                                    .map(|s| s.draft.spoiler)
                                    .unwrap_or(false);
                                return self.handle_quick_reply_message(
                                    QuickReplyMessage::ToggleSpoiler(!cur),
                                );
                            }
                            Some('f') => {
                                let cur = qr_target
                                    .and_then(|id| self.tab_states.get(&id))
                                    .map(|s| s.draft.randomize_filename)
                                    .unwrap_or(false);
                                return self.handle_quick_reply_message(
                                    QuickReplyMessage::ToggleRandomizeFilename(!cur),
                                );
                            }
                            Some('i') => {
                                return self.handle_quick_reply_message(QuickReplyMessage::TogglePin);
                            }
                            Some('d') => {
                                return if self.quick_reply_window.detached_window_id.is_some() {
                                    self.handle_quick_reply_message(
                                        QuickReplyMessage::DockToMainWindow,
                                    )
                                } else {
                                    self.handle_quick_reply_message(
                                        QuickReplyMessage::DetachToWindow,
                                    )
                                };
                            }
                            _ => {}
                        }
                    }
                }

                // Mouseless CAPTCHA solver controls when CAPTCHA challenge is focused
                if qr_captcha_focused
                    && !is_input_focused
                    && !modifiers.control()
                    && !modifiers.command()
                    && !modifiers.alt()
                {
                    use crate::gui::components::quick_reply::QuickReplyMessage;
                    use iced::keyboard::key::Named;
                    use iced::keyboard::Key;

                    match key.as_ref() {
                        Key::Character(c) if c == "i" && !modifiers.shift() => {
                            return self
                                .handle_quick_reply_message(QuickReplyMessage::SetCaptchaFocus(false));
                        }
                        Key::Character(c) if c.len() == 1 => {
                            let ch = c.chars().next().unwrap_or('\0');
                            if ('1'..='9').contains(&ch) {
                                let item_idx = (ch as u8 - b'1') as usize;
                                if let Some(tid) = qr_target {
                                    let valid_task = self
                                        .tab_states
                                        .get(&tid)
                                        .and_then(|s| {
                                            let task_idx = s.draft.active_captcha_task_idx;
                                            let task = s
                                                .draft
                                                .captcha_challenge
                                                .as_ref()?
                                                .tasks
                                                .get(task_idx)?;
                                            (item_idx < task.items_png.len()).then_some(task_idx)
                                        });
                                    if let Some(task_idx) = valid_task {
                                        return self.handle_quick_reply_message(
                                            QuickReplyMessage::CaptchaTaskItemClicked {
                                                task_idx,
                                                item_idx,
                                            },
                                        );
                                    }
                                }
                                return Task::none();
                            }
                            match ch {
                                'h' => {
                                    return self.handle_quick_reply_message(
                                        QuickReplyMessage::CaptchaMoveFocus { dx: -1, dy: 0 },
                                    );
                                }
                                'l' => {
                                    return self.handle_quick_reply_message(
                                        QuickReplyMessage::CaptchaMoveFocus { dx: 1, dy: 0 },
                                    );
                                }
                                'k' => {
                                    return self.handle_quick_reply_message(
                                        QuickReplyMessage::CaptchaMoveFocus { dx: 0, dy: -1 },
                                    );
                                }
                                'j' => {
                                    return self.handle_quick_reply_message(
                                        QuickReplyMessage::CaptchaMoveFocus { dx: 0, dy: 1 },
                                    );
                                }
                                _ => {}
                            }
                        }
                        Key::Named(Named::ArrowLeft) => {
                            return self.handle_quick_reply_message(
                                QuickReplyMessage::CaptchaMoveFocus { dx: -1, dy: 0 },
                            );
                        }
                        Key::Named(Named::ArrowRight) => {
                            return self.handle_quick_reply_message(
                                QuickReplyMessage::CaptchaMoveFocus { dx: 1, dy: 0 },
                            );
                        }
                        Key::Named(Named::ArrowUp) => {
                            return self.handle_quick_reply_message(
                                QuickReplyMessage::CaptchaMoveFocus { dx: 0, dy: -1 },
                            );
                        }
                        Key::Named(Named::ArrowDown) => {
                            return self.handle_quick_reply_message(
                                QuickReplyMessage::CaptchaMoveFocus { dx: 0, dy: 1 },
                            );
                        }
                        Key::Named(Named::Backspace) => {
                            return self
                                .handle_quick_reply_message(QuickReplyMessage::CaptchaPrevTask);
                        }
                        Key::Named(Named::Space) => {
                            return self.handle_quick_reply_message(
                                QuickReplyMessage::CaptchaActivateFocused,
                            );
                        }
                        Key::Named(Named::Enter) => {
                            return if qr_captcha_complete {
                                self.handle_quick_reply_message(QuickReplyMessage::Submit)
                            } else {
                                self.handle_quick_reply_message(
                                    QuickReplyMessage::CaptchaActivateFocused,
                                )
                            };
                        }
                        _ => {}
                    }
                }

                if let Some(cmd) = parse_key_command_with_config(
                    &key,
                    &code,
                    &modifiers,
                    is_input_focused,
                    &self.settings.keybinds,
                ) {
                    return self.update(Message::CommandTriggered(cmd));
                }
                Task::none()
            }
            Message::ModifiersChanged(modifiers) => {
                self.current_modifiers = modifiers;
                Task::none()
            }
            Message::TabBlinkTick => {
                if let Some(ref b) = self.tab_blink
                    && b.start_time.elapsed() >= std::time::Duration::from_millis(700) {
                        self.tab_blink = None;
                    }
                Task::none()
            }
            Message::CommandTriggered(cmd) => self.handle_command(cmd),
            Message::Sidebar(sidebar_msg) => self.handle_sidebar_message(sidebar_msg),
            Message::TabSelected(tab_id) => {
                self.context_menu_tab = None;
                self.tab_tree.select_tab(tab_id);
                self.switch_to_active_tab()
            }
            Message::SidebarResizeStarted => {
                self.is_resizing_sidebar = true;
                Task::none()
            }
            Message::SidebarResized(x) => {
                if self.is_resizing_sidebar {
                    self.settings.sidebar_width = x.clamp(140.0, 700.0);
                }
                Task::none()
            }
            Message::SidebarResizeEnded => {
                self.is_resizing_sidebar = false;
                let _ = self.settings.save();
                Task::none()
            }
            Message::SidebarResizeReset => {
                self.settings.sidebar_width = 250.0;
                let _ = self.settings.save();
                Task::none()
            }
            Message::Settings(settings_msg) => self.handle_settings_message(settings_msg),
            Message::NavigateBack => Task::none(),
            Message::NavigateForward => Task::none(),
            Message::RefreshCurrentTab => self.manual_refresh_active_tab(),
            Message::BoardLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(data) = result {
                    self.load_you_posts_for_tab(tab_id);
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.board_data = Some(data);
                    state.ensure_comment_contents();
                    state.scroll_y = 0.0;
                    self.ensure_focused_item_visible(tab_id);
                    return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                }
                Task::none()
            }
            Message::ThreadLoaded { tab_id, result } => {
                self.is_refreshing = false;
                match result {
                    Ok(remote_thread) => {
                        self.load_you_posts_for_tab(tab_id);
                        let is_active = self.tab_tree.active_tab_id == Some(tab_id);
                        let node_unread = self
                            .tab_tree
                            .nodes
                            .get(&tab_id)
                            .map(|n| n.unread_count)
                            .unwrap_or(0);

                        let (is_dead, unread, unread_you, target_post, is_initial_load) = {
                            let state = self.tab_states.entry(tab_id).or_default();
                            let (is_dead, unread, target_post, is_initial_load) = state.apply_loaded_thread(
                                remote_thread,
                                is_active,
                                node_unread,
                            );
                            state.ensure_comment_contents();
                            (is_dead, unread, state.unread_you_count, target_post, is_initial_load)
                        };

                        if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                            if is_dead {
                                node.is_dead = true;
                            }
                            node.unread_count = unread;
                            node.unread_you_count = unread_you;
                        }

                        if let Some(item_no) = target_post {
                            if let Some(state) = self.tab_states.get_mut(&tab_id) {
                                state.pending_scroll_realign = Some(
                                    crate::model::session::NavTarget::FocusCard {
                                        item_no,
                                        nested_path: None,
                                        is_down: false,
                                    },
                                );
                            }
                            let target_id = post_card_id(item_no);
                            return iced::advanced::widget::operate(find_bounds(target_id)).map(
                                |placement| Message::PostBoundsResolved {
                                    placement,
                                    is_nav_down: false,
                                    scroller_id: Id::new(THREAD_SCROLLABLE_ID),
                                },
                            );
                        }

                        self.ensure_focused_item_visible(tab_id);

                        if is_initial_load {
                            return scroll_to(
                                Id::new(THREAD_SCROLLABLE_ID),
                                AbsoluteOffset { x: 0.0, y: 0.0 },
                                iced::widget::operation::Animation::Instant,
                            );
                        }
                    }
                    Err(err_msg) => {
                        let state = self.tab_states.entry(tab_id).or_default();
                        state.is_auto_updating = false;
                        state.reset_refresh_timer();
                        if err_msg.contains("404") || err_msg.contains("Not Found") {
                            state.is_dead = true;
                            if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
                                node.is_dead = true;
                            }
                            if state.thread_data.is_none() {
                                let store = crate::model::archive_store::ArchiveStore::new(&self.settings.storage_directory);
                                if let Some(node) = self.tab_tree.nodes.get(&tab_id)
                                    && let TabKind::Thread { board_code, thread_no, .. } = &node.kind
                                    && let Some(cached_thread) = store.load_thread(board_code, *thread_no)
                                {
                                    state.thread_data = Some(cached_thread);
                                    state.ensure_comment_contents();
                                }
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::MergedLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(posts) = result {
                    self.load_you_posts_for_tab(tab_id);
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.merged_posts = posts;
                    state.ensure_comment_contents();
                }
                Task::none()
            }
            Message::CatalogLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(catalog) = result {
                    let all_threads: Vec<_> = crate::model::api::CatalogExt::all_threads(catalog.as_slice()).into_iter().cloned().collect();
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.catalog_data = Some(all_threads);
                    state.ensure_comment_contents();
                    state.scroll_y = 0.0;
                    self.ensure_focused_item_visible(tab_id);
                    return scroll_to(Id::new(crate::gui::components::catalog_view::CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                }
                Task::none()
            }
            Message::CatalogSortChanged(sort) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.catalog_sort = sort;
                    state.focused_idx = 0;
                    self.ensure_focused_item_visible(id);
                    return scroll_to(Id::new(crate::gui::components::catalog_view::CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                }
                Task::none()
            }
            Message::OpenCatalog { board_code } => {
                let clean_board = board_code.trim_matches('/').to_lowercase();
                let title = format!("/{}/ - Catalog", clean_board);
                let tab_id = if let Some(id) = self.tab_tree.find_catalog_tab(&clean_board) {
                    id
                } else {
                    self.tab_tree.add_tab(
                        None,
                        title,
                        TabKind::Catalog {
                            board_code: clean_board,
                            site: "4chan".to_string(),
                        },
                    )
                };
                self.tab_tree.select_tab(tab_id);
                self.switch_to_active_tab()
            }
            Message::OpenArchive { board_code } => {
                let clean_board = board_code.map(|b| b.trim_matches('/').to_lowercase());
                let title = if let Some(ref b) = clean_board {
                    format!("/{}/ - Archive", b)
                } else {
                    "Local Archive".to_string()
                };
                let tab_id = if let Some(id) = self.tab_tree.find_archive_tab(clean_board.as_deref()) {
                    id
                } else {
                    self.tab_tree.add_tab(
                        None,
                        title,
                        TabKind::Archive {
                            board_code: clean_board,
                        },
                    )
                };
                self.tab_tree.select_tab(tab_id);
                self.switch_to_active_tab()
            }
            Message::ArchiveThreadsLoaded { tab_id, result } => {
                self.is_refreshing = false;
                match result {
                    Ok((threads, boards)) => {
                        let state = self.tab_states.entry(tab_id).or_default();
                        state.archive_threads = Some(threads);
                        state.archive_boards = boards;
                        state.ensure_comment_contents();
                    }
                    Err(e) => {
                        tracing::error!(tab_id, error = %e, "Failed to load archive threads");
                    }
                }
                Task::none()
            }
            Message::ArchiveRescanComplete { tab_id, result } => {
                self.is_refreshing = false;
                let state = self.tab_states.entry(tab_id).or_default();
                state.is_scanning = false;
                match result {
                    Ok((report, threads, boards)) => {
                        state.archive_threads = Some(threads);
                        state.archive_boards = boards;
                        state.ensure_comment_contents();
                        state.scan_status_message = Some(format!(
                            "Scan complete: {} threads indexed in {:.2?}",
                            report.threads_found, report.duration
                        ));
                    }
                    Err(e) => {
                        tracing::error!(tab_id, error = %e, "Archive rescan failed");
                        state.scan_status_message = Some(format!("Scan error: {}", e));
                    }
                }
                Task::none()
            }
            Message::Catalog(cat_msg) => self.handle_catalog_message(cat_msg),
            Message::Archive(archive_msg) => self.handle_archive_message(archive_msg),
            Message::Board(board_msg) => self.handle_board_message(board_msg),
            Message::PostStream(post_stream_msg) => self.handle_post_stream_message(post_stream_msg),
            Message::SearchBar(search_msg) => self.handle_search_message(search_msg),
            Message::QuickReply(qr_msg) => self.handle_quick_reply_message(qr_msg),
            Message::MainWindowOpened(id) => {
                self.main_window_id = Some(id);
                Task::none()
            }
            Message::QuickReplyWindowOpened(id) => {
                self.quick_reply_window.detached_window_id = Some(id);
                iced::widget::operation::focus(Id::new(
                    crate::gui::components::quick_reply::QUICK_REPLY_COMMENT_INPUT_ID,
                ))
            }
            Message::WindowClosed(id) => {
                if Some(id) == self.main_window_id {
                    return iced::exit();
                }
                if Some(id) == self.quick_reply_window.detached_window_id {
                    self.quick_reply_window.detached_window_id = None;
                    if let Some(target_id) = self.quick_reply_target_tab_id() {
                        self.tab_states.entry(target_id).or_default().draft.is_open = false;
                    }
                    self.quick_reply_window.pinned_tab_id = None;
                }
                Task::none()
            }
            Message::FileDropped(path) => {
                if let Some(target_id) = self.quick_reply_target_tab_id() {
                    let is_open = self
                        .tab_states
                        .get(&target_id)
                        .map(|s| s.draft.is_open)
                        .unwrap_or(false);
                    if is_open || self.quick_reply_window.detached_window_id.is_some() {
                        let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                        draft.clipboard_image_png = None;
                        draft.file_path = Some(path);
                        draft.status_info = Some("✓ Attached dropped file".to_string());
                    }
                }
                Task::none()
            }
            Message::WindowResized {
                window_id,
                width,
                height,
            } => {
                if window_id.is_some() && window_id == self.quick_reply_window.detached_window_id {
                    let w = width.max(320.0);
                    let h = height.max(240.0);
                    self.quick_reply_window.width = w;
                    self.quick_reply_window.height = h;
                    if (self.settings.quick_reply_width - w).abs() > 0.5
                        || (self.settings.quick_reply_height - h).abs() > 0.5
                    {
                        self.settings.quick_reply_width = w;
                        self.settings.quick_reply_height = h;
                        let _ = self.settings.save();
                    }
                    return Task::none();
                }
                self.window_width = width;
                self.window_height = height;
                let sidebar_w = if self.sidebar_visible { self.settings.sidebar_width } else { 0.0 };
                let vp_w = (width - sidebar_w).max(400.0);
                let vp_h = (height - 80.0).max(300.0);
                for state in self.tab_states.values_mut() {
                    state.viewport_width = vp_w;
                    state.viewport_height = vp_h;
                }
                self.default_state.viewport_width = vp_w;
                self.default_state.viewport_height = vp_h;
                Task::none()
            }
        }
    }

    pub(crate) fn handle_catalog_message(&mut self, msg: crate::gui::components::catalog_view::CatalogMessage) -> Task<Message> {
        use crate::gui::components::catalog_view::CatalogMessage;
        match msg {
            CatalogMessage::OpenThread { board_code, thread_no, title } => {
                if self.current_modifiers.control() {
                    self.open_child_thread_tab_in_background(board_code, thread_no, title)
                } else {
                    self.open_child_thread_tab(board_code, thread_no, title)
                }
            }
            CatalogMessage::OpenThreadBackground { board_code, thread_no, title } => {
                self.open_child_thread_tab_in_background(board_code, thread_no, title)
            }
            CatalogMessage::SortChanged(sort) => {
                self.update(Message::CatalogSortChanged(sort))
            }
            CatalogMessage::FilterChanged(query) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.search_filter = query;
                    state.focused_idx = 0;
                    self.ensure_focused_item_visible(id);
                }
                Task::none()
            }
            CatalogMessage::ThreadFocused(idx) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.focused_idx = idx;
                }
                Task::none()
            }
            CatalogMessage::Refresh => {
                self.manual_refresh_active_tab()
            }
            CatalogMessage::BackToBoard => {
                if let Some(tab) = self.tab_tree.get_active_tab()
                    && let TabKind::Catalog { board_code, .. } = &tab.kind {
                        let b = board_code.clone();
                        let tab_id = if let Some(id) = self.tab_tree.find_board_tab(&b) {
                            id
                        } else {
                            self.tab_tree.add_tab(
                                None,
                                format!("/{}/ - Board", b),
                                TabKind::board(b.clone(), "4chan"),
                            )
                        };
                        self.tab_tree.select_tab(tab_id);
                        return self.switch_to_active_tab();
                    }
                Task::none()
            }
            CatalogMessage::ToggleQuickReply => {
                self.update(Message::CommandTriggered(
                    crate::model::command::AppCommand::ToggleQuickReply,
                ))
            }
        }
    }

    pub(crate) fn handle_archive_message(&mut self, msg: crate::gui::components::archive_view::ArchiveMessage) -> Task<Message> {
        use crate::gui::components::archive_view::ArchiveMessage;
        match msg {
            ArchiveMessage::OpenThread { board_code, thread_no, title } => {
                if self.current_modifiers.control() {
                    self.open_child_thread_tab_in_background(board_code, thread_no, title)
                } else {
                    self.open_child_thread_tab(board_code, thread_no, title)
                }
            }
            ArchiveMessage::OpenThreadBackground { board_code, thread_no, title } => {
                self.open_child_thread_tab_in_background(board_code, thread_no, title)
            }
            ArchiveMessage::DeleteThread { board_code, thread_no } => {
                let store = crate::model::archive_store::ArchiveStore::new(&self.settings.storage_directory);
                store.delete_thread(&board_code, thread_no);
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(ref mut threads) = state.archive_threads {
                        threads.retain(|t| !(t.board == board_code && t.thread_no == thread_no));
                    }
                    state.scan_status_message = Some(format!("Deleted /{}/#{} and local files", board_code, thread_no));
                }
                Task::none()
            }
            ArchiveMessage::FilterChanged(q) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.search_filter = q;
                }
                Task::none()
            }
            ArchiveMessage::ToggleFullMediaOnly => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.archive_full_media_only = !state.archive_full_media_only;
                    state.focused_idx = 0;
                }
                Task::none()
            }
            ArchiveMessage::ToggleBoardPicker => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.archive_board_picker_open = !state.archive_board_picker_open;
                    if state.archive_board_picker_open {
                        let mut options = vec!["All Boards".to_string()];
                        for b in &state.archive_boards {
                            options.push(b.trim_start_matches('/').to_string());
                        }
                        let current_display = if let Some(tab) = self.tab_tree.get_active_tab() {
                            if let TabKind::Archive { board_code } = &tab.kind {
                                board_code.as_ref().map(|b| b.trim_start_matches('/').to_string()).unwrap_or_else(|| "All Boards".to_string())
                            } else {
                                "All Boards".to_string()
                            }
                        } else {
                            "All Boards".to_string()
                        };
                        state.archive_board_picker_idx = options.iter().position(|o| o == &current_display).unwrap_or(0);
                    }
                }
                Task::none()
            }
            ArchiveMessage::CloseBoardPicker => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.archive_board_picker_open = false;
                }
                Task::none()
            }
            ArchiveMessage::BoardSelected(selected) => {
                let board_code = if selected == "All Boards" {
                    None
                } else {
                    Some(selected.trim_start_matches('/').to_lowercase())
                };
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.archive_board_picker_open = false;
                    if let Some(node) = self.tab_tree.nodes.get_mut(&id) {
                        node.kind = TabKind::Archive { board_code: board_code.clone() };
                        node.title = if let Some(ref b) = board_code {
                            format!("/{}/ - Archive", b)
                        } else {
                            "Local Archive".to_string()
                        };
                    }
                    let state = self.tab_states.entry(id).or_default();
                    state.archive_threads = None;
                    self.is_refreshing = true;
                    return crate::gui::app::tasks::fetch_archive_threads(id, board_code, self.settings.storage_directory.clone());
                }
                Task::none()
            }
            ArchiveMessage::RescanArchive => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let board_code = if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Archive { board_code } = &tab.kind {
                            board_code.clone()
                    } else {
                        None
                    };
                    let state = self.tab_states.entry(id).or_default();
                    state.is_scanning = true;
                    state.scan_status_message = Some("Scanning archive directory...".to_string());
                    return crate::gui::app::tasks::rescan_archive_task(id, board_code, self.settings.storage_directory.clone(), false);
                }
                Task::none()
            }
            ArchiveMessage::RebuildDatabase => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let board_code = if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::Archive { board_code } = &tab.kind {
                            board_code.clone()
                    } else {
                        None
                    };
                    let state = self.tab_states.entry(id).or_default();
                    state.is_scanning = true;
                    state.scan_status_message = Some("Rebuilding archive database...".to_string());
                    return crate::gui::app::tasks::rescan_archive_task(id, board_code, self.settings.storage_directory.clone(), true);
                }
                Task::none()
            }
            ArchiveMessage::ThreadFocused(idx) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.focused_idx = idx;
                    state.ensure_comment_content_at(idx);
                }
                Task::none()
            }
            ArchiveMessage::ToggleExpandMedia(thread_no) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(record) = state.archive_threads.as_ref().and_then(|t| t.iter().find(|r| r.thread_no == thread_no)) {
                        let post = record.to_op_post();
                        let board_code = record.board.clone();
                        return self.toggle_media_for_post(id, post, thread_no, board_code);
                    }
                }
                Task::none()
            }
            ArchiveMessage::ToggleExpandComment(thread_no) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.toggle_comment_expansion(thread_no);
                    state.ensure_comment_content_for_post_no(thread_no);
                }
                Task::none()
            }
            ArchiveMessage::CommentAction { path, thread_no, action } => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let active_kind = self.tab_tree.get_active_tab().map(|t| t.kind.clone());
                    let outcome = {
                        let state = self.tab_states.entry(id).or_default();
                        state.apply_comment_action(active_kind.as_ref(), path, thread_no, action)
                    };
                    match outcome {
                        crate::gui::app::state::CommentInteractionOutcome::QuoteClicked(
                            crate::model::api::post::QuoteTarget::Url(url),
                        ) => {
                            let _ = crate::gui::video::open_native_player(&url);
                        }
                        crate::gui::app::state::CommentInteractionOutcome::ScrollDelta(delta) => {
                            return scroll_by(
                                Id::new(crate::gui::components::archive_view::ARCHIVE_SCROLLABLE_ID),
                                AbsoluteOffset { x: 0.0, y: delta },
                                iced::widget::operation::Animation::Instant,
                            );
                        }
                        _ => {}
                    }
                }
                Task::none()
            }
            ArchiveMessage::Scrolled(viewport) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.scroll_y = viewport.absolute_offset().y;
                    state.viewport_y = viewport.bounds.y;
                    state.viewport_height = viewport.bounds.height;
                    state.viewport_width = viewport.bounds.width;
                    state.content_height = viewport.content.height;
                    state.ensure_comment_contents_for_scroll();
                }
                Task::none()
            }
        }
    }

    pub(crate) fn trigger_tab_blink(&mut self, tab_id: crate::model::tab::TabId) {
        self.tab_blink = Some(crate::gui::app::TabBlinkState {
            tab_id,
            start_time: std::time::Instant::now(),
        });
    }

    pub(crate) fn open_child_thread_tab_in_background(
        &mut self,
        board_code: String,
        thread_no: u64,
        title: String,
    ) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();

        if let Some(existing_id) = self.tab_tree.find_thread_tab(&clean_board, thread_no) {
            self.trigger_tab_blink(existing_id);
            Task::none()
        } else {
            let parent_id = self.tab_tree.active_tab_id;
            let tab_id = self.tab_tree.add_tab_unfocused(
                parent_id,
                title,
                TabKind::thread(clean_board.clone(), thread_no, "".to_string(), "4chan".to_string()),
            );
            let storage_dir = self.settings.storage_directory.clone();
            crate::gui::app::tasks::fetch_thread(tab_id, &clean_board, thread_no, storage_dir)
        }
    }
}
