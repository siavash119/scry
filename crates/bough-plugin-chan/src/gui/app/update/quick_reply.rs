use std::path::PathBuf;

use bough_core::PluginTabStore;
use iced::widget::Id;
use iced::widget::operation::focus;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::state::TabSession;
use crate::gui::app::{ChanOutcome, ChanPlugin, ChanTopology};
use crate::gui::components::quick_reply::{
    QUICK_REPLY_CAPTCHA_INPUT_ID, QUICK_REPLY_CAPTCHA_SOLVER_FOCUS_ID,
    QUICK_REPLY_COMMENT_INPUT_ID, QuickReplyMessage,
};
use crate::model::session::PostDraft;
use crate::model::tab::{ChanRoute, TabId, TabKind};

pub const QUICK_REPLY_PANEL_KEY: &str = "quick_reply";

impl ChanPlugin {
    /// Returns the tab ID currently targeted by the Quick Reply composer
    /// (either the pinned tab if set, or the active tab).
    pub fn quick_reply_target_tab_id(
        topo: ChanTopology<'_>,
        pinned_tab: Option<TabId>,
    ) -> Option<TabId> {
        pinned_tab.or(topo.active_tab)
    }

    fn open_quick_reply_panel_and_focus(out: &mut ChanOutcome) -> Task<Message> {
        out.panel_actions.push(bough_iced::PluginPanelAction::Open {
            panel_key: QUICK_REPLY_PANEL_KEY.to_string(),
            pin_to_tab: None,
        });
        focus(Id::new(QUICK_REPLY_COMMENT_INPUT_ID))
    }

    fn close_quick_reply_panel_if_all_closed(
        tabs: &PluginTabStore<TabSession>,
        out: &mut ChanOutcome,
    ) {
        if !tabs.iter_live().any(|(_, s)| s.draft.is_open) {
            out.panel_actions
                .push(bough_iced::PluginPanelAction::Close {
                    panel_key: QUICK_REPLY_PANEL_KEY.to_string(),
                });
        }
    }

