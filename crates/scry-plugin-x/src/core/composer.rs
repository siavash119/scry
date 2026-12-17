use std::path::PathBuf;

use scry_core::{
    AuthRecoveryAction, AuthRecoveryState, PluginKeybindSpec, SharedStreamAction, TabId,
};
use scry_plugin_sdk::{
    AuthRecoveryRequest, ClipboardReadData, ClipboardReadKind, ClipboardReadRequest,
    FileDialogRequest, FocusTarget, PluginInputRole, PluginOutcome, PluginPanelAction,
    PluginStateRef, PluginTask,
};

use crate::client::publish::{
    bookmark_post, delete_post, like_post, publish_draft, repost_post, unbookmark_post,
    unlike_post, unrepost_post,
};
use crate::model::draft::{
    XDraft, XDraftAttachment, XDraftTarget, validate_draft_attachments,
    validate_draft_for_submission,
};
use crate::model::post::{XPost, XStreamItem, XSubKey};
use crate::model::route::XRoute;

use super::{XCore, XMessage, XTabSession};

pub const X_COMPOSER_PANEL_KEY: &str = "x_composer";

pub const ACTION_QUOTE_FOCUSED: &str = "quote_focused_post";
pub const ACTION_LIKE_FOCUSED: &str = "like_focused_post";
pub const ACTION_BOOKMARK_FOCUSED: &str = "bookmark_focused_post";
pub const ACTION_REPOST_FOCUSED: &str = "repost_focused_post";
pub const ACTION_TOGGLE_PIN_POST: &str = "toggle_pin_post";
pub const ACTION_TOGGLE_LONG_FORM: &str = "toggle_composer_long_form";
pub const ACTION_RESET_COMPOSER_TO_NEW_POST: &str = "reset_composer_to_new_post";

#[derive(Debug, Clone, Default)]
pub struct XComposerLane {
    pub draft: XDraft,
    pub submitting: bool,
    pub status_error: Option<String>,
    pub auth_recovery: Option<AuthRecoveryState>,
}

#[derive(Debug, Clone, Default)]
pub struct XComposerState {
    pub normal: XComposerLane,
    pub private: XComposerLane,
    pub paste_seq: u64,
}

pub fn composer_keybind_specs() -> Vec<PluginKeybindSpec> {
    const POST_ACTIONS_CAT: Option<&str> = Some("X Post Actions");
    const PANEL_CAT: Option<&str> = Some("X Composer Panel");
    vec![
        PluginKeybindSpec::tab(
            ACTION_QUOTE_FOCUSED,
            "Quote Focused X Post",
            ["Q"],
            POST_ACTIONS_CAT,
        ),
        PluginKeybindSpec::tab(
            ACTION_LIKE_FOCUSED,
            "Like / Unlike Focused X Post",
            ["f"],
            POST_ACTIONS_CAT,
        ),
        PluginKeybindSpec::tab(
            ACTION_BOOKMARK_FOCUSED,
            "Bookmark / Remove Bookmark on Focused X Post",
            ["s"],
            POST_ACTIONS_CAT,
        ),
        PluginKeybindSpec::tab(
            ACTION_REPOST_FOCUSED,
            "Repost / Quote Choice on Focused X Post",
            ["R"],
            POST_ACTIONS_CAT,
        ),
        PluginKeybindSpec::tab(
            ACTION_TOGGLE_PIN_POST,
            "Pin / Archive Focused X Post",
            ["p"],
            POST_ACTIONS_CAT,
        ),
        PluginKeybindSpec::panel(
            X_COMPOSER_PANEL_KEY,
            ACTION_TOGGLE_LONG_FORM,
            "Toggle Composer Long-Form Mode",
            ["Alt+m"],
            true,
            PANEL_CAT,
        ),
        PluginKeybindSpec::panel(
            X_COMPOSER_PANEL_KEY,
            ACTION_RESET_COMPOSER_TO_NEW_POST,
            "Switch Composer to Standalone New Post",
            ["Alt+Shift+n"],
            true,
            PANEL_CAT,
        ),
    ]
}

fn open_composer_outcome() -> PluginOutcome<XRoute, XMessage> {
    PluginOutcome::none()
        .with_panel_action(PluginPanelAction::Open {
            panel_key: X_COMPOSER_PANEL_KEY.to_string(),
            pin_to_tab: None,
        })
        .with_focus_target(FocusTarget::PluginInput {
            role: PluginInputRole::ComposerBody,
            select_all: false,
        })
}

