use std::path::PathBuf;
use iced::widget::operation::focus;
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::IcedApp;
use crate::gui::components::quick_reply::{
    QuickReplyMessage, QUICK_REPLY_CAPTCHA_INPUT_ID, QUICK_REPLY_CAPTCHA_SOLVER_FOCUS_ID,
    QUICK_REPLY_COMMENT_INPUT_ID,
};
use crate::model::api::client::ChanClient;
use crate::model::api::endpoint::ChanSite;
use crate::model::api::posting::{DeletePostRequest, PostSubmissionRequest};
use crate::model::archive_store::ArchiveStore;
use crate::model::tab::{TabId, TabKind};

impl IcedApp {
    /// Returns the tab ID currently targeted by the Quick Reply composer
    /// (either the pinned tab if valid, or the active tab).
    pub fn quick_reply_target_tab_id(&self) -> Option<TabId> {
        self.quick_reply_window
            .pinned_tab_id
            .filter(|id| self.tab_tree.nodes.contains_key(id))
            .or(self.tab_tree.active_tab_id)
    }

    /// Loads persisted `(You)` post numbers and passwords from `archive.db` into `TabSession`
    /// and synchronizes `unread_you_count` onto the `TabNode`.
    pub(crate) fn load_you_posts_for_tab(&mut self, tab_id: TabId) {
        let Some(kind) = self.tab_tree.nodes.get(&tab_id).map(|n| n.kind.clone()) else {
            return;
        };
        let store = ArchiveStore::new(&self.settings.storage_directory);
        let mut you_map = std::collections::HashMap::new();
        match &kind {
            TabKind::Thread {
                board_code,
                thread_no,
                ..
            } => {
                you_map.extend(store.get_user_posts_for_board(board_code));
                you_map.extend(store.get_user_posts_for_thread(board_code, *thread_no));
            }
            TabKind::Board { board_code, .. } | TabKind::Catalog { board_code, .. } => {
                you_map.extend(store.get_user_posts_for_board(board_code));
            }
            TabKind::Container => {
                for child in self.tab_tree.collect_child_threads(tab_id) {
                    you_map.extend(store.get_user_posts_for_board(&child.board_code));
                }
            }
            _ => {}
        }

        let unread_you = {
            let state = self.tab_states.entry(tab_id).or_default();
            let changed = state.you_posts != you_map;
            state.you_posts = you_map;
            state.recalculate_unread_you_count();
            if changed && !state.comment_contents.is_empty() {
                state.rebuild_comment_contents();
            }
            state.unread_you_count
        };

        if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
            node.unread_you_count = unread_you;
        }
    }

    /// Resolves `(board_code, Option<thread_no>)` for posting on `tab_id`.
    pub(crate) fn resolve_posting_target(&self, tab_id: TabId) -> Option<(String, Option<u64>)> {
        let node = self.tab_tree.nodes.get(&tab_id)?;
        match &node.kind {
            TabKind::Thread {
                board_code,
                thread_no,
                ..
            } => Some((board_code.clone(), Some(*thread_no))),
            TabKind::Board { board_code, .. } | TabKind::Catalog { board_code, .. } => {
                Some((board_code.clone(), None))
            }
            TabKind::Container => {
                if let Some(state) = self.tab_states.get(&tab_id)
                    && let Some(item) = state
                        .merged_posts
                        .get(state.focused_idx)
                        .or_else(|| state.merged_posts.first())
                {
                    return Some((item.board_code.clone(), Some(item.thread_no)));
                }
                let children = self.tab_tree.collect_child_threads(tab_id);
                children
                    .first()
                    .map(|c| (c.board_code.clone(), Some(c.thread_no)))
            }
            _ => None,
        }
    }

    /// Ensures the target tab's `PostDraft` is initialized with the default post name
    /// and its multi-line comment editor buffer is synchronized.
    /// Does not automatically load a captcha (captcha is loaded only on explicit user click or keybind).
    pub(crate) fn prepare_quick_reply_for_tab(&mut self, tab_id: TabId) -> Task<Message> {
        if self.resolve_posting_target(tab_id).is_none() {
            return Task::none();
        }
        let default_name = self.settings.default_post_name.clone();
        let state = self.tab_states.entry(tab_id).or_default();
        if state.draft.name.is_empty() && !default_name.is_empty() {
            state.draft.name = default_name;
        }
        state.sync_draft_comment_editor();
        Task::none()
    }

    /// Opens the detached Quick Reply window if `self.settings.quick_reply_detached` is set
    /// (or raises & focuses the existing detached window if already open), and focuses the comment editor.
    pub(crate) fn ensure_quick_reply_window_and_focus(&mut self) -> Task<Message> {
        let focus_editor = focus(Id::new(QUICK_REPLY_COMMENT_INPUT_ID));
        if let Some(win_id) = self.quick_reply_window.detached_window_id {
            return Task::batch(vec![iced::window::gain_focus(win_id), focus_editor]);
        }
        if self.settings.quick_reply_detached {
            let open_win = self.open_detached_quick_reply_window();
            return Task::batch(vec![open_win, focus_editor]);
        }
        focus_editor
    }

    pub(crate) fn open_detached_quick_reply_window(&mut self) -> Task<Message> {
        if let Some(win_id) = self.quick_reply_window.detached_window_id {
            return iced::window::gain_focus(win_id);
        }
        self.quick_reply_window.width = self.settings.quick_reply_width.max(320.0);
        self.quick_reply_window.height = self.settings.quick_reply_height.max(240.0);
        let level = if self.quick_reply_window.always_on_top {
            iced::window::Level::AlwaysOnTop
        } else {
            iced::window::Level::Normal
        };
        let (win_id, open_task) = iced::window::open(iced::window::Settings {
            size: iced::Size::new(
                self.quick_reply_window.width,
                self.quick_reply_window.height,
            ),
            min_size: Some(iced::Size::new(320.0, 240.0)),
            level,
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: "rschan,post".to_string(),
                override_redirect: false,
            },
            ..Default::default()
        });
        self.quick_reply_window.detached_window_id = Some(win_id);
        open_task.map(Message::QuickReplyWindowOpened)
    }

    pub(crate) fn set_captcha_focus_for_tab(&mut self, tab_id: TabId, focused: bool) -> Task<Message> {
        if !focused {
            let state = self.tab_states.entry(tab_id).or_default();
            state.draft.captcha_focused = false;
            state.draft.preview_mode = false;
            state.sync_draft_comment_editor();
            return focus(Id::new(QUICK_REPLY_COMMENT_INPUT_ID));
        }

        let (needs_load, is_legacy_text) = {
            let state = self.tab_states.entry(tab_id).or_default();
            let needs_load =
                state.draft.captcha_challenge.is_none() && !state.draft.is_loading_captcha;
            let is_legacy_text = state
                .draft
                .captcha_challenge
                .as_ref()
                .map(|c| c.tasks.is_empty() && !c.is_noop())
                .unwrap_or(false);
            if !needs_load {
                state.draft.captcha_focused = true;
            }
            (needs_load, is_legacy_text)
        };

        if needs_load {
            return self.handle_quick_reply_message(QuickReplyMessage::LoadCaptcha);
        }

        if is_legacy_text {
            focus(Id::new(QUICK_REPLY_CAPTCHA_INPUT_ID))
        } else {
            // Focus a non-text sentinel ID so all TextInput/TextEditor widgets unfocus,
            // allowing 1-9, h/j/k/l/arrows, Backspace, Space, Enter, and 'i' to operate the CAPTCHA solver.
            focus(Id::new(QUICK_REPLY_CAPTCHA_SOLVER_FOCUS_ID))
        }
    }

    pub(crate) fn toggle_post_you_on_tab(&mut self, tab_id: TabId, post_no: u64) {
        let Some((board_code, thread_no_opt)) = self.resolve_posting_target(tab_id) else {
            return;
        };
        let thread_no = thread_no_opt.unwrap_or(post_no);
        let store = ArchiveStore::new(&self.settings.storage_directory);
        let default_pwd = self.settings.deletion_password.clone();
        let is_now_you = store.toggle_user_post(&board_code, thread_no, post_no, &default_pwd);

        let unread_you = {
            let state = self.tab_states.entry(tab_id).or_default();
            if is_now_you {
                state.you_posts.insert(post_no, default_pwd);
            } else {
                state.you_posts.remove(&post_no);
                if state
                    .delete_confirm
                    .as_ref()
                    .map(|d| d.post_no == post_no)
                    .unwrap_or(false)
                {
                    state.delete_confirm = None;
                }
            }
            state.recalculate_unread_you_count();
            state.rebuild_comment_contents();
            state.unread_you_count
        };

        if let Some(node) = self.tab_tree.nodes.get_mut(&tab_id) {
            node.unread_you_count = unread_you;
        }
    }

    pub(crate) fn handle_quick_reply_message(&mut self, msg: QuickReplyMessage) -> Task<Message> {
        let Some(target_id) = self.quick_reply_target_tab_id() else {
            return Task::none();
        };

        match msg {
            QuickReplyMessage::Open => {
                if self.resolve_posting_target(target_id).is_none() {
                    return Task::none();
                }
                {
                    let state = self.tab_states.entry(target_id).or_default();
                    state.draft.is_open = true;
                    state.draft.is_collapsed = false;
                    state.draft.captcha_focused = false;
                }
                let prep_task = self.prepare_quick_reply_for_tab(target_id);
                let focus_task = self.ensure_quick_reply_window_and_focus();
                Task::batch(vec![prep_task, focus_task])
            }
            QuickReplyMessage::ToggleOpen => {
                if self.resolve_posting_target(target_id).is_none() {
                    return Task::none();
                }
                let default_name = self.settings.default_post_name.clone();
                let is_now_open = self
                    .tab_states
                    .entry(target_id)
                    .or_default()
                    .toggle_quick_reply(&default_name);
                if is_now_open {
                    self.tab_states
                        .entry(target_id)
                        .or_default()
                        .draft
                        .captcha_focused = false;
                    let prep_task = self.prepare_quick_reply_for_tab(target_id);
                    let focus_task = self.ensure_quick_reply_window_and_focus();
                    Task::batch(vec![prep_task, focus_task])
                } else {
                    if let Some(win_id) = self.quick_reply_window.detached_window_id.take() {
                        self.quick_reply_window.pinned_tab_id = None;
                        return iced::window::close(win_id);
                    }
                    Task::none()
                }
            }
            QuickReplyMessage::Close => {
                let state = self.tab_states.entry(target_id).or_default();
                state.draft.is_open = false;
                state.draft.captcha_focused = false;
                if let Some(win_id) = self.quick_reply_window.detached_window_id.take() {
                    self.quick_reply_window.pinned_tab_id = None;
                    return iced::window::close(win_id);
                }
                Task::none()
            }
            QuickReplyMessage::ToggleCollapse => {
                let state = self.tab_states.entry(target_id).or_default();
                state.draft.is_collapsed = !state.draft.is_collapsed;
                Task::none()
            }
            QuickReplyMessage::TogglePreviewMode => {
                let is_edit = {
                    let state = self.tab_states.entry(target_id).or_default();
                    state.draft.preview_mode = !state.draft.preview_mode;
                    if !state.draft.preview_mode {
                        state.sync_draft_comment_editor();
                    }
                    !state.draft.preview_mode
                };
                if is_edit {
                    focus(Id::new(QUICK_REPLY_COMMENT_INPUT_ID))
                } else {
                    Task::none()
                }
            }
            QuickReplyMessage::SetPreviewMode(preview) => {
                let is_edit = {
                    let state = self.tab_states.entry(target_id).or_default();
                    state.draft.preview_mode = preview;
                    if !state.draft.preview_mode {
                        state.sync_draft_comment_editor();
                    }
                    !state.draft.preview_mode
                };
                if is_edit {
                    focus(Id::new(QUICK_REPLY_COMMENT_INPUT_ID))
                } else {
                    Task::none()
                }
            }
            QuickReplyMessage::NameChanged(val) => {
                self.tab_states.entry(target_id).or_default().draft.name = val;
                Task::none()
            }
            QuickReplyMessage::OptionsChanged(val) => {
                self.tab_states.entry(target_id).or_default().draft.options = val;
                Task::none()
            }
            QuickReplyMessage::ToggleSage => {
                self.tab_states
                    .entry(target_id)
                    .or_default()
                    .draft
                    .toggle_sage();
                Task::none()
            }
            QuickReplyMessage::SubjectChanged(val) => {
                self.tab_states.entry(target_id).or_default().draft.subject = val;
                Task::none()
            }
            QuickReplyMessage::ToggleShowSubject => {
                let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                draft.show_subject = !draft.show_subject;
                Task::none()
            }
            QuickReplyMessage::CommentChanged(val) => {
                let state = self.tab_states.entry(target_id).or_default();
                state.draft.comment = val;
                state.sync_draft_comment_editor();
                Task::none()
            }
            QuickReplyMessage::CommentEditorAction(action) => {
                let state = self.tab_states.entry(target_id).or_default();
                state.apply_draft_comment_action(action);
                Task::none()
            }
            QuickReplyMessage::AppendCommentNewline => {
                let state = self.tab_states.entry(target_id).or_default();
                state.draft.comment.push('\n');
                state.draft.preview_mode = false;
                state.sync_draft_comment_editor();
                focus(Id::new(QUICK_REPLY_COMMENT_INPUT_ID))
            }
            QuickReplyMessage::QuotePost(post_no) => {
                if self.resolve_posting_target(target_id).is_none() {
                    return Task::none();
                }
                let default_name = self.settings.default_post_name.clone();
                {
                    let state = self.tab_states.entry(target_id).or_default();
                    state.quote_post_into_draft(post_no, None, &default_name);
                    state.draft.captcha_focused = false;
                    state.sync_draft_comment_editor();
                }
                let prep_task = self.prepare_quick_reply_for_tab(target_id);
                let focus_task = self.ensure_quick_reply_window_and_focus();
                Task::batch(vec![prep_task, focus_task])
            }
            QuickReplyMessage::FilePathChanged(path_str) => {
                let trimmed = path_str.trim();
                let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                draft.clipboard_image_png = None;
                if trimmed.is_empty() {
                    draft.file_path = None;
                } else {
                    draft.file_path = Some(PathBuf::from(trimmed));
                }
                Task::none()
            }
            QuickReplyMessage::BrowseFile => Task::perform(
                async move {
                    tokio::task::spawn_blocking(pick_file_native_dialog)
                        .await
                        .ok()
                        .flatten()
                },
                |path_opt| Message::QuickReply(QuickReplyMessage::FilePicked(path_opt)),
            ),
            QuickReplyMessage::FilePicked(path_opt) => {
                if let Some(p) = path_opt {
                    let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                    draft.clipboard_image_png = None;
                    draft.file_path = Some(p);
                }
                Task::none()
            }
            QuickReplyMessage::ClearAttachment => {
                let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                draft.file_path = None;
                draft.clipboard_image_png = None;
                Task::none()
            }
            QuickReplyMessage::ToggleSpoiler(val) => {
                self.tab_states.entry(target_id).or_default().draft.spoiler = val;
                Task::none()
            }
            QuickReplyMessage::ToggleRandomizeFilename(val) => {
                self.tab_states
                    .entry(target_id)
                    .or_default()
                    .draft
                    .randomize_filename = val;
                Task::none()
            }
            QuickReplyMessage::PasteClipboardImage => {
                if let Some(iced::clipboard::Content::Image(ref img)) = self.last_clipboard_content
                    && let Ok((png_bytes, path)) = encode_clipboard_image(img)
                {
                    let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                    draft.clipboard_image_png = Some(png_bytes);
                    draft.file_path = Some(path);
                    draft.status_info = Some("✓ Attached image from clipboard".to_string());
                    return Task::none();
                }
                iced::clipboard::read(iced::clipboard::Kind::Image).map(|res| {
                    if let Ok(content_arc) = res
                        && let iced::clipboard::Content::Image(ref img) = *content_arc
                        && let Ok((_png, path)) = encode_clipboard_image(img)
                    {
                        return Message::QuickReply(QuickReplyMessage::FilePicked(Some(path)));
                    }
                    Message::AnimationTick
                })
            }
            QuickReplyMessage::PasteOrAttachClipboard => {
                if let Some(ref content) = self.last_clipboard_content {
                    return match content {
                        iced::clipboard::Content::Image(_) => {
                            self.handle_quick_reply_message(QuickReplyMessage::PasteClipboardImage)
                        }
                        _ => Task::none(),
                    };
                }
                iced::clipboard::read(iced::clipboard::Kind::Text).map(|res| {
                    let txt = res.ok().and_then(|c| match &*c {
                        iced::clipboard::Content::Text(s) if !s.is_empty() => Some(s.clone()),
                        _ => None,
                    });
                    Message::QuickReply(QuickReplyMessage::ClipboardTextCheckedForPaste(txt))
                })
            }
            QuickReplyMessage::ClipboardTextCheckedForPaste(txt_opt) => {
                if txt_opt.is_none() {
                    return self.handle_quick_reply_message(QuickReplyMessage::PasteClipboardImage);
                }
                Task::none()
            }
            QuickReplyMessage::SetCaptchaFocus(focused) => {
                self.set_captcha_focus_for_tab(target_id, focused)
            }
            QuickReplyMessage::ToggleCaptchaFocus => {
                let is_currently_focused = self
                    .tab_states
                    .get(&target_id)
                    .map(|s| s.draft.captcha_focused)
                    .unwrap_or(false);
                self.set_captcha_focus_for_tab(target_id, !is_currently_focused)
            }
            QuickReplyMessage::CaptchaPrevTask => {
                let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                draft.active_captcha_task_idx = draft.active_captcha_task_idx.saturating_sub(1);
                draft.focused_captcha_item_idx = draft
                    .captcha_task_selections
                    .get(draft.active_captcha_task_idx)
                    .copied()
                    .flatten()
                    .unwrap_or(0);
                Task::none()
            }
            QuickReplyMessage::CaptchaNextTask => {
                let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                if let Some(ch) = &draft.captcha_challenge
                    && !ch.tasks.is_empty()
                {
                    draft.active_captcha_task_idx =
                        (draft.active_captcha_task_idx + 1).min(ch.tasks.len() - 1);
                    draft.focused_captcha_item_idx = draft
                        .captcha_task_selections
                        .get(draft.active_captcha_task_idx)
                        .copied()
                        .flatten()
                        .unwrap_or(0);
                }
                Task::none()
            }
            QuickReplyMessage::CaptchaMoveFocus { dx, dy } => {
                let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                if let Some(ch) = &draft.captcha_challenge {
                    if !ch.tasks.is_empty() {
                        let task_idx = draft
                            .active_captcha_task_idx
                            .min(ch.tasks.len().saturating_sub(1));
                        let num_items = ch.tasks[task_idx].items_png.len();
                        if num_items > 0 {
                            let cols = if num_items <= 4 { 2i32 } else { 3i32 };
                            let cur = draft.focused_captcha_item_idx.min(num_items - 1) as i32;
                            let next =
                                (cur + dx + dy * cols).clamp(0, num_items as i32 - 1) as usize;
                            draft.focused_captcha_item_idx = next;
                        }
                    } else {
                        let max_slide =
                            (ch.bg_width.saturating_sub(ch.img_width) as f32).max(50.0);
                        draft.captcha_slider_offset =
                            (draft.captcha_slider_offset + (dx as f32) * 5.0).clamp(0.0, max_slide);
                    }
                }
                Task::none()
            }
            QuickReplyMessage::CaptchaActivateFocused => {
                let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                let task_idx = draft.active_captcha_task_idx;
                let item_idx = draft.focused_captcha_item_idx;
                draft.select_captcha_task_item(task_idx, item_idx);
                Task::none()
            }
            QuickReplyMessage::LoadCaptcha => {
                let Some((board_code, thread_no_opt)) = self.resolve_posting_target(target_id)
                else {
                    return Task::none();
                };
                // Enforce 30-second reload cooldown when a valid (non-expired) CAPTCHA is already loaded
                let now = std::time::Instant::now();
                let cooldown_rem = {
                    let state = self.tab_states.entry(target_id).or_default();
                    if state.draft.captcha_challenge.is_some()
                        && !state.draft.is_captcha_expired(now)
                    {
                        state.draft.captcha_reload_cooldown_remaining(now)
                    } else {
                        0
                    }
                };
                if cooldown_rem > 0 {
                    {
                        let state = self.tab_states.entry(target_id).or_default();
                        state.draft.status_info = Some(format!(
                            "⏳ Wait {}s before reloading CAPTCHA (continuing current challenge).",
                            cooldown_rem
                        ));
                    }
                    return self.set_captcha_focus_for_tab(target_id, true);
                }

                let thread_no = thread_no_opt.unwrap_or(0);
                {
                    let state = self.tab_states.entry(target_id).or_default();
                    state.draft.is_loading_captcha = true;
                    state.draft.status_error = None;
                }
                let cookie_header = self.cookie_store.cookie_header_value();
                let ticket = self.cookie_store.captcha_ticket.clone();
                let ua = self.settings.user_agent.clone();
                let tab_id = target_id;
                Task::perform(
                    async move {
                        let client = ChanClient::new(ChanSite::four_chan());
                        client
                            .fetch_captcha_with_ticket(
                                &board_code,
                                thread_no,
                                ticket.as_deref(),
                                &ua,
                                cookie_header.as_deref(),
                            )
                            .await
                    },
                    move |result| {
                        Message::QuickReply(QuickReplyMessage::CaptchaLoaded { tab_id, result })
                    },
                )
            }
            QuickReplyMessage::CaptchaLoaded { tab_id, result } => {
                match result {
                    Ok(challenge) => {
                        self.cookie_store.update_captcha_ticket(
                            challenge.ticket.as_deref(),
                            challenge.remove_ticket,
                        );
                        if !challenge.set_cookies.is_empty() {
                            self.cookie_store
                                .ingest_response_cookies(&challenge.set_cookies, true);
                        }
                        let _ = self.cookie_store.save();
                        self.settings_modal.sync_cookies(&self.cookie_store);

                        if let Some(cd_msg) = challenge.cooldown_msg.clone() {
                            let wait_secs = challenge.cooldown_secs;
                            let has_ticket = self.cookie_store.captcha_ticket.is_some();
                            let ticket_note = if has_ticket {
                                "ticket saved"
                            } else {
                                "no ticket"
                            };
                            let state = self.tab_states.entry(tab_id).or_default();
                            state.draft.is_loading_captcha = false;
                            state.draft.captcha_challenge = None;
                            state.draft.captcha_loaded_at = None;
                            if wait_secs > 0 {
                                state.draft.status_error = Some(format!(
                                    "⏳ {} (waiting {}s — {}, auto-retrying...)",
                                    cd_msg, wait_secs, ticket_note
                                ));
                                return Task::perform(
                                    async move {
                                        tokio::time::sleep(std::time::Duration::from_secs(
                                            wait_secs + 1,
                                        ))
                                        .await;
                                    },
                                    |_| Message::QuickReply(QuickReplyMessage::LoadCaptcha),
                                );
                            } else {
                                state.draft.status_error = Some(format!(
                                    "⏳ {} ({} — wait ~60s and click Load CAPTCHA, or verify email)",
                                    cd_msg, ticket_note
                                ));
                                return Task::none();
                            }
                        }

                        let _ = self
                            .quick_reply_window
                            .get_or_build_captcha_handles(&challenge);
                        {
                            let state = self.tab_states.entry(tab_id).or_default();
                            state.draft.is_loading_captcha = false;
                            state.draft.status_error = None;
                            state.draft.status_info = None;
                            state.draft.captcha_task_selections =
                                vec![None; challenge.tasks.len()];
                            state.draft.captcha_challenge = Some(challenge);
                            state.draft.captcha_loaded_at = Some(std::time::Instant::now());
                            state.draft.active_captcha_task_idx = 0;
                            state.draft.focused_captcha_item_idx = 0;
                            state.draft.captcha_response.clear();
                            state.draft.captcha_slider_offset = 0.0;
                        }
                        return self.set_captcha_focus_for_tab(tab_id, true);
                    }
                    Err(err) => {
                        let state = self.tab_states.entry(tab_id).or_default();
                        state.draft.is_loading_captcha = false;
                        state.draft.status_error = Some(format!("Captcha: {}", err));
                    }
                }
                Task::none()
            }
            QuickReplyMessage::CaptchaTaskItemClicked { task_idx, item_idx } => {
                self.tab_states
                    .entry(target_id)
                    .or_default()
                    .draft
                    .select_captcha_task_item(task_idx, item_idx);
                Task::none()
            }
            QuickReplyMessage::CaptchaResponseChanged(val) => {
                self.tab_states
                    .entry(target_id)
                    .or_default()
                    .draft
                    .captcha_response = val;
                Task::none()
            }
            QuickReplyMessage::CaptchaSliderChanged(val) => {
                self.tab_states
                    .entry(target_id)
                    .or_default()
                    .draft
                    .captcha_slider_offset = val.max(0.0);
                Task::none()
            }
            QuickReplyMessage::Submit => {
                let Some((board_code, thread_no_opt)) = self.resolve_posting_target(target_id)
                else {
                    return Task::none();
                };
                let is_new_thread = thread_no_opt.is_none();
                let resto = thread_no_opt.unwrap_or(0);
                let pwd = self.settings.deletion_password.clone();

                let (req, subject_copy, comment_copy) = {
                    let state = self.tab_states.entry(target_id).or_default();
                    let draft = &mut state.draft;
                    if draft.is_submitting {
                        return Task::none();
                    }
                    if draft.comment.trim().is_empty()
                        && draft.file_path.is_none()
                        && draft.clipboard_image_png.is_none()
                    {
                        draft.status_error =
                            Some("Please enter a comment or attach a file.".to_string());
                        return Task::none();
                    }
                    if is_new_thread
                        && draft.file_path.is_none()
                        && draft.clipboard_image_png.is_none()
                    {
                        draft.status_error =
                            Some("New threads require a file attachment.".to_string());
                        return Task::none();
                    }
                    let challenge_id = draft
                        .captcha_challenge
                        .as_ref()
                        .map(|c| c.challenge.clone())
                        .unwrap_or_default();
                    let subject_val = if is_new_thread || draft.show_subject {
                        draft.subject.clone()
                    } else {
                        String::new()
                    };
                    let req = PostSubmissionRequest {
                        board: board_code.trim_matches('/').to_string(),
                        resto,
                        name: draft.name.clone(),
                        options: draft.options.clone(),
                        subject: subject_val.clone(),
                        comment: draft.comment.clone(),
                        password: pwd.clone(),
                        spoiler: draft.spoiler,
                        randomize_filename: draft.randomize_filename,
                        file_path: draft.file_path.clone(),
                        clipboard_image_png: draft.clipboard_image_png.clone(),
                        captcha_challenge: challenge_id,
                        captcha_response: draft.captcha_response.clone(),
                    };
                    let comment_val = draft.comment.clone();
                    draft.is_submitting = true;
                    draft.status_error = None;
                    draft.status_info = None;
                    (req, subject_val, comment_val)
                };

                let cookie_header = self.cookie_store.cookie_header_value();
                let ua = self.settings.user_agent.clone();
                let tab_id = target_id;
                Task::perform(
                    async move {
                        let client = ChanClient::new(ChanSite::four_chan());
                        client
                            .submit_post(&req, &ua, cookie_header.as_deref())
                            .await
                    },
                    move |result| {
                        Message::QuickReply(QuickReplyMessage::PostSubmitted {
                            tab_id,
                            is_new_thread,
                            password: pwd,
                            subject: subject_copy,
                            comment: comment_copy,
                            result,
                        })
                    },
                )
            }
            QuickReplyMessage::PostSubmitted {
                tab_id,
                is_new_thread,
                password,
                subject,
                comment,
                result,
            } => {
                match result {
                    Ok(outcome) => {
                        if !outcome.set_cookies.is_empty() {
                            self.cookie_store
                                .ingest_set_cookie_headers(&outcome.set_cookies);
                            let _ = self.cookie_store.save();
                            self.settings_modal.sync_cookies(&self.cookie_store);
                        }

                        if outcome.post_no > 0 {
                            let store = ArchiveStore::new(&self.settings.storage_directory);
                            let t_no = if outcome.thread_no > 0 {
                                outcome.thread_no
                            } else {
                                outcome.post_no
                            };
                            store.record_user_post(
                                &outcome.board,
                                t_no,
                                outcome.post_no,
                                &password,
                            );
                        }

                        let is_pinned = self.quick_reply_window.pinned_tab_id.is_some();
                        {
                            let state = self.tab_states.entry(tab_id).or_default();
                            if outcome.post_no > 0 {
                                state.you_posts.insert(outcome.post_no, password);
                                state.rebuild_comment_contents();
                            }
                            state.draft.clear_after_submit();
                            state.draft.is_open = is_pinned;
                            state.sync_draft_comment_editor();
                            state.draft.status_info = if outcome.post_no > 0 {
                                Some(format!("✓ Posted #{}!", outcome.post_no))
                            } else {
                                Some("✓ Post submitted!".to_string())
                            };
                        }

                        let mut post_tasks = Vec::new();
                        if !is_pinned
                            && let Some(win_id) = self.quick_reply_window.detached_window_id.take()
                        {
                            post_tasks.push(iced::window::close(win_id));
                        }

                        if is_new_thread && outcome.thread_no > 0 {
                            let clean_sub = subject.trim();
                            let title = if !clean_sub.is_empty() {
                                format!("/{}/ - {}", outcome.board, clean_sub)
                            } else if !comment.trim().is_empty() {
                                let preview: String = comment.trim().chars().take(36).collect();
                                format!("/{}/ - {}", outcome.board, preview)
                            } else {
                                format!("/{}/ - #{}", outcome.board, outcome.thread_no)
                            };
                            post_tasks.push(self.open_child_thread_tab(
                                outcome.board,
                                outcome.thread_no,
                                title,
                            ));
                        } else {
                            post_tasks.push(self.manual_refresh_active_tab());
                        }
                        return Task::batch(post_tasks);
                    }
                    Err(err) => {
                        let state = self.tab_states.entry(tab_id).or_default();
                        state.draft.is_submitting = false;
                        state.draft.status_error = Some(err);
                        Task::none()
                    }
                }
            }
            QuickReplyMessage::StartDragHeader => {
                let is_collapsed = self
                    .tab_states
                    .get(&target_id)
                    .map(|s| s.draft.is_collapsed)
                    .unwrap_or(false);
                let effective_h = if is_collapsed {
                    42.0
                } else {
                    self.quick_reply_window
                        .rendered_height()
                        .max(self.quick_reply_window.height)
                };
                let (rx, ry) = self.quick_reply_window.resolved_position_with_height(
                    self.window_width,
                    self.window_height,
                    effective_h,
                );
                self.quick_reply_window.is_dragging = true;
                self.quick_reply_window.is_resizing = false;
                self.quick_reply_window.drag_anchor_cursor =
                    self.quick_reply_window.last_cursor_pos;
                self.quick_reply_window.drag_anchor_rect = Some((
                    rx,
                    ry,
                    self.quick_reply_window.width,
                    effective_h,
                ));
                Task::none()
            }
            QuickReplyMessage::StartResizePanel => {
                let effective_h = self
                    .quick_reply_window
                    .rendered_height()
                    .max(self.quick_reply_window.height);
                let (rx, ry) = self.quick_reply_window.resolved_position_with_height(
                    self.window_width,
                    self.window_height,
                    effective_h,
                );
                self.quick_reply_window.is_resizing = true;
                self.quick_reply_window.is_dragging = false;
                self.quick_reply_window.drag_anchor_cursor =
                    self.quick_reply_window.last_cursor_pos;
                self.quick_reply_window.drag_anchor_rect = Some((
                    rx,
                    ry,
                    self.quick_reply_window.width,
                    effective_h,
                ));
                Task::none()
            }
            QuickReplyMessage::PointerMoved(cursor) => {
                self.quick_reply_window.last_cursor_pos = Some((cursor.x, cursor.y));
                let (cx0, cy0) = *self
                    .quick_reply_window
                    .drag_anchor_cursor
                    .get_or_insert((cursor.x, cursor.y));
                if self.quick_reply_window.is_dragging
                    && let Some((rx0, ry0, w, h)) = self.quick_reply_window.drag_anchor_rect
                {
                    let dx = cursor.x - cx0;
                    let dy = cursor.y - cy0;
                    let new_x = rx0 + dx;
                    let new_y = ry0 + dy;

                    // If dragged past the outer edge of the main window, detach into native OS window!
                    if self.quick_reply_window.detached_window_id.is_none()
                        && (new_x < -40.0
                            || new_y < -40.0
                            || new_x + w > self.window_width + 40.0
                            || new_y + h > self.window_height + 40.0)
                    {
                        self.quick_reply_window.is_dragging = false;
                        self.quick_reply_window.drag_anchor_cursor = None;
                        self.quick_reply_window.drag_anchor_rect = None;
                        self.quick_reply_window.last_cursor_pos = None;
                        return self.handle_quick_reply_message(QuickReplyMessage::DetachToWindow);
                    }

                    self.quick_reply_window.float_x =
                        Some(new_x.clamp(0.0, (self.window_width - 100.0).max(0.0)));
                    self.quick_reply_window.float_y =
                        Some(new_y.clamp(0.0, (self.window_height - 42.0).max(0.0)));
                } else if self.quick_reply_window.is_resizing
                    && let Some((_rx0, _ry0, w0, h0)) = self.quick_reply_window.drag_anchor_rect
                {
                    let dx = cursor.x - cx0;
                    let dy = cursor.y - cy0;
                    let min_h = self
                        .quick_reply_window
                        .min_panel_height()
                        .clamp(240.0, 800.0);
                    self.quick_reply_window.width = (w0 + dx).clamp(320.0, 900.0);
                    self.quick_reply_window.height = (h0 + dy).clamp(min_h, 800.0);
                    self.settings.quick_reply_width = self.quick_reply_window.width;
                    self.settings.quick_reply_height = self.quick_reply_window.height;
                }
                Task::none()
            }
            QuickReplyMessage::PointerReleased => {
                let was_resizing = self.quick_reply_window.is_resizing;
                self.quick_reply_window.is_dragging = false;
                self.quick_reply_window.is_resizing = false;
                self.quick_reply_window.drag_anchor_cursor = None;
                self.quick_reply_window.drag_anchor_rect = None;
                self.quick_reply_window.last_cursor_pos = None;
                if was_resizing {
                    self.settings.quick_reply_width = self.quick_reply_window.width;
                    self.settings.quick_reply_height = self.quick_reply_window.height;
                    let _ = self.settings.save();
                }
                Task::none()
            }
            QuickReplyMessage::DetachToWindow => {
                self.settings.quick_reply_detached = true;
                let _ = self.settings.save();
                {
                    let state = self.tab_states.entry(target_id).or_default();
                    state.draft.is_open = true;
                    state.draft.is_collapsed = false;
                }
                self.open_detached_quick_reply_window()
            }
            QuickReplyMessage::DockToMainWindow => {
                self.settings.quick_reply_detached = false;
                let _ = self.settings.save();
                self.quick_reply_window.float_x =
                    Some((self.window_width - self.quick_reply_window.width - 24.0).max(16.0));
                self.quick_reply_window.float_y =
                    Some((self.window_height - self.quick_reply_window.height - 24.0).max(16.0));
                if let Some(win_id) = self.quick_reply_window.detached_window_id.take() {
                    return iced::window::close(win_id);
                }
                Task::none()
            }
            QuickReplyMessage::TogglePin => {
                if self.quick_reply_window.pinned_tab_id.is_some() {
                    self.quick_reply_window.pinned_tab_id = None;
                } else {
                    self.quick_reply_window.pinned_tab_id = self.tab_tree.active_tab_id;
                }
                Task::none()
            }
            QuickReplyMessage::ToggleAlwaysOnTop => {
                self.quick_reply_window.always_on_top = !self.quick_reply_window.always_on_top;
                if let Some(win_id) = self.quick_reply_window.detached_window_id {
                    let level = if self.quick_reply_window.always_on_top {
                        iced::window::Level::AlwaysOnTop
                    } else {
                        iced::window::Level::Normal
                    };
                    return iced::window::set_level(win_id, level);
                }
                Task::none()
            }
            QuickReplyMessage::OpenDeleteConfirm {
                post_no,
                board_code,
                has_file,
            } => {
                let default_pwd = self.settings.deletion_password.clone();
                let state = self.tab_states.entry(target_id).or_default();
                let tab_kind = self.tab_tree.nodes.get(&target_id).map(|n| n.kind.clone());
                let (actual_board, actual_has_file) = tab_kind
                    .as_ref()
                    .and_then(|k| state.post_with_context_by_no(k, post_no))
                    .map(|(p, _t_no, b_code)| (b_code, p.has_file()))
                    .unwrap_or((board_code, has_file));
                state.open_delete_confirmation(
                    post_no,
                    &actual_board,
                    actual_has_file,
                    &default_pwd,
                );
                iced::widget::operation::focus(iced::widget::Id::new(
                    crate::gui::components::quick_reply::DELETE_CONFIRM_PASSWORD_INPUT_ID,
                ))
            }
            QuickReplyMessage::CancelDelete => {
                self.tab_states
                    .entry(target_id)
                    .or_default()
                    .delete_confirm = None;
                Task::none()
            }
            QuickReplyMessage::DeletePasswordChanged(pwd) => {
                if let Some(ref mut del) = self
                    .tab_states
                    .entry(target_id)
                    .or_default()
                    .delete_confirm
                {
                    del.password = pwd;
                }
                Task::none()
            }
            QuickReplyMessage::ConfirmDelete { image_only } => {
                let req = {
                    let state = self.tab_states.entry(target_id).or_default();
                    let Some(ref mut del) = state.delete_confirm else {
                        return Task::none();
                    };
                    if del.is_deleting {
                        return Task::none();
                    }
                    del.is_deleting = true;
                    del.error = None;
                    DeletePostRequest {
                        board: del.board_code.clone(),
                        post_no: del.post_no,
                        password: del.password.clone(),
                        image_only: image_only && del.has_file,
                    }
                };
                let post_no = req.post_no;
                let board_code = req.board.clone();
                let actual_img_only = req.image_only;
                let cookie_header = self.cookie_store.cookie_header_value();
                let ua = self.settings.user_agent.clone();
                let tab_id = target_id;
                Task::perform(
                    async move {
                        let client = ChanClient::new(ChanSite::four_chan());
                        client
                            .delete_post(&req, &ua, cookie_header.as_deref())
                            .await
                    },
                    move |result| {
                        Message::QuickReply(QuickReplyMessage::DeleteCompleted {
                            tab_id,
                            board_code,
                            post_no,
                            image_only: actual_img_only,
                            result,
                        })
                    },
                )
            }
            QuickReplyMessage::DeleteCompleted {
                tab_id,
                board_code: _,
                post_no,
                image_only,
                result,
            } => {
                match result {
                    Ok(()) => {
                        let state = self.tab_states.entry(tab_id).or_default();
                        state.delete_confirm = None;
                        if let Some(ref mut thread) = state.thread_data
                            && let Some(post) = thread.posts.iter_mut().find(|p| p.no == post_no)
                        {
                            if image_only {
                                post.filedeleted = Some(1);
                            } else {
                                post.deleted = Some(1);
                            }
                        }
                        if let Some(item) =
                            state.merged_posts.iter_mut().find(|i| i.post.no == post_no)
                        {
                            if image_only {
                                item.post.filedeleted = Some(1);
                            } else {
                                item.post.deleted = Some(1);
                            }
                        }
                        return self.manual_refresh_active_tab();
                    }
                    Err(err) => {
                        let state = self.tab_states.entry(tab_id).or_default();
                        if let Some(ref mut del) = state.delete_confirm {
                            del.is_deleting = false;
                            del.error = Some(err);
                        }
                    }
                }
                Task::none()
            }
            QuickReplyMessage::ToggleYouPost { post_no, .. } => {
                self.toggle_post_you_on_tab(target_id, post_no);
                Task::none()
            }
            QuickReplyMessage::OpenEmailVerificationSignIn => {
                if !crate::model::settings::is_test_env() {
                    let _ = crate::gui::video::open_native_player("https://sys.4chan.org/signin");
                }
                let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                draft.status_info = Some(
                    "🌐 Opened https://sys.4chan.org/signin — after verifying your email, copy the '4chan_pass' cookie (or Request Headers) and click '📋 Paste Cookie'.".to_string(),
                );
                Task::none()
            }
            QuickReplyMessage::OpenBlockedFaq => {
                if !crate::model::settings::is_test_env() {
                    let _ = crate::gui::video::open_native_player("https://www.4chan.org/faq#blocked");
                }
                Task::none()
            }
            QuickReplyMessage::PasteEmailVerificationFromClipboard => {
                iced::clipboard::read(iced::clipboard::Kind::Text).map(|res| {
                    if let Ok(content_arc) = res
                        && let iced::clipboard::Content::Text(ref txt) = *content_arc
                    {
                        return Message::QuickReply(
                            QuickReplyMessage::ImportEmailVerificationText(txt.clone()),
                        );
                    }
                    Message::AnimationTick
                })
            }
            QuickReplyMessage::ImportEmailVerificationText(raw_text) => {
                let (count, extracted_ua) = self
                    .cookie_store
                    .import_email_verification_or_headers(&raw_text);
                if count == 0 && extracted_ua.is_none() {
                    let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                    draft.status_error = Some(
                        "Clipboard did not contain a valid 4chan_pass cookie or Request Headers JSON."
                            .to_string(),
                    );
                    return Task::none();
                }
                let _ = self.cookie_store.save();
                self.settings_modal.sync_cookies(&self.cookie_store);
                if let Some(ua) = extracted_ua {
                    self.settings.user_agent = ua.clone();
                    self.settings_modal.user_agent_input = ua;
                    let _ = self.settings.save();
                }
                {
                    let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                    draft.status_error = None;
                    let has_4chan_pass = self.cookie_store.has_posting_cookie();
                    draft.status_info = Some(if has_4chan_pass {
                        "✓ Verified email cookie (4chan_pass) imported! Click Load CAPTCHA when ready."
                            .to_string()
                    } else {
                        format!(
                            "✓ Imported {} cookie(s)! Click Load CAPTCHA when ready.",
                            count
                        )
                    });
                }
                Task::none()
            }
            QuickReplyMessage::OpenAuthSettings => {
                self.settings_modal.open(&self.settings);
                self.settings_modal.sync_cookies(&self.cookie_store);
                self.settings_modal.active_tab =
                    crate::gui::components::settings_modal::SettingsTab::Auth;
                Task::none()
            }
        }
    }
}

fn encode_clipboard_image(img: &iced::clipboard::Image) -> Result<(Vec<u8>, PathBuf), String> {
    let width = img.size.width;
    let height = img.size.height;
    let Some(rgba_buf) = image::RgbaImage::from_raw(width, height, img.rgba.to_vec()) else {
        return Err("Invalid clipboard image dimensions".to_string());
    };
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let out_path = std::env::temp_dir().join(format!("rschan_clipboard_{}.png", ts));
    rgba_buf
        .save(&out_path)
        .map_err(|e| format!("Failed to save clipboard PNG: {}", e))?;
    let bytes = std::fs::read(&out_path).unwrap_or_default();
    Ok((bytes, out_path))
}

fn pick_file_native_dialog() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(output) = std::process::Command::new("zenity")
            .args(["--file-selection", "--title=Select Media Attachment"])
            .output()
            && output.status.success()
        {
            let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
        if let Ok(output) = std::process::Command::new("kdialog")
            .args(["--getopenfilename"])
            .output()
            && output.status.success()
        {
            let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = std::process::Command::new("osascript")
            .args(["-e", "POSIX path of (choose file)"])
            .output()
            && output.status.success()
        {
            let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
    }
    None
}