    /// Loads persisted `(You)` post numbers and passwords from `archive.db` into `TabSession`
    /// and synchronizes unread badges.
    pub(crate) fn load_you_posts_for_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
    ) {
        if let Some(kind) = Self::tab_kind(topo, tab_id) {
            self.load_you_posts_for_tab_kind(tabs, topo, out, tab_id, &kind);
        }
    }

    pub(crate) fn load_you_posts_for_tab_kind(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        kind: &TabKind,
    ) {
        if tabs.get(tab_id).is_some_and(|s| s.you_posts_loaded) {
            return;
        }
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        if is_private {
            let state = tabs.entry_or_default(tab_id, true);
            state.you_posts_loaded = true;
            state.recalculate_unread_you_count();
            self.sync_tab_unread_badges(tabs, topo, out, tab_id);
            return;
        }
        let mut you_map = std::collections::HashMap::new();
        match kind {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => {
                you_map.extend(self.archive.get_user_posts_for_board(board_code));
                you_map.extend(
                    self.archive
                        .get_user_posts_for_thread(board_code, *thread_no),
                );
            }
            TabKind::View(ChanRoute::Board { board_code, .. })
            | TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                you_map.extend(self.archive.get_user_posts_for_board(board_code));
            }
            TabKind::Container => {
                let mut seen_boards = std::collections::HashSet::new();
                for child in Self::collect_child_threads(topo, tab_id) {
                    if seen_boards.insert(child.board_code.clone()) {
                        you_map.extend(self.archive.get_user_posts_for_board(&child.board_code));
                    }
                }
            }
            _ => {}
        }

        {
            let state = tabs.entry_or_default(tab_id, false);
            let changed = state.you_posts != you_map;
            state.you_posts = you_map;
            state.you_posts_loaded = true;
            state.recalculate_unread_you_count();
            if changed && !state.comment_contents.is_empty() {
                state.rebuild_comment_contents();
            }
        }
        self.sync_tab_unread_badges(tabs, topo, out, tab_id);
    }

    /// Resolves `(board_code, Option<thread_no>)` for posting on `tab_id`.
    pub(crate) fn resolve_posting_target(
        &self,
        tabs: &PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> Option<(String, Option<u64>)> {
        match Self::tab_kind(topo, tab_id)? {
            TabKind::View(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => Some((board_code, Some(thread_no))),
            TabKind::View(ChanRoute::Board { board_code, .. })
            | TabKind::View(ChanRoute::Catalog { board_code, .. }) => Some((board_code, None)),
            TabKind::Container => {
                if let Some(state) = tabs.get(tab_id)
                    && let Some(item) = state
                        .merged_posts()
                        .get(state.focused_idx)
                        .or_else(|| state.merged_posts().first())
                {
                    return Some((item.board_code.clone(), Some(item.thread_no)));
                }
                let children = Self::collect_child_threads(topo, tab_id);
                children
                    .first()
                    .map(|c| (c.board_code.clone(), Some(c.thread_no)))
            }
            _ => None,
        }
    }

    /// Ensures the target tab's `PostDraft` is initialized with the default post name
    /// and its multi-line comment editor buffer is synchronized.
    pub(crate) fn prepare_quick_reply_for_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> Task<Message> {
        if self.resolve_posting_target(tabs, topo, tab_id).is_none() {
            return Task::none();
        }
        let default_name = self.settings.default_post_name.clone();
        let is_priv = self.is_tab_private(tabs, topo, tab_id);
        let state = tabs.entry_or_default(tab_id, is_priv);
        if state.draft.name.is_empty() && !default_name.is_empty() {
            state.draft.name = default_name;
        }
        state.sync_draft_comment_editor();
        Task::none()
    }

    pub(crate) fn set_captcha_focus_for_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        qr_pinned_tab: Option<TabId>,
        tab_id: TabId,
        focused: bool,
    ) -> Task<Message> {
        let is_priv = self.is_tab_private(tabs, topo, tab_id);
        if !focused {
            let state = tabs.entry_or_default(tab_id, is_priv);
            state.draft.captcha_focused = false;
            state.draft.preview_mode = false;
            state.sync_draft_comment_editor();
            return focus(Id::new(QUICK_REPLY_COMMENT_INPUT_ID));
        }

        let (needs_load, is_legacy_text) = {
            let state = tabs.entry_or_default(tab_id, is_priv);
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
            return self.handle_quick_reply_message_for_tab(
                tabs,
                topo,
                out,
                qr_pinned_tab,
                Some(tab_id),
                QuickReplyMessage::LoadCaptcha,
            );
        }

        if is_legacy_text {
            focus(Id::new(QUICK_REPLY_CAPTCHA_INPUT_ID))
        } else {
            focus(Id::new(QUICK_REPLY_CAPTCHA_SOLVER_FOCUS_ID))
        }
    }

    pub(crate) fn toggle_post_you_on_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        post_no: u64,
    ) {
        let Some((board_code, thread_no_opt)) = self.resolve_posting_target(tabs, topo, tab_id)
        else {
            return;
        };
        let thread_no = thread_no_opt.unwrap_or(post_no);
        let default_pwd = self.settings.deletion_password.clone();
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let is_now_you = if is_private {
            !tabs.entry_or_default(tab_id, true).is_you_post(post_no)
        } else {
            self.archive
                .toggle_user_post(&board_code, thread_no, post_no, &default_pwd)
        };

        tabs.entry_or_default(tab_id, is_private)
            .apply_you_post_toggle(post_no, is_now_you, &default_pwd);
        if !is_private {
            for (other_id, state) in tabs.iter_live_mut() {
                if other_id != tab_id {
                    state.you_posts_loaded = false;
                }
            }
        }
        self.sync_tab_unread_badges(tabs, topo, out, tab_id);
    }

    pub(crate) fn handle_quick_reply_message(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        qr_pinned_tab: Option<TabId>,
        msg: QuickReplyMessage,
    ) -> Task<Message> {
        let target_opt = Self::quick_reply_target_tab_id(topo, qr_pinned_tab);
        self.handle_quick_reply_message_for_tab(tabs, topo, out, qr_pinned_tab, target_opt, msg)
    }

    pub(crate) fn handle_quick_reply_message_for_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        qr_pinned_tab: Option<TabId>,
        target_opt: Option<TabId>,
        msg: QuickReplyMessage,
    ) -> Task<Message> {
        let Some(target_id) =
            target_opt.or_else(|| Self::quick_reply_target_tab_id(topo, qr_pinned_tab))
        else {
            return Task::none();
        };
        let is_priv = self.is_tab_private(tabs, topo, target_id);

        match msg {
            QuickReplyMessage::Open => {
                if self.resolve_posting_target(tabs, topo, target_id).is_none() {
                    return Task::none();
                }
                {
                    let state = tabs.entry_or_default(target_id, is_priv);
                    state.draft.is_open = true;
                    state.draft.captcha_focused = false;
                }
                let prep_task = self.prepare_quick_reply_for_tab(tabs, topo, target_id);
                let focus_task = Self::open_quick_reply_panel_and_focus(out);
                Task::batch(vec![prep_task, focus_task])
            }
            QuickReplyMessage::ToggleOpen => {
                if self.resolve_posting_target(tabs, topo, target_id).is_none() {
                    return Task::none();
                }
                let default_name = self.settings.default_post_name.clone();
                let is_now_open = tabs
                    .entry_or_default(target_id, is_priv)
                    .toggle_quick_reply(&default_name);
                if is_now_open {
                    tabs.entry_or_default(target_id, is_priv)
                        .draft
                        .captcha_focused = false;
                    let prep_task = self.prepare_quick_reply_for_tab(tabs, topo, target_id);
                    let focus_task = Self::open_quick_reply_panel_and_focus(out);
                    Task::batch(vec![prep_task, focus_task])
                } else {
                    tabs.entry_or_default(target_id, is_priv)
                        .draft
                        .captcha_focused = false;
                    Self::close_quick_reply_panel_if_all_closed(tabs, out);
                    Task::none()
                }
            }
            QuickReplyMessage::Close => {
                let state = tabs.entry_or_default(target_id, is_priv);
                state.draft.is_open = false;
                state.draft.captcha_focused = false;
                Self::close_quick_reply_panel_if_all_closed(tabs, out);
                Task::none()
            }
            QuickReplyMessage::TogglePreviewMode => {
                let is_edit = {
                    let state = tabs.entry_or_default(target_id, is_priv);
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
                    let state = tabs.entry_or_default(target_id, is_priv);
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
                tabs.entry_or_default(target_id, is_priv).draft.name = val;
                Task::none()
            }
            QuickReplyMessage::OptionsChanged(val) => {
                tabs.entry_or_default(target_id, is_priv).draft.options = val;
                Task::none()
            }
            QuickReplyMessage::ToggleSage => {
                tabs.entry_or_default(target_id, is_priv)
                    .draft
                    .toggle_sage();
                Task::none()
            }
            QuickReplyMessage::SubjectChanged(val) => {
                tabs.entry_or_default(target_id, is_priv).draft.subject = val;
                Task::none()
            }
            QuickReplyMessage::ToggleShowSubject => {
                let draft = &mut tabs.entry_or_default(target_id, is_priv).draft;
                draft.show_subject = !draft.show_subject;
                Task::none()
            }
            QuickReplyMessage::CommentChanged(val) => {
                let state = tabs.entry_or_default(target_id, is_priv);
                state.draft.comment = val;
                state.sync_draft_comment_editor();
                Task::none()
            }
            QuickReplyMessage::CommentEditorAction(action) => {
                let state = tabs.entry_or_default(target_id, is_priv);
                state.apply_draft_comment_action(action);
                Task::none()
            }
            QuickReplyMessage::AppendCommentNewline => {
                let state = tabs.entry_or_default(target_id, is_priv);
                state.draft.comment.push('\n');
                state.draft.preview_mode = false;
                state.sync_draft_comment_editor();
                focus(Id::new(QUICK_REPLY_COMMENT_INPUT_ID))
            }
            QuickReplyMessage::QuotePost(post_no) => {
                if self.resolve_posting_target(tabs, topo, target_id).is_none() {
                    return Task::none();
                }
                let default_name = self.settings.default_post_name.clone();
                {
                    let state = tabs.entry_or_default(target_id, is_priv);
                    state.quote_post_into_draft(post_no, None, &default_name);
                    state.draft.captcha_focused = false;
                    state.sync_draft_comment_editor();
                }
                let prep_task = self.prepare_quick_reply_for_tab(tabs, topo, target_id);
                let focus_task = Self::open_quick_reply_panel_and_focus(out);
                Task::batch(vec![prep_task, focus_task])
            }
            QuickReplyMessage::FilePathChanged(path_str) => {
                let trimmed = path_str.trim();
                let draft = &mut tabs.entry_or_default(target_id, is_priv).draft;
                draft.clipboard_image_png = None;
                if trimmed.is_empty() {
                    draft.file_path = None;
                } else {
                    draft.file_path = Some(PathBuf::from(trimmed));
                }
                Task::none()
            }
            QuickReplyMessage::BrowseFile => {
                if self.is_sandboxed() {
                    return Task::none();
                }
                let start = tabs.get(target_id).and_then(|s| s.draft.file_path.clone());
                Task::perform(
                    bough_iced::pick_open_file(
                        "Select Media Attachment",
                        start,
                        "Media Files",
                        &["png", "jpg", "jpeg", "gif", "webp", "webm", "mp4", "pdf"],
                    ),
                    move |path_opt| {
                        Message::QuickReplyForTab(target_id, QuickReplyMessage::FilePicked(path_opt))
                    },
                )
            }
            QuickReplyMessage::FilePicked(path_opt) => {
                if let Some(p) = path_opt {
                    let draft = &mut tabs.entry_or_default(target_id, is_priv).draft;
                    draft.clipboard_image_png = None;
                    draft.file_path = Some(p);
                }
                Task::none()
            }
            QuickReplyMessage::ClearAttachment => {
                let draft = &mut tabs.entry_or_default(target_id, is_priv).draft;
                draft.file_path = None;
                draft.clipboard_image_png = None;
                Task::none()
            }
            QuickReplyMessage::ToggleSpoiler(val) => {
                tabs.entry_or_default(target_id, is_priv).draft.spoiler = val;
                Task::none()
            }
            QuickReplyMessage::ToggleRandomizeFilename(val) => {
                tabs.entry_or_default(target_id, is_priv)
                    .draft
                    .randomize_filename = val;
                Task::none()
            }
            QuickReplyMessage::PasteClipboardImage => {
                if let Some(iced::clipboard::Content::Image(ref img)) = self.last_clipboard_content
                    && let Ok((png_bytes, path)) = encode_clipboard_image(img)
                {
                    let draft = &mut tabs.entry_or_default(target_id, is_priv).draft;
                    draft.clipboard_image_png = Some(png_bytes);
                    draft.file_path = Some(path);
                    draft.status_info = Some("✓ Attached image from clipboard".to_string());
                    return Task::none();
                }
                iced::clipboard::read(iced::clipboard::Kind::Image).map(move |res| {
                    if let Ok(content_arc) = res
                        && let iced::clipboard::Content::Image(ref img) = *content_arc
                        && let Ok((_png, path)) = encode_clipboard_image(img)
                    {
                        return Message::QuickReplyForTab(
                            target_id,
                            QuickReplyMessage::FilePicked(Some(path)),
                        );
                    }
                    Message::Noop
                })
            }
            QuickReplyMessage::PasteOrAttachClipboard => {
                if let Some(ref content) = self.last_clipboard_content {
                    return match content {
                        iced::clipboard::Content::Image(_) => self
                            .handle_quick_reply_message_for_tab(
                                tabs,
                                topo,
                                out,
                                qr_pinned_tab,
                                Some(target_id),
                                QuickReplyMessage::PasteClipboardImage,
                            ),
                        _ => Task::none(),
                    };
                }
                iced::clipboard::read(iced::clipboard::Kind::Text).map(move |res| {
                    let txt = res.ok().and_then(|c| match &*c {
                        iced::clipboard::Content::Text(s) if !s.is_empty() => Some(s.clone()),
                        _ => None,
                    });
                    Message::QuickReplyForTab(
                        target_id,
                        QuickReplyMessage::ClipboardTextCheckedForPaste(txt),
                    )
                })
            }
            QuickReplyMessage::ClipboardTextCheckedForPaste(txt_opt) => {
                if txt_opt.is_none() {
                    return self.handle_quick_reply_message_for_tab(
                        tabs,
                        topo,
                        out,
                        qr_pinned_tab,
                        Some(target_id),
                        QuickReplyMessage::PasteClipboardImage,
                    );
                }
                Task::none()
            }
            QuickReplyMessage::SetCaptchaFocus(focused) => {
                self.set_captcha_focus_for_tab(tabs, topo, out, qr_pinned_tab, target_id, focused)
            }
            QuickReplyMessage::ToggleCaptchaFocus => {
                let is_currently_focused = tabs
                    .get(target_id)
                    .map(|s| s.draft.captcha_focused)
                    .unwrap_or(false);
                self.set_captcha_focus_for_tab(
                    tabs,
                    topo,
                    out,
                    qr_pinned_tab,
                    target_id,
                    !is_currently_focused,
                )
            }
            QuickReplyMessage::CaptchaPrevTask => {
                tabs.entry_or_default(target_id, is_priv)
                    .draft
                    .prev_captcha_task();
                Task::none()
            }
            QuickReplyMessage::CaptchaNextTask => {
                tabs.entry_or_default(target_id, is_priv)
                    .draft
                    .next_captcha_task();
                Task::none()
            }
            QuickReplyMessage::CaptchaMoveFocus { dx, dy } => {
                tabs.entry_or_default(target_id, is_priv)
                    .draft
                    .move_captcha_focus(dx as isize, dy as isize);
                Task::none()
            }
            QuickReplyMessage::CaptchaActivateFocused => {
                tabs.entry_or_default(target_id, is_priv)
                    .draft
                    .activate_focused_captcha_item();
                Task::none()
            }
            QuickReplyMessage::LoadCaptcha => {
                let Some((board_code, thread_no_opt)) =
                    self.resolve_posting_target(tabs, topo, target_id)
                else {
                    return Task::none();
                };
                let now = std::time::Instant::now();
                if tabs
                    .entry_or_default(target_id, is_priv)
                    .draft
                    .begin_captcha_load(now)
                    .is_err()
                {
                    return self.set_captcha_focus_for_tab(
                        tabs,
                        topo,
                        out,
                        qr_pinned_tab,
                        target_id,
                        true,
                    );
                }

                let thread_no = thread_no_opt.unwrap_or(0);
                let cookie_header = self.cookie_store.cookie_header_value();
                let ticket = self.cookie_store.captcha_ticket.clone();
                let ua = self.settings.user_agent.clone();
                let client = self.client.clone();
                let tab_id = target_id;
                Task::perform(
                    async move {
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
                        Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::CaptchaLoaded { tab_id, result },
                        )
                    },
                )
            }
            QuickReplyMessage::CaptchaLoaded { tab_id, result } => {
                if let Ok(ref challenge) = result {
                    self.cookie_store.update_captcha_ticket(
                        challenge.ticket.as_deref(),
                        challenge.remove_ticket,
                    );
                    if !challenge.set_cookies.is_empty() {
                        self.cookie_store
                            .ingest_response_cookies(&challenge.set_cookies, true);
                    }
                    let _ = self.cookie_store.save();
                    self.settings_state.sync_cookies(&self.cookie_store);
                    if challenge.cooldown_msg.is_none() {
                        let _ = self
                            .quick_reply_cache
                            .get_or_build_captcha_handles(challenge);
                    }
                }
                let has_ticket = self.cookie_store.captcha_ticket.is_some();
                let now = std::time::Instant::now();
                let tab_priv = self.is_tab_private(tabs, topo, tab_id);
                let outcome = tabs
                    .entry_or_default(tab_id, tab_priv)
                    .draft
                    .apply_captcha_loaded(result, has_ticket, now);
                match outcome {
                    Ok(Some(wait_secs)) if wait_secs > 0 => Task::perform(
                        async move {
                            tokio::time::sleep(std::time::Duration::from_secs(wait_secs + 1)).await;
                        },
                        move |_| Message::QuickReplyForTab(tab_id, QuickReplyMessage::LoadCaptcha),
                    ),
                    Ok(None) => {
                        self.set_captcha_focus_for_tab(tabs, topo, out, qr_pinned_tab, tab_id, true)
                    }
                    _ => Task::none(),
                }
            }
            QuickReplyMessage::CaptchaTaskItemClicked { task_idx, item_idx } => {
                tabs.entry_or_default(target_id, is_priv)
                    .draft
                    .select_captcha_task_item(task_idx, item_idx);
                Task::none()
            }
            QuickReplyMessage::CaptchaResponseChanged(val) => {
                tabs.entry_or_default(target_id, is_priv)
                    .draft
                    .captcha_response = val;
                Task::none()
            }
            QuickReplyMessage::CaptchaSliderChanged(val) => {
                tabs.entry_or_default(target_id, is_priv)
                    .draft
                    .captcha_slider_offset = val.max(0.0);
                Task::none()
            }
            QuickReplyMessage::Submit => {
                let Some((board_code, thread_no_opt)) =
                    self.resolve_posting_target(tabs, topo, target_id)
                else {
                    return Task::none();
                };
                let is_new_thread = thread_no_opt.is_none();
                let pwd = self.settings.deletion_password.clone();

                let Some((req, subject_copy, comment_copy)) = tabs
                    .entry_or_default(target_id, is_priv)
                    .draft
                    .prepare_submission(&board_code, thread_no_opt, &pwd)
                else {
                    return Task::none();
                };

                let cookie_header = self.cookie_store.cookie_header_value();
                let ua = self.settings.user_agent.clone();
                let client = self.client.clone();
                let tab_id = target_id;
                Task::perform(
                    async move {
                        client
                            .submit_post(&req, &ua, cookie_header.as_deref())
                            .await
                    },
                    move |result| {
                        Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::PostSubmitted {
                                tab_id,
                                is_new_thread,
                                password: pwd,
                                subject: subject_copy,
                                comment: comment_copy,
                                result,
                            },
                        )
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
                let tab_priv = self.is_tab_private(tabs, topo, tab_id);
                match result {
                    Ok(outcome) => {
                        if !outcome.set_cookies.is_empty() {
                            self.cookie_store
                                .ingest_set_cookie_headers(&outcome.set_cookies);
                            let _ = self.cookie_store.save();
                            self.settings_state.sync_cookies(&self.cookie_store);
                        }

                        if outcome.post_no > 0 && !tab_priv {
                            let t_no = if outcome.thread_no > 0 {
                                outcome.thread_no
                            } else {
                                outcome.post_no
                            };
                            self.archive.record_user_post(
                                &outcome.board,
                                t_no,
                                outcome.post_no,
                                &password,
                            );
                            for (other_id, state) in tabs.iter_live_mut() {
                                if other_id != tab_id {
                                    state.you_posts_loaded = false;
                                }
                            }
                        }

                        let is_pinned = qr_pinned_tab.is_some();
                        tabs.entry_or_default(tab_id, tab_priv)
                            .apply_submission_outcome(Ok(&outcome), &password, is_pinned);

                        if !is_pinned {
                            Self::close_quick_reply_panel_if_all_closed(tabs, out);
                        }

                        let mut post_tasks = Vec::new();
                        if is_new_thread && outcome.thread_no > 0 {
                            let title = PostDraft::format_submitted_thread_title(
                                &outcome.board,
                                outcome.thread_no,
                                &subject,
                                &comment,
                            );
                            post_tasks.push(self.open_child_thread_tab(
                                topo,
                                out,
                                outcome.board,
                                outcome.thread_no,
                                title,
                            ));
                        } else {
                            post_tasks.push(self.manual_refresh_active_tab(tabs, topo));
                        }
                        Task::batch(post_tasks)
                    }
                    Err(err) => {
                        tabs.entry_or_default(tab_id, tab_priv)
                            .apply_submission_outcome(Err(err), &password, false);
                        Task::none()
                    }
                }
            }
            QuickReplyMessage::OpenDeleteConfirm {
                post_no,
                board_code,
                has_file,
            } => {
                let default_pwd = self.settings.deletion_password.clone();
                let tab_kind = Self::tab_kind(topo, target_id);
                let state = tabs.entry_or_default(target_id, is_priv);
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
                focus(Id::new(
                    crate::gui::components::quick_reply::DELETE_CONFIRM_PASSWORD_INPUT_ID,
                ))
            }
            QuickReplyMessage::CancelDelete => {
                tabs.entry_or_default(target_id, is_priv).delete_confirm = None;
                Task::none()
            }
            QuickReplyMessage::DeletePasswordChanged(pwd) => {
                if let Some(ref mut del) =
                    tabs.entry_or_default(target_id, is_priv).delete_confirm
                {
                    del.password = pwd;
                }
                Task::none()
            }
            QuickReplyMessage::ConfirmDelete { image_only } => {
                let Some(req) = tabs
                    .entry_or_default(target_id, is_priv)
                    .prepare_delete_request(image_only)
                else {
                    return Task::none();
                };
                let post_no = req.post_no;
                let board_code = req.board.clone();
                let actual_img_only = req.image_only;
                let cookie_header = self.cookie_store.cookie_header_value();
                let ua = self.settings.user_agent.clone();
                let client = self.client.clone();
                let tab_id = target_id;
                Task::perform(
                    async move {
                        client
                            .delete_post(&req, &ua, cookie_header.as_deref())
                            .await
                    },
                    move |result| {
                        Message::QuickReplyForTab(
                            tab_id,
                            QuickReplyMessage::DeleteCompleted {
                                tab_id,
                                board_code,
                                post_no,
                                image_only: actual_img_only,
                                result,
                            },
                        )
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
                let tab_priv = self.is_tab_private(tabs, topo, tab_id);
                if tabs
                    .entry_or_default(tab_id, tab_priv)
                    .apply_delete_outcome(post_no, image_only, result)
                {
                    return self.manual_refresh_active_tab(tabs, topo);
                }
                Task::none()
            }
            QuickReplyMessage::ToggleYouPost { post_no, .. } => {
                self.toggle_post_you_on_tab(tabs, topo, out, target_id, post_no);
                Task::none()
            }
            QuickReplyMessage::OpenEmailVerificationSignIn => {
                let signin_url = self.settings.site.signin_url();
                out.cross_url_actions.push(bough_iced::CrossUrlRequest {
                    source_tab: Some(target_id),
                    url: signin_url.clone(),
                    mode: bough_iced::CrossUrlMode::ForceExternal,
                });
                let draft = &mut tabs.entry_or_default(target_id, is_priv).draft;
                draft.status_info = Some(format!(
                    "🌐 Opened {} — after verifying your email, copy the '4chan_pass' cookie (or Request Headers) and click '📋 Paste Cookie'.",
                    signin_url
                ));
                Task::none()
            }
            QuickReplyMessage::OpenBlockedFaq => {
                out.cross_url_actions.push(bough_iced::CrossUrlRequest {
                    source_tab: Some(target_id),
                    url: "https://www.4chan.org/faq#blocked".to_string(),
                    mode: bough_iced::CrossUrlMode::ForceExternal,
                });
                Task::none()
            }
            QuickReplyMessage::PasteEmailVerificationFromClipboard => {
                iced::clipboard::read(iced::clipboard::Kind::Text).map(move |res| {
                    if let Ok(content_arc) = res
                        && let iced::clipboard::Content::Text(ref txt) = *content_arc
                    {
                        return Message::QuickReplyForTab(
                            target_id,
                            QuickReplyMessage::ImportEmailVerificationText(txt.clone()),
                        );
                    }
                    Message::Noop
                })
            }
            QuickReplyMessage::ImportEmailVerificationText(raw_text) => {
                let (count, extracted_ua) = self
                    .cookie_store
                    .import_email_verification_or_headers(&raw_text);
                if count == 0 && extracted_ua.is_none() {
                    let draft = &mut tabs.entry_or_default(target_id, is_priv).draft;
                    draft.status_error = Some(
                        "Clipboard did not contain a valid 4chan_pass cookie or Request Headers JSON."
                            .to_string(),
                    );
                    return Task::none();
                }
                let _ = self.cookie_store.save();
                self.settings_state.sync_cookies(&self.cookie_store);
                if let Some(ua) = extracted_ua {
                    self.settings.user_agent = ua.clone();
                    self.settings_state.user_agent_input = ua;
                    out.save_settings = true;
                }
                {
                    let draft = &mut tabs.entry_or_default(target_id, is_priv).draft;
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
                self.settings_state.sync_cookies(&self.cookie_store);
                out.open_settings_section = Some("chan:auth".to_string());
                Task::none()
            }
            #[allow(unreachable_patterns)]
            _ => Task::none(),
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