impl XCore {
    pub fn composer_lane(&self, is_private: bool) -> &XComposerLane {
        if is_private {
            &self.composer.private
        } else {
            &self.composer.normal
        }
    }

    pub fn composer_lane_mut(&mut self, is_private: bool) -> &mut XComposerLane {
        if is_private {
            &mut self.composer.private
        } else {
            &mut self.composer.normal
        }
    }

    pub fn is_own_post(&self, post: &XPost, is_private: bool) -> bool {
        if post.author.rest_id.trim().is_empty() {
            return false;
        }
        self.cookie_store
            .logged_in_twid(is_private)
            .is_some_and(|twid| twid == post.author.rest_id.trim())
    }

    pub(crate) fn draft_json_path(&self) -> Option<PathBuf> {
        self.data_dir.as_ref().map(|d| d.join("draft.json"))
    }

    pub(crate) fn load_normal_draft_from_disk(&mut self) {
        if let Some(path) = self.draft_json_path()
            && let Some(loaded) = XDraft::load_from_path(&path)
        {
            self.composer.normal.draft = loaded;
        }
    }

    pub(crate) fn persist_normal_draft_if_allowed(&self, is_private: bool) {
        if is_private {
            return;
        }
        let Some(path) = self.draft_json_path() else {
            return;
        };
        let draft = &self.composer.normal.draft;
        if draft.is_empty() && draft.target == XDraftTarget::NewPost && !draft.long_form {
            let _ = std::fs::remove_file(&path);
        } else {
            let _ = draft.save_to_path(&path);
        }
    }

    pub(crate) fn attach_path_to_draft(&mut self, is_private: bool, path: PathBuf) {
        match XDraftAttachment::from_file(&path) {
            Ok(att) => {
                let lane = self.composer_lane_mut(is_private);
                let mut candidate = lane.draft.attachments.clone();
                candidate.push(att);
                match validate_draft_attachments(&candidate) {
                    Ok(()) => {
                        lane.draft.attachments = candidate;
                        lane.status_error = None;
                        self.persist_normal_draft_if_allowed(is_private);
                    }
                    Err(e) => {
                        lane.status_error = Some(e.to_string());
                    }
                }
            }
            Err(e) => {
                self.composer_lane_mut(is_private).status_error = Some(e.to_string());
            }
        }
    }

    pub(crate) fn attach_clipboard_data_to_draft(
        &mut self,
        is_private: bool,
        data: ClipboardReadData,
    ) {
        if let Some(png_bytes) = data.image_png.filter(|b| !b.is_empty()) {
            self.composer.paste_seq = self.composer.paste_seq.saturating_add(1);
            let seq = self.composer.paste_seq;
            let att = if is_private {
                XDraftAttachment::from_ephemeral_png(format!("clipboard_{seq}.png"), png_bytes)
            } else if let Some(ref dir) = self.data_dir {
                let stage_dir = dir.join("draft_media");
                let _ = std::fs::create_dir_all(&stage_dir);
                let stage_path = stage_dir.join(format!("clipboard_{seq}.png"));
                if scry_plugin_sdk::verified_io::write_atomic_0600(&stage_path, &png_bytes).is_ok() {
                    XDraftAttachment::from_file(&stage_path).unwrap_or_else(|_| {
                        XDraftAttachment::from_ephemeral_png(stage_path, png_bytes)
                    })
                } else {
                    XDraftAttachment::from_ephemeral_png(format!("clipboard_{seq}.png"), png_bytes)
                }
            } else {
                XDraftAttachment::from_ephemeral_png(format!("clipboard_{seq}.png"), png_bytes)
            };

            let lane = self.composer_lane_mut(is_private);
            let mut candidate = lane.draft.attachments.clone();
            candidate.push(att);
            match validate_draft_attachments(&candidate) {
                Ok(()) => {
                    lane.draft.attachments = candidate;
                    lane.status_error = None;
                    self.persist_normal_draft_if_allowed(is_private);
                }
                Err(e) => {
                    lane.status_error = Some(e.to_string());
                }
            }
            return;
        }

        if let Some(txt) = data.text.filter(|s| !s.is_empty()) {
            let uri_files = scry_plugin_sdk::parse_clipboard_file_uris(&txt);
            if !uri_files.is_empty() {
                for p in uri_files {
                    self.attach_path_to_draft(is_private, p);
                }
                return;
            }
            let trimmed_path = scry_plugin_sdk::normalize_local_file_path(PathBuf::from(txt.trim()));
            if trimmed_path.is_file() {
                self.attach_path_to_draft(is_private, trimmed_path);
                return;
            }
            let lane = self.composer_lane_mut(is_private);
            if !lane.draft.text.is_empty() && !lane.draft.text.ends_with(char::is_whitespace) {
                lane.draft.text.push(' ');
            }
            lane.draft.text.push_str(&txt);
            lane.status_error = None;
            self.persist_normal_draft_if_allowed(is_private);
        }
    }

    pub(crate) fn focused_post_in_tab(
        &self,
        state: &PluginStateRef<'_, XRoute, XTabSession>,
        tab_id: TabId,
    ) -> Option<XPost> {
        let tab = state.tab(tab_id)?;
        if let Some(XSubKey::NestedPost { path, .. }) = tab.stream.sub_focus
            && let Some(nested_post) = tab.find_post(path.leaf_id())
        {
            return Some(nested_post.clone());
        }
        let items = self.projected_items_for_tab(tab);
        match items.get(tab.stream.focused_idx)? {
            XStreamItem::Post { post, .. } | XStreamItem::CollapsedFilterStub { post, .. } => {
                Some((**post).clone())
            }
            XStreamItem::ShowMoreReplies { .. }
            | XStreamItem::Trend { .. }
            | XStreamItem::LoadMoreTimeline { .. } => None,
        }
    }

    pub(crate) fn handle_composer_or_interaction_keybind(
        &mut self,
        action_id: &str,
        active_tab: Option<TabId>,
        ctx_is_private: bool,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> Option<PluginOutcome<XRoute, XMessage>> {
        let is_priv =
            ctx_is_private || active_tab.is_some_and(|tid| state.is_tab_private(tid));
        if let Some(shared) = SharedStreamAction::from_action_id(action_id) {
            return match shared {
                SharedStreamAction::OpenComposer => {
                    let lane = self.composer_lane_mut(is_priv);
                    if lane.draft.is_empty() {
                        lane.draft.target = XDraftTarget::NewPost;
                    }
                    Some(open_composer_outcome())
                }
                SharedStreamAction::ReplyPost => {
                    if let Some(tid) = active_tab
                        && let Some(post) = self.focused_post_in_tab(state, tid)
                    {
                        let lane = self.composer_lane_mut(is_priv);
                        lane.draft.target = XDraftTarget::Reply {
                            status_id: post.status_id,
                            author_handle: post.author.handle,
                        };
                        self.persist_normal_draft_if_allowed(is_priv);
                    }
                    Some(open_composer_outcome())
                }
                SharedStreamAction::DeletePost => {
                    let tid = active_tab?;
                    let post = self.focused_post_in_tab(state, tid)?;
                    if self.is_own_post(&post, is_priv)
                        && let Some(tab) = state.tab_mut(tid)
                    {
                        tab.pending_delete_confirm = Some(post.status_id);
                    }
                    Some(PluginOutcome::none())
                }
                SharedStreamAction::SubmitComposer => {
                    if !state.topology.is_panel_open(X_COMPOSER_PANEL_KEY) {
                        return None;
                    }
                    self.handle_composer_message(
                        is_priv,
                        state,
                        XMessage::SubmitComposerDraft {
                            is_private: is_priv,
                            active_tab,
                        },
                    )
                }
                SharedStreamAction::PasteComposer => {
                    if !state.topology.is_panel_open(X_COMPOSER_PANEL_KEY) {
                        return None;
                    }
                    self.handle_composer_message(
                        is_priv,
                        state,
                        XMessage::PasteDraftFromClipboard {
                            is_private: is_priv,
                        },
                    )
                }
                SharedStreamAction::AttachComposer => {
                    if !state.topology.is_panel_open(X_COMPOSER_PANEL_KEY) {
                        return None;
                    }
                    self.handle_composer_message(
                        is_priv,
                        state,
                        XMessage::RequestDraftFilePicker {
                            is_private: is_priv,
                        },
                    )
                }
                _ => None,
            };
        }
        match action_id {
            ACTION_QUOTE_FOCUSED => {
                if let Some(tid) = active_tab
                    && let Some(post) = self.focused_post_in_tab(state, tid)
                {
                    let lane = self.composer_lane_mut(is_priv);
                    lane.draft.target = XDraftTarget::QuotePost {
                        status_id: post.status_id,
                        author_handle: post.author.handle,
                    };
                    self.persist_normal_draft_if_allowed(is_priv);
                }
                Some(open_composer_outcome())
            }
            ACTION_LIKE_FOCUSED => {
                let tid = active_tab?;
                let post = self.focused_post_in_tab(state, tid)?;
                Some(self.handle_toggle_like(tid, post.status_id, state))
            }
            ACTION_BOOKMARK_FOCUSED => {
                let tid = active_tab?;
                let post = self.focused_post_in_tab(state, tid)?;
                Some(self.handle_toggle_bookmark(tid, post.status_id, state))
            }
            ACTION_REPOST_FOCUSED => {
                let tid = active_tab?;
                let post = self.focused_post_in_tab(state, tid)?;
                if let Some(tab) = state.tab_mut(tid) {
                    tab.pending_repost_confirm = Some(post.status_id);
                }
                Some(PluginOutcome::none())
            }
            ACTION_TOGGLE_LONG_FORM => {
                if !state.topology.is_panel_open(X_COMPOSER_PANEL_KEY) {
                    return None;
                }
                let next_lf = !self.composer_lane(is_priv).draft.long_form;
                self.handle_composer_message(
                    is_priv,
                    state,
                    XMessage::ComposerToggleLongForm {
                        is_private: is_priv,
                        enabled: next_lf,
                    },
                )
            }
            ACTION_RESET_COMPOSER_TO_NEW_POST => {
                if !state.topology.is_panel_open(X_COMPOSER_PANEL_KEY) {
                    return None;
                }
                self.handle_composer_message(
                    is_priv,
                    state,
                    XMessage::ResetComposerTargetToNew {
                        is_private: is_priv,
                    },
                )
            }
            _ => None,
        }
    }

    pub(crate) fn handle_toggle_like(
        &mut self,
        tab_id: TabId,
        status_id: u64,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let is_priv = state.is_tab_private(tab_id);
        let Some((prev_liked, prev_count, target_liked)) = state
            .tab_mut(tab_id)
            .and_then(|t| t.find_post_mut(status_id))
            .map(|p| {
                let prev_l = p.liked;
                let prev_c = p.like_count;
                let next_l = !prev_l;
                p.liked = next_l;
                p.like_count = if next_l {
                    prev_c.saturating_add(1)
                } else {
                    prev_c.saturating_sub(1)
                };
                (prev_l, prev_c, next_l)
            })
        else {
            return PluginOutcome::none();
        };

        for cid in self.related_tab_ids(tab_id, state) {
            if let Some(p) = state.tab_mut(cid).and_then(|t| t.find_post_mut(status_id)) {
                p.liked = target_liked;
                p.like_count = if target_liked {
                    prev_count.saturating_add(1)
                } else {
                    prev_count.saturating_sub(1)
                };
            }
        }

        let client = self.client.clone();
        let sandboxed = self.is_sandboxed;
        PluginOutcome::from_task(PluginTask::future(async move {
            let result = if target_liked {
                like_post(&client, status_id, is_priv, sandboxed).await
            } else {
                unlike_post(&client, status_id, is_priv, sandboxed).await
            };
            XMessage::LikeMutationFinished {
                tab_id,
                status_id,
                prev_liked,
                prev_count,
                result,
            }
        }))
    }

    pub(crate) fn handle_toggle_bookmark(
        &mut self,
        tab_id: TabId,
        status_id: u64,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let is_priv = state.is_tab_private(tab_id);
        let Some((prev_bookmarked, prev_count, target_bookmarked)) = state
            .tab_mut(tab_id)
            .and_then(|t| t.find_post_mut(status_id))
            .map(|p| {
                let prev_b = p.bookmarked;
                let prev_c = p.bookmark_count;
                let next_b = !prev_b;
                p.bookmarked = next_b;
                p.bookmark_count = if next_b {
                    prev_c.saturating_add(1)
                } else {
                    prev_c.saturating_sub(1)
                };
                (prev_b, prev_c, next_b)
            })
        else {
            return PluginOutcome::none();
        };

        for cid in self.related_tab_ids(tab_id, state) {
            if let Some(p) = state.tab_mut(cid).and_then(|t| t.find_post_mut(status_id)) {
                p.bookmarked = target_bookmarked;
                p.bookmark_count = if target_bookmarked {
                    prev_count.saturating_add(1)
                } else {
                    prev_count.saturating_sub(1)
                };
            }
        }

        let client = self.client.clone();
        let sandboxed = self.is_sandboxed;
        PluginOutcome::from_task(PluginTask::future(async move {
            let result = if target_bookmarked {
                bookmark_post(&client, status_id, is_priv, sandboxed).await
            } else {
                unbookmark_post(&client, status_id, is_priv, sandboxed).await
            };
            XMessage::BookmarkMutationFinished {
                tab_id,
                status_id,
                prev_bookmarked,
                prev_count,
                result,
            }
        }))
    }

    pub(crate) fn handle_composer_message(
        &mut self,
        ctx_is_private: bool,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
        msg: XMessage,
    ) -> Option<PluginOutcome<XRoute, XMessage>> {
        match msg {
            XMessage::ToggleComposerPanel => Some(PluginOutcome::none().with_panel_action(
                PluginPanelAction::Toggle {
                    panel_key: X_COMPOSER_PANEL_KEY.to_string(),
                },
            )),
            XMessage::OpenComposerNewPost => {
                let lane = self.composer_lane_mut(ctx_is_private);
                lane.draft.target = XDraftTarget::NewPost;
                self.persist_normal_draft_if_allowed(ctx_is_private);
                Some(open_composer_outcome())
            }
            XMessage::OpenComposerReply {
                tab_id,
                status_id,
                author_handle,
            } => {
                let is_priv =
                    ctx_is_private || tab_id.is_some_and(|tid| state.is_tab_private(tid));
                if let Some(tid) = tab_id
                    && let Some(tab) = state.tab_mut(tid)
                {
                    tab.pending_repost_confirm = None;
                }
                let lane = self.composer_lane_mut(is_priv);
                lane.draft.target = XDraftTarget::Reply {
                    status_id,
                    author_handle,
                };
                self.persist_normal_draft_if_allowed(is_priv);
                Some(open_composer_outcome())
            }
            XMessage::OpenComposerQuote {
                tab_id,
                status_id,
                author_handle,
            } => {
                let is_priv =
                    ctx_is_private || tab_id.is_some_and(|tid| state.is_tab_private(tid));
                if let Some(tid) = tab_id
                    && let Some(tab) = state.tab_mut(tid)
                {
                    tab.pending_repost_confirm = None;
                }
                let lane = self.composer_lane_mut(is_priv);
                lane.draft.target = XDraftTarget::QuotePost {
                    status_id,
                    author_handle,
                };
                self.persist_normal_draft_if_allowed(is_priv);
                Some(open_composer_outcome())
            }
            XMessage::ResetComposerTargetToNew { is_private } => {
                let lane = self.composer_lane_mut(is_private);
                lane.draft.target = XDraftTarget::NewPost;
                self.persist_normal_draft_if_allowed(is_private);
                Some(PluginOutcome::none())
            }
            XMessage::ComposerTextChanged { is_private, text } => {
                let lane = self.composer_lane_mut(is_private);
                lane.draft.text = text;
                lane.status_error = None;
                self.persist_normal_draft_if_allowed(is_private);
                Some(PluginOutcome::none())
            }
            XMessage::ComposerToggleLongForm {
                is_private,
                enabled,
            } => {
                let lane = self.composer_lane_mut(is_private);
                lane.draft.long_form = enabled;
                lane.status_error = None;
                self.persist_normal_draft_if_allowed(is_private);
                Some(PluginOutcome::none())
            }
            XMessage::RequestDraftFilePicker { is_private } => {
                Some(PluginOutcome::none().with_file_dialog(FileDialogRequest::open_file(
                    "Attach Media to X Post",
                    None,
                    "Images, GIF, or MP4 Video",
                    ["jpg", "jpeg", "png", "webp", "gif", "mp4"],
                    move |picked| XMessage::DraftFilePicked {
                        is_private,
                        path: picked,
                    },
                )))
            }
            XMessage::DraftFilePicked { is_private, path } => {
                if let Some(p) = path {
                    self.attach_path_to_draft(is_private, p);
                }
                Some(PluginOutcome::none())
            }
            XMessage::PasteDraftFromClipboard { is_private } => {
                Some(PluginOutcome::none().with_clipboard_read(ClipboardReadRequest::new(
                    ClipboardReadKind::TextOrImage,
                    move |data| XMessage::DraftClipboardRead { is_private, data },
                )))
            }
            XMessage::DraftClipboardRead { is_private, data } => {
                self.attach_clipboard_data_to_draft(is_private, data);
                Some(PluginOutcome::none())
            }
            XMessage::SetDraftAttachmentAltText {
                is_private,
                index,
                alt_text,
            } => {
                let lane = self.composer_lane_mut(is_private);
                if let Some(att) = lane.draft.attachments.get_mut(index) {
                    att.alt_text = alt_text;
                    lane.status_error = None;
                    self.persist_normal_draft_if_allowed(is_private);
                }
                Some(PluginOutcome::none())
            }
            XMessage::RemoveDraftAttachment { is_private, index } => {
                let lane = self.composer_lane_mut(is_private);
                if index < lane.draft.attachments.len() {
                    lane.draft.attachments.remove(index);
                    lane.status_error = None;
                    self.persist_normal_draft_if_allowed(is_private);
                }
                Some(PluginOutcome::none())
            }
            XMessage::ClearComposerDraft { is_private } => {
                let lane = self.composer_lane_mut(is_private);
                lane.draft = XDraft::default();
                lane.status_error = None;
                lane.auth_recovery = None;
                self.persist_normal_draft_if_allowed(is_private);
                Some(PluginOutcome::none())
            }
            XMessage::SubmitComposerDraft {
                is_private,
                active_tab,
            } => {
                let lane = self.composer_lane_mut(is_private);
                if lane.submitting {
                    return Some(PluginOutcome::none());
                }
                if let Err(val_err) = validate_draft_for_submission(&lane.draft) {
                    lane.status_error = Some(val_err.to_string());
                    return Some(PluginOutcome::none());
                }
                lane.submitting = true;
                lane.status_error = None;
                lane.auth_recovery = None;
                let draft_snapshot = lane.draft.clone();
                let client = self.client.clone();
                let sandboxed = self.is_sandboxed;
                Some(PluginOutcome::from_task(PluginTask::future(async move {
                    let result = publish_draft(&client, &draft_snapshot, is_private, sandboxed)
                        .await
                        .map(Box::new);
                    XMessage::ComposerDraftSubmitted {
                        is_private,
                        active_tab,
                        result,
                    }
                })))
            }
            XMessage::ComposerDraftSubmitted {
                is_private,
                active_tab,
                result,
            } => {
                match result {
                    Ok(created_box) => {
                        let created = *created_box;
                        let lane = self.composer_lane_mut(is_private);
                        lane.submitting = false;
                        lane.status_error = None;
                        lane.auth_recovery = None;
                        lane.draft = XDraft::default();
                        self.persist_normal_draft_if_allowed(is_private);

                        if let Some(tid) = active_tab
                            && let Some(tab) = state.tab_mut(tid)
                            && let Some(th) = tab.thread_mut()
                            && created
                                .in_reply_to_status_id
                                .is_some_and(|parent_id| th.contains_status(parent_id))
                            && !th.contains_status(created.status_id)
                        {
                            th.replies.push((created, 1));
                        }
                        Some(PluginOutcome::none())
                    }
                    Err(err) => {
                        let fallback_url = active_tab
                            .and_then(|tid| state.route(tid).map(XRoute::canonical_url))
                            .unwrap_or_else(|| self.endpoints.web_home_url());
                        let recovery =
                            err.to_auth_recovery_with_endpoints(&self.endpoints, &fallback_url);
                        let lane = self.composer_lane_mut(is_private);
                        lane.submitting = false;
                        lane.status_error = Some(format!("{err:?}"));
                        lane.auth_recovery = recovery.clone();
                        if let (Some(tid), Some(rec)) = (active_tab, recovery)
                            && let Some(tab) = state.tab_mut(tid)
                        {
                            tab.auth_recovery = Some(rec);
                        }
                        Some(PluginOutcome::none())
                    }
                }
            }
            XMessage::ComposerOpenAuthRecoveryBrowser { is_private } => {
                let target_url = self
                    .composer_lane(is_private)
                    .auth_recovery
                    .as_ref()
                    .map(|r| r.browser_url.clone())
                    .unwrap_or_else(|| self.endpoints.web_home_url());
                Some(PluginOutcome::none().with_auth_recovery(AuthRecoveryRequest {
                    tab_id: None,
                    sub_key: None,
                    is_private,
                    domain: "x.com".to_string(),
                    browser_url: target_url,
                    action: AuthRecoveryAction::OpenBrowser,
                    sandbox_browser_dirs: Vec::new(),
                }))
            }
            XMessage::ComposerImportCookiesFromBrowser { is_private } => {
                let report = self
                    .cookie_store
                    .import_from_local_browsers(self.is_sandboxed, is_private);
                if !is_private && report.imported_count > 0 {
                    self.cookie_store.save_nonblocking(self.is_sandboxed);
                }
                self.client.reset_circuit_breaker();
                if report.imported_count > 0 {
                    let lane = self.composer_lane_mut(is_private);
                    lane.auth_recovery = None;
                    lane.status_error = None;
                }
                Some(PluginOutcome::none())
            }
            XMessage::ToggleLikePost { tab_id, status_id } => {
                Some(self.handle_toggle_like(tab_id, status_id, state))
            }
            XMessage::LikeMutationFinished {
                tab_id,
                status_id,
                prev_liked,
                prev_count,
                result,
            } => {
                if let Err(err) = result {
                    let canonical = state
                        .route(tab_id)
                        .map(XRoute::canonical_url)
                        .unwrap_or_else(|| self.endpoints.web_home_url());
                    if let Some(tab) = state.tab_mut(tab_id) {
                        if let Some(p) = tab.find_post_mut(status_id) {
                            p.liked = prev_liked;
                            p.like_count = prev_count;
                        }
                        if let Some(rec) =
                            err.to_auth_recovery_with_endpoints(&self.endpoints, &canonical)
                        {
                            tab.auth_recovery = Some(rec);
                        }
                    }
                }
                Some(PluginOutcome::none())
            }
            XMessage::ToggleBookmarkPost { tab_id, status_id } => {
                Some(self.handle_toggle_bookmark(tab_id, status_id, state))
            }
            XMessage::BookmarkMutationFinished {
                tab_id,
                status_id,
                prev_bookmarked,
                prev_count,
                result,
            } => {
                if let Err(err) = result {
                    let canonical = state
                        .route(tab_id)
                        .map(XRoute::canonical_url)
                        .unwrap_or_else(|| self.endpoints.web_home_url());
                    if let Some(tab) = state.tab_mut(tab_id) {
                        if let Some(p) = tab.find_post_mut(status_id) {
                            p.bookmarked = prev_bookmarked;
                            p.bookmark_count = prev_count;
                        }
                        if let Some(rec) =
                            err.to_auth_recovery_with_endpoints(&self.endpoints, &canonical)
                        {
                            tab.auth_recovery = Some(rec);
                        }
                    }
                }
                Some(PluginOutcome::none())
            }
            XMessage::PromptRepostChoice { tab_id, status_id } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.pending_repost_confirm = Some(status_id);
                    tab.pending_delete_confirm = None;
                }
                Some(PluginOutcome::none())
            }
            XMessage::CancelRepostPrompt { tab_id } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.pending_repost_confirm = None;
                }
                Some(PluginOutcome::none())
            }
            XMessage::ConfirmRepost { tab_id, status_id } => {
                let is_priv = state.is_tab_private(tab_id);
                let Some((prev_reposted, prev_count, target_reposted)) =
                    state.tab_mut(tab_id).and_then(|t| {
                        t.pending_repost_confirm = None;
                        let p = t.find_post_mut(status_id)?;
                        let prev_r = p.reposted;
                        let prev_c = p.repost_count;
                        let next_r = !prev_r;
                        p.reposted = next_r;
                        p.repost_count = if next_r {
                            prev_c.saturating_add(1)
                        } else {
                            prev_c.saturating_sub(1)
                        };
                        Some((prev_r, prev_c, next_r))
                    })
                else {
                    return Some(PluginOutcome::none());
                };
                for cid in self.related_tab_ids(tab_id, state) {
                    if let Some(p) = state.tab_mut(cid).and_then(|t| t.find_post_mut(status_id)) {
                        p.reposted = target_reposted;
                        p.repost_count = if target_reposted {
                            prev_count.saturating_add(1)
                        } else {
                            prev_count.saturating_sub(1)
                        };
                    }
                }

                let client = self.client.clone();
                let sandboxed = self.is_sandboxed;
                Some(PluginOutcome::from_task(PluginTask::future(async move {
                    let result = if target_reposted {
                        repost_post(&client, status_id, is_priv, sandboxed).await
                    } else {
                        unrepost_post(&client, status_id, is_priv, sandboxed).await
                    };
                    XMessage::RepostMutationFinished {
                        tab_id,
                        status_id,
                        prev_reposted,
                        prev_count,
                        result,
                    }
                })))
            }
            XMessage::RepostMutationFinished {
                tab_id,
                status_id,
                prev_reposted,
                prev_count,
                result,
            } => {
                if let Err(err) = result {
                    let canonical = state
                        .route(tab_id)
                        .map(XRoute::canonical_url)
                        .unwrap_or_else(|| self.endpoints.web_home_url());
                    if let Some(tab) = state.tab_mut(tab_id) {
                        if let Some(p) = tab.find_post_mut(status_id) {
                            p.reposted = prev_reposted;
                            p.repost_count = prev_count;
                        }
                        if let Some(rec) =
                            err.to_auth_recovery_with_endpoints(&self.endpoints, &canonical)
                        {
                            tab.auth_recovery = Some(rec);
                        }
                    }
                }
                Some(PluginOutcome::none())
            }
            XMessage::PromptDeletePost { tab_id, status_id } => {
                let is_priv = state.is_tab_private(tab_id);
                let is_owned = state
                    .tab(tab_id)
                    .and_then(|t| t.find_post(status_id))
                    .is_some_and(|p| self.is_own_post(p, is_priv));
                if is_owned && let Some(tab) = state.tab_mut(tab_id) {
                    tab.pending_delete_confirm = Some(status_id);
                    tab.pending_repost_confirm = None;
                }
                Some(PluginOutcome::none())
            }
            XMessage::CancelDeletePrompt { tab_id } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.pending_delete_confirm = None;
                }
                Some(PluginOutcome::none())
            }
            XMessage::ConfirmDeletePost { tab_id, status_id } => {
                let is_priv = state.is_tab_private(tab_id);
                let is_owned = state
                    .tab(tab_id)
                    .and_then(|t| t.find_post(status_id))
                    .is_some_and(|p| self.is_own_post(p, is_priv));
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.pending_delete_confirm = None;
                }
                if !is_owned {
                    return Some(PluginOutcome::none());
                }
                let client = self.client.clone();
                let sandboxed = self.is_sandboxed;
                Some(PluginOutcome::from_task(PluginTask::future(async move {
                    let result = delete_post(&client, status_id, is_priv, sandboxed).await;
                    XMessage::DeletePostFinished {
                        tab_id,
                        status_id,
                        result,
                    }
                })))
            }
            XMessage::DeletePostFinished {
                tab_id,
                status_id,
                result,
            } => {
                let canonical = state
                    .route(tab_id)
                    .map(XRoute::canonical_url)
                    .unwrap_or_else(|| self.endpoints.web_home_url());
                match result {
                    Ok(()) => {
                        if let Some(tab) = state.tab_mut(tab_id) {
                            tab.remove_post(status_id);
                        }
                        for cid in self.related_tab_ids(tab_id, state) {
                            if let Some(ctab) = state.tab_mut(cid) {
                                ctab.remove_post(status_id);
                            }
                        }
                    }
                    Err(err) => {
                        if let Some(tab) = state.tab_mut(tab_id) {
                            if let Some(rec) =
                                err.to_auth_recovery_with_endpoints(&self.endpoints, &canonical)
                            {
                                tab.auth_recovery = Some(rec);
                            }
                            tab.error_message = Some(format!("Failed to delete post: {err:?}"));
                        }
                    }
                }
                Some(PluginOutcome::none())
            }
            _ => None,
        }
    }
}
