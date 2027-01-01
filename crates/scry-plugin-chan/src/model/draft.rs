use std::fmt;
use std::path::PathBuf;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::model::api::posting::{ImageTextCaptcha, PostSubmissionRequest, PostWriteError};
use crate::model::api::{CaptchaChallenge, ChanDialect, ChanSite, SiteId};
use crate::model::tab::{ChanRoute, TabKind};

/// Capability profile of a `ChanSite` / board governing Quick Reply composition and deletion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteCapabilities {
    pub supports_posting: bool,
    pub max_attachments_per_post: usize,
    pub max_deletion_password_chars: usize,
    pub requires_new_thread_comment: bool,
    pub requires_new_thread_file: bool,
    pub supports_sage_field: bool,
    pub supports_file_only_delete: bool,
}

impl Default for SiteCapabilities {
    fn default() -> Self {
        Self::four_chan()
    }
}

impl SiteCapabilities {
    pub const fn four_chan() -> Self {
        Self {
            supports_posting: true,
            max_attachments_per_post: 1,
            max_deletion_password_chars: 16,
            requires_new_thread_comment: false,
            requires_new_thread_file: true,
            supports_sage_field: false,
            supports_file_only_delete: true,
        }
    }

    pub const fn lynx_chan() -> Self {
        Self {
            supports_posting: true,
            max_attachments_per_post: 5,
            max_deletion_password_chars: 8,
            requires_new_thread_comment: true,
            requires_new_thread_file: false,
            supports_sage_field: true,
            supports_file_only_delete: true,
        }
    }

    pub const fn umi_galaxy() -> Self {
        Self {
            supports_posting: false,
            max_attachments_per_post: 0,
            max_deletion_password_chars: 0,
            requires_new_thread_comment: false,
            requires_new_thread_file: false,
            supports_sage_field: false,
            supports_file_only_delete: false,
        }
    }

    pub const fn for_dialect(dialect: ChanDialect) -> Self {
        match dialect {
            ChanDialect::FourChan => Self::four_chan(),
            ChanDialect::LynxChan => Self::lynx_chan(),
            ChanDialect::UmiGalaxy => Self::umi_galaxy(),
        }
    }

    /// Truncates `raw` cleanly on UTF-8 scalar boundaries to `self.max_deletion_password_chars`.
    pub fn cap_deletion_password(&self, raw: &str) -> String {
        raw.trim()
            .chars()
            .take(self.max_deletion_password_chars)
            .collect()
    }
}

/// Source payload for an individual file or clipboard image attached to a [`PostDraft`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DraftAttachmentSource {
    DiskFile(PathBuf),
    ClipboardPng {
        filename: String,
        png_bytes: Vec<u8>,
    },
}

/// Individual file attachment staged in a [`PostDraft`] (`0..=max_attachments_per_post`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftAttachment {
    pub source: DraftAttachmentSource,
}

impl DraftAttachment {
    pub fn from_path(path: PathBuf) -> Self {
        Self {
            source: DraftAttachmentSource::DiskFile(
                scry_plugin_sdk::normalize_local_file_path(path),
            ),
        }
    }

    pub fn from_clipboard_png(filename: impl Into<String>, png_bytes: Vec<u8>) -> Self {
        let name = filename.into();
        let clean = if name.trim().is_empty() {
            "clipboard.png".to_string()
        } else {
            name
        };
        Self {
            source: DraftAttachmentSource::ClipboardPng {
                filename: clean,
                png_bytes,
            },
        }
    }

    pub fn display_name(&self) -> String {
        match &self.source {
            DraftAttachmentSource::DiskFile(path) => path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("attachment")
                .to_string(),
            DraftAttachmentSource::ClipboardPng { filename, .. } => filename.clone(),
        }
    }

    pub fn is_clipboard_png(&self) -> bool {
        matches!(self.source, DraftAttachmentSource::ClipboardPng { .. })
    }

    pub fn disk_path(&self) -> Option<&PathBuf> {
        match &self.source {
            DraftAttachmentSource::DiskFile(p) => Some(p),
            DraftAttachmentSource::ClipboardPng { .. } => None,
        }
    }

    pub fn clipboard_png_bytes(&self) -> Option<&[u8]> {
        match &self.source {
            DraftAttachmentSource::DiskFile(_) => None,
            DraftAttachmentSource::ClipboardPng { png_bytes, .. } => Some(png_bytes.as_slice()),
        }
    }
}

/// Active LynxChan block-bypass state tracked on a [`PostDraft`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftBlockBypassState {
    pub can_renew_via_captcha: bool,
    pub domain: String,
}

/// Toolkit-free CAPTCHA / anti-abuse prompt state projected for `QuickReply`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptchaPrompt {
    NotRequired {
        reason: String,
    },
    FourChanTwister {
        challenge: Option<CaptchaChallenge>,
    },
    ImageText {
        challenge: Option<ImageTextCaptcha>,
    },
    BlockBypassRequired {
        can_renew_via_captcha: bool,
        domain: String,
        challenge: Option<ImageTextCaptcha>,
    },
}

/// Urgency level of the remaining CAPTCHA TTL badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptchaTtlUrgency {
    Normal,
    ExpiringSoon,
    Expired,
}

/// Typed recovery action surfaced inside a Quick Reply error or anti-bot banner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickReplyRecoveryAction {
    OpenAuthSettings {
        label: String,
    },
    OpenBlockedFaq {
        label: String,
    },
    OpenInBrowser {
        label: String,
        url: String,
    },
    ImportBrowserCookies {
        label: String,
        domain: String,
    },
    PasteClipboardCookies {
        label: String,
        domain: String,
    },
}

/// Structured classification of a Quick Reply error state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickReplyErrorKind {
    Generic,
    EmailVerificationRequired,
    BrowserClearanceRequired {
        domain: String,
        open_url: String,
    },
}

/// Projected error banner in [`QuickReplyViewSpec`] (zero error-substring sniffing in UI views).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickReplyErrorBanner {
    pub message: String,
    pub helper_text: Option<String>,
    pub kind: QuickReplyErrorKind,
    pub actions: Vec<QuickReplyRecoveryAction>,
}

impl QuickReplyErrorBanner {
    pub fn from_message_and_kind(message: String, kind: QuickReplyErrorKind) -> Self {
        match &kind {
            QuickReplyErrorKind::Generic => Self {
                message,
                helper_text: None,
                kind,
                actions: Vec::new(),
            },
            QuickReplyErrorKind::EmailVerificationRequired => Self {
                message,
                helper_text: Some(
                    "Verify your email or import posting cookies in Auth Settings to bypass IP range blocks & cooldowns."
                        .to_string(),
                ),
                kind,
                actions: vec![
                    QuickReplyRecoveryAction::OpenAuthSettings {
                        label: "🔐 Auth Settings".to_string(),
                    },
                    QuickReplyRecoveryAction::OpenBlockedFaq {
                        label: "ℹ More Info".to_string(),
                    },
                ],
            },
            QuickReplyErrorKind::BrowserClearanceRequired { domain, open_url } => Self {
                message,
                helper_text: Some(format!(
                    "Complete the browser check for {domain} and import or paste your cookies (Proof-of-Work is never solved automatically)."
                )),
                actions: vec![
                    QuickReplyRecoveryAction::OpenInBrowser {
                        label: "Open in Browser".to_string(),
                        url: open_url.clone(),
                    },
                    QuickReplyRecoveryAction::ImportBrowserCookies {
                        label: "Import Cookies".to_string(),
                        domain: domain.clone(),
                    },
                    QuickReplyRecoveryAction::PasteClipboardCookies {
                        label: "Paste Cookies".to_string(),
                        domain: domain.clone(),
                    },
                    QuickReplyRecoveryAction::OpenAuthSettings {
                        label: "Auth Settings".to_string(),
                    },
                ],
                kind,
            },
        }
    }
}

/// Classifies a raw server error message at the domain boundary when a caller only supplied a `String`.
pub fn classify_raw_posting_error(err: &str, site: &ChanSite) -> QuickReplyErrorKind {
    let low = err.to_ascii_lowercase();
    if site.dialect == ChanDialect::LynxChan {
        if low.contains("powblock")
            || low.contains("cloudflare")
            || low.contains("validatebypass")
            || low.contains("attack-mode")
        {
            return QuickReplyErrorKind::BrowserClearanceRequired {
                domain: site.primary_cookie_domain(),
                open_url: site.html_base_url(),
            };
        }
        return QuickReplyErrorKind::Generic;
    }
    if low.contains("verify")
        || low.contains("e-mail")
        || low.contains("email")
        || low.contains("signin")
        || low.contains("blocked")
    {
        QuickReplyErrorKind::EmailVerificationRequired
    } else {
        QuickReplyErrorKind::Generic
    }
}

/// Projected attachment item for rendering in `QuickReply`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickReplyAttachmentSpec {
    pub index: usize,
    pub display_name: String,
    pub is_clipboard_png: bool,
    pub disk_path: Option<PathBuf>,
    pub clipboard_png: Option<Vec<u8>>,
}

/// Complete toolkit-free projection of the Quick Reply / New Thread composer for a tab.
#[derive(Debug, Clone, PartialEq)]
pub struct QuickReplyViewSpec {
    pub site_id: SiteId,
    pub capabilities: SiteCapabilities,
    pub header_title: String,
    pub preferred_docked_height: f32,
    pub estimated_bottom_height: f32,
    pub destination_options: Vec<PostDestinationOption>,
    pub selected_destination: Option<PostDestinationOption>,
    pub is_new_thread: bool,
    pub is_dead_target: bool,
    pub show_subject_row: bool,
    pub is_sage: bool,
    pub comment_char_count: usize,
    pub comment_line_count: usize,
    pub attachments: Vec<QuickReplyAttachmentSpec>,
    pub can_add_more_attachments: bool,
    pub file_input_display: String,
    pub file_input_placeholder: String,
    pub captcha_prompt: CaptchaPrompt,
    pub captcha_load_button_label: String,
    pub captcha_ttl_badge: Option<(String, CaptchaTtlUrgency)>,
    pub captcha_focus_button_label: Option<String>,
    pub error_banner: Option<QuickReplyErrorBanner>,
    pub info_banner: Option<String>,
    pub submit_button_label: String,
    pub submit_enabled: bool,
    /// Native 4chan `board_flags` dropdown options `(code, label)` when supported by the target board.
    pub board_flag_options: Vec<(String, String)>,
    /// Currently selected native `board_flag` code (`""` / `"0"` for Geographic Location / None).
    pub selected_board_flag: String,
    /// Display label for the Extra Flag per-post override checkbox (`Some("L1 / L2")` when
    /// ExtraFlag submission is enabled, non-private, supported 4chan board, and region >= 2 levels).
    pub extra_flag_label: Option<String>,
    /// Whether the Extra Flag will be submitted for this post.
    pub extra_flag_checked: bool,
    /// True when a non-geographic `board_flag` is selected, suppressing Extra Flag submission.
    pub extra_flag_geo_required: bool,
    /// True when the destination board supports `[math]` / `[eqn]` TeX tags.
    pub enable_math_tags: bool,
}

/// Target board and optional parent thread for a `PostDraft` submission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostDestination {
    NewThread { board_code: String },
    Reply { board_code: String, thread_no: u64 },
}

impl PostDestination {
    /// Returns the board code without leading/trailing slashes.
    pub fn board_code(&self) -> &str {
        match self {
            PostDestination::NewThread { board_code }
            | PostDestination::Reply { board_code, .. } => board_code.trim_matches('/'),
        }
    }

    /// Returns `Some(thread_no)` when replying to an existing thread, or `None` for a new thread.
    pub fn thread_no(&self) -> Option<u64> {
        match self {
            PostDestination::NewThread { .. } => None,
            PostDestination::Reply { thread_no, .. } => Some(*thread_no),
        }
    }

    /// Returns `true` when creating a new thread (`resto = 0`).
    pub fn is_new_thread(&self) -> bool {
        matches!(self, PostDestination::NewThread { .. })
    }

    /// Returns `true` when `self` and `other` point to the same destination (case-insensitive board code).
    pub fn same_target(&self, other: &Self) -> bool {
        match (self, other) {
            (
                PostDestination::NewThread { board_code: a },
                PostDestination::NewThread { board_code: b },
            ) => a.trim_matches('/').eq_ignore_ascii_case(b.trim_matches('/')),
            (
                PostDestination::Reply {
                    board_code: a,
                    thread_no: t1,
                },
                PostDestination::Reply {
                    board_code: b,
                    thread_no: t2,
                },
            ) => t1 == t2 && a.trim_matches('/').eq_ignore_ascii_case(b.trim_matches('/')),
            _ => false,
        }
    }

    /// Returns `true` when `self` and `other` share the same 4chan CAPTCHA scope (`(board_lower, is_new_thread)`).
    pub fn same_captcha_scope(&self, other: &Self) -> bool {
        self.board_code().eq_ignore_ascii_case(other.board_code())
            && self.is_new_thread() == other.is_new_thread()
    }
}

/// Formatted item in the Quick Reply `PostDestination` dropdown selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostDestinationOption {
    pub site: SiteId,
    pub destination: PostDestination,
    pub label: String,
    pub is_dead: bool,
}

impl fmt::Display for PostDestinationOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// Canonical header title for Quick Reply / New Thread composer panels.
pub fn format_quick_reply_header_title(
    destination: Option<&PostDestination>,
    site_id: Option<&SiteId>,
    default_site: Option<&SiteId>,
    tab_kind: &TabKind,
) -> String {
    let site_tag = match (site_id, default_site) {
        (Some(sid), Some(def)) if sid != def => format!("[{}] ", sid.as_str()),
        _ => String::new(),
    };
    if let Some(dest) = destination {
        return match dest {
            PostDestination::Reply {
                board_code,
                thread_no,
            } => format!(
                "Reply — {site_tag}/{}/ #{}",
                board_code.trim_matches('/'),
                thread_no
            ),
            PostDestination::NewThread { board_code } => {
                format!("New Thread — {site_tag}/{}/", board_code.trim_matches('/'))
            }
        };
    }
    match tab_kind {
        TabKind::View(ChanRoute::Thread {
            board_code,
            thread_no,
            ..
        }) => format!(
            "Reply — {site_tag}/{}/ #{}",
            board_code.trim_matches('/'),
            thread_no
        ),
        TabKind::View(ChanRoute::Board { board_code, .. })
        | TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
            format!("New Thread — {site_tag}/{}/", board_code.trim_matches('/'))
        }
        TabKind::Container => "Reply — Container".to_string(),
        _ => "Quick Reply".to_string(),
    }
}

/// Per-tab draft state for the Quick Reply / New Thread composer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PostDraft {
    pub is_open: bool,
    pub is_collapsed: bool,
    pub keep_open: bool,
    pub destination: Option<PostDestination>,
    pub destination_site: Option<SiteId>,
    pub preview_mode: bool,
    pub show_subject: bool,
    pub name: String,
    pub options: String,
    pub sage: bool,
    pub subject: String,
    pub comment: String,
    /// Optional UTF-8 byte selection/cursor range `(start_byte, end_byte)` within `self.comment`.
    /// When `None`, defaults to the end of `self.comment`.
    pub comment_cursor: Option<(usize, usize)>,
    pub file_path: Option<PathBuf>,
    pub clipboard_image_png: Option<Vec<u8>>,
    pub attachments: Vec<DraftAttachment>,
    pub pending_file_path_input: String,
    pub spoiler: bool,
    pub randomize_filename: bool,
    /// Selected native 4chan `board_flags` code (`""` or `"0"` = Geographic Location / None).
    pub selected_board_flag: String,
    /// Per-draft opt-out toggle for submitting the configured `ExtraFlag` after posting (`false`
    /// = send when enabled and geo flag is selected).
    pub suppress_extra_flag: bool,
    pub captcha_challenge: Option<CaptchaChallenge>,
    pub image_text_captcha: Option<ImageTextCaptcha>,
    pub block_bypass_state: Option<DraftBlockBypassState>,
    pub captcha_loaded_at: Option<Instant>,
    pub captcha_focused: bool,
    pub active_captcha_task_idx: usize,
    pub focused_captcha_item_idx: usize,
    pub captcha_slider_offset: f32,
    pub captcha_response: String,
    pub captcha_task_selections: Vec<Option<usize>>,
    pub is_loading_captcha: bool,
    pub is_submitting: bool,
    pub status_error: Option<String>,
    pub error_kind: Option<QuickReplyErrorKind>,
    pub status_info: Option<String>,
}

impl PostDraft {
    pub const CAPTCHA_RELOAD_COOLDOWN_SECS: u64 = 30;
    pub const MIN_PANEL_HEIGHT: f32 = 420.0;

    /// Returns the ordered list of `0..N` staged attachments, reconciling legacy single-attachment
    /// fields (`clipboard_image_png` / `file_path`) when callers mutated them directly.
    pub fn effective_attachments(&self) -> Vec<DraftAttachment> {
        if !self.attachments.is_empty() {
            return self.attachments.clone();
        }
        if let Some(ref png) = self.clipboard_image_png {
            let fname = self
                .file_path
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("clipboard.png");
            return vec![DraftAttachment::from_clipboard_png(fname, png.clone())];
        }
        if let Some(ref p) = self.file_path {
            return vec![DraftAttachment::from_path(p.clone())];
        }
        Vec::new()
    }

    pub fn has_attachments(&self) -> bool {
        !self.attachments.is_empty()
            || self.file_path.is_some()
            || self.clipboard_image_png.is_some()
    }

    fn ensure_attachments_hydrated(&mut self) {
        if self.attachments.is_empty()
            && (self.file_path.is_some() || self.clipboard_image_png.is_some())
        {
            self.attachments = self.effective_attachments();
        }
    }

    /// Synchronizes legacy `file_path` and `clipboard_image_png` with `self.attachments.first()`.
    pub fn sync_legacy_attachment_fields(&mut self) {
        match self.attachments.first().map(|a| &a.source) {
            Some(DraftAttachmentSource::DiskFile(path)) => {
                self.file_path = Some(path.clone());
                self.clipboard_image_png = None;
            }
            Some(DraftAttachmentSource::ClipboardPng {
                filename,
                png_bytes,
            }) => {
                self.file_path = Some(PathBuf::from(filename));
                self.clipboard_image_png = Some(png_bytes.clone());
            }
            None => {
                self.file_path = None;
                self.clipboard_image_png = None;
            }
        }
    }

    /// Adds or replaces an attachment respecting `max_attachments`:
    /// - When `max_attachments <= 1`: replaces any existing attachment in slot `0`.
    /// - When `max_attachments > 1`: appends up to `max_attachments`, returning `false` and setting
    ///   `status_error` if already at capacity.
    pub fn add_attachment(&mut self, att: DraftAttachment, max_attachments: usize) -> bool {
        let cap = max_attachments.max(1);
        self.ensure_attachments_hydrated();
        if cap == 1 {
            self.attachments.clear();
            self.attachments.push(att);
            self.sync_legacy_attachment_fields();
            return true;
        }
        if self.attachments.len() >= cap {
            self.set_structured_error(
                format!("Maximum of {cap} attachments reached for this post."),
                QuickReplyErrorKind::Generic,
            );
            return false;
        }
        self.attachments.push(att);
        self.sync_legacy_attachment_fields();
        true
    }

    /// Updates attachment state from the single-line file path text input.
    pub fn set_file_path_input(&mut self, raw_path: &str, max_attachments: usize) {
        if max_attachments > 1 {
            self.pending_file_path_input = raw_path.to_string();
            return;
        }
        let trimmed = raw_path.trim();
        if trimmed.is_empty() {
            self.clear_attachments();
            return;
        }
        let next = DraftAttachment::from_path(PathBuf::from(trimmed));
        self.attachments = vec![next];
        self.sync_legacy_attachment_fields();
    }

    /// Removes the attachment at `idx`, returning `true` if removed.
    pub fn remove_attachment(&mut self, idx: usize) -> bool {
        self.ensure_attachments_hydrated();
        if idx >= self.attachments.len() {
            return false;
        }
        self.attachments.remove(idx);
        self.sync_legacy_attachment_fields();
        true
    }

    /// Moves an attachment from `from` to `to`, returning `true` if reordered.
    pub fn move_attachment(&mut self, from: usize, to: usize) -> bool {
        self.ensure_attachments_hydrated();
        if from >= self.attachments.len() || to >= self.attachments.len() || from == to {
            return false;
        }
        let item = self.attachments.remove(from);
        self.attachments.insert(to, item);
        self.sync_legacy_attachment_fields();
        true
    }

    /// Clears all staged attachments.
    pub fn clear_attachments(&mut self) {
        self.attachments.clear();
        self.pending_file_path_input.clear();
        self.file_path = None;
        self.clipboard_image_png = None;
    }

    /// Returns `true` when no comment text or file/clipboard attachment has been entered.
    pub fn is_content_empty(&self) -> bool {
        self.comment.trim().is_empty() && !self.has_attachments()
    }

    pub fn set_structured_error(&mut self, msg: impl Into<String>, kind: QuickReplyErrorKind) {
        self.status_error = Some(msg.into());
        self.error_kind = Some(kind);
    }

    pub fn clear_error(&mut self) {
        self.status_error = None;
        self.error_kind = None;
    }

    /// Applies a typed [`PostWriteError`] onto the draft, activating `block_bypass_state` or
    /// structured recovery banners as appropriate.
    pub fn apply_write_error(&mut self, err: PostWriteError) {
        self.is_submitting = false;
        self.is_loading_captcha = false;
        match err {
            PostWriteError::BlockBypassRequired {
                can_renew_via_captcha,
                domain,
                open_url,
                message,
            } => {
                self.block_bypass_state = Some(DraftBlockBypassState {
                    can_renew_via_captcha,
                    domain: domain.clone(),
                });
                if can_renew_via_captcha {
                    self.set_structured_error(message, QuickReplyErrorKind::Generic);
                } else {
                    self.set_structured_error(
                        message,
                        QuickReplyErrorKind::BrowserClearanceRequired { domain, open_url },
                    );
                }
            }
            PostWriteError::BrowserClearanceRequired {
                domain,
                open_url,
                message,
            } => {
                self.set_structured_error(
                    message,
                    QuickReplyErrorKind::BrowserClearanceRequired { domain, open_url },
                );
            }
            PostWriteError::EmailVerificationRequired { message } => {
                self.set_structured_error(message, QuickReplyErrorKind::EmailVerificationRequired);
            }
            PostWriteError::Message(message) => {
                self.status_error = Some(message);
                self.error_kind = None;
            }
        }
    }

    /// Resets any loaded or in-flight CAPTCHA challenge state.
    pub fn clear_captcha_state(&mut self) {
        self.captcha_challenge = None;
        self.image_text_captcha = None;
        self.captcha_loaded_at = None;
        self.captcha_focused = false;
        self.active_captcha_task_idx = 0;
        self.focused_captcha_item_idx = 0;
        self.captcha_slider_offset = 0.0;
        self.captcha_response.clear();
        self.captcha_task_selections.clear();
        self.is_loading_captcha = false;
    }

    /// Updates `self.destination`, clearing loaded CAPTCHA state only when `(board_code_lower, is_new_thread)` changes.
    pub fn set_destination(&mut self, next: PostDestination) {
        if self
            .destination
            .as_ref()
            .is_some_and(|prev| !prev.same_captcha_scope(&next))
        {
            self.clear_captcha_state();
        }
        if !self
            .destination
            .as_ref()
            .is_some_and(|prev| prev.same_target(&next))
        {
            self.clear_error();
            self.status_info = None;
        }
        self.destination = Some(next);
    }

    /// Updates both `self.destination_site` and `self.destination`, clearing CAPTCHA/bypass state if the site changed.
    pub fn set_destination_for_site(&mut self, site: SiteId, next: PostDestination) {
        if self
            .destination_site
            .as_ref()
            .is_some_and(|prev_site| prev_site != &site)
        {
            self.clear_captcha_state();
            self.block_bypass_state = None;
            self.clear_error();
            self.status_info = None;
        }
        self.destination_site = Some(site);
        self.set_destination(next);
    }

    /// Clears the draft fields after a successful post or thread submission while preserving user name,
    /// `destination`, `destination_site`, `keep_open`, and `randomize_filename`.
    pub fn clear_after_submit(&mut self) {
        self.is_open = self.keep_open;
        self.is_collapsed = false;
        self.preview_mode = false;
        self.options.clear();
        self.sage = false;
        self.subject.clear();
        self.comment.clear();
        self.comment_cursor = None;
        self.clear_attachments();
        self.spoiler = false;
        self.clear_captcha_state();
        self.block_bypass_state = None;
        self.is_submitting = false;
        self.clear_error();
        self.status_info = None;
    }

    pub fn has_any_captcha_loaded(&self) -> bool {
        self.captcha_challenge.is_some() || self.image_text_captcha.is_some()
    }

    /// Returns the remaining seconds on the CAPTCHA reload cooldown, or `0` if ready to reload.
    pub fn captcha_reload_cooldown_remaining(&self, now: Instant) -> u64 {
        if self.image_text_captcha.is_some() {
            // LynxChan `/captcha.js` allows immediate reload without 4chan's 30s penalty.
            return 0;
        }
        let Some(loaded_at) = self.captcha_loaded_at else {
            return 0;
        };
        if self.captcha_challenge.is_none() || self.is_captcha_expired(now) {
            return 0;
        }
        let elapsed = now.saturating_duration_since(loaded_at).as_secs();
        Self::CAPTCHA_RELOAD_COOLDOWN_SECS.saturating_sub(elapsed)
    }

    /// Returns the remaining TTL in seconds for the currently loaded CAPTCHA challenge, if any.
    pub fn captcha_ttl_remaining(&self, now: Instant) -> Option<u64> {
        let loaded_at = self.captcha_loaded_at?;
        let elapsed = now.saturating_duration_since(loaded_at).as_secs();
        if let Some(ref img_cap) = self.image_text_captcha {
            if img_cap.ttl_secs == 0 {
                return None;
            }
            return Some(img_cap.ttl_secs.saturating_sub(elapsed));
        }
        let ch = self.captcha_challenge.as_ref()?;
        if ch.is_noop() || ch.ttl == 0 {
            return None;
        }
        Some(ch.ttl.saturating_sub(elapsed))
    }

    /// Returns `true` if a CAPTCHA challenge was loaded and its `ttl` has elapsed.
    pub fn is_captcha_expired(&self, now: Instant) -> bool {
        self.captcha_ttl_remaining(now) == Some(0)
    }

    /// Returns `true` if a valid CAPTCHA challenge is present and all required tasks/inputs are filled.
    pub fn is_captcha_complete(&self) -> bool {
        if let Some(ref img_cap) = self.image_text_captcha {
            return img_cap.pre_solved || !self.captcha_response.trim().is_empty();
        }
        let Some(ch) = &self.captcha_challenge else {
            return false;
        };
        if ch.is_noop() {
            return true;
        }
        if !ch.tasks.is_empty() {
            self.captcha_task_selections.len() >= ch.tasks.len()
                && self
                    .captcha_task_selections
                    .iter()
                    .take(ch.tasks.len())
                    .all(|s| s.is_some())
        } else {
            !self.captcha_response.trim().is_empty()
        }
    }

    pub fn set_image_text_captcha(&mut self, challenge: ImageTextCaptcha, now: Instant) {
        self.is_loading_captcha = false;
        self.captcha_challenge = None;
        self.image_text_captcha = Some(challenge);
        self.captcha_loaded_at = Some(now);
        self.captcha_response.clear();
        self.captcha_focused = true;
    }

    /// Applies a loaded LynxChan [`ImageTextCaptcha`] or error onto the draft.
    pub fn apply_image_captcha_loaded(
        &mut self,
        result: Result<ImageTextCaptcha, PostWriteError>,
        now: Instant,
    ) -> bool {
        match result {
            Ok(challenge) => {
                if self.block_bypass_state.is_none() {
                    self.clear_error();
                }
                self.status_info = None;
                self.set_image_text_captcha(challenge, now);
                true
            }
            Err(err) => {
                self.apply_write_error(err);
                false
            }
        }
    }

    /// Selects a candidate image (`item_idx`) in task `task_idx` of a 2026 multi-task 4chan captcha,
    /// updates `self.captcha_response` to the concatenated 0-based selected indices,
    /// and advances `active_captcha_task_idx` to the next task in the step-by-step wizard.
    pub fn select_captcha_task_item(&mut self, task_idx: usize, item_idx: usize) {
        let task_count = self
            .captcha_challenge
            .as_ref()
            .map(|ch| ch.tasks.len())
            .unwrap_or(0);
        if task_count > 0 && self.captcha_task_selections.len() < task_count {
            self.captcha_task_selections.resize(task_count, None);
        }
        if let Some(slot) = self.captcha_task_selections.get_mut(task_idx) {
            *slot = Some(item_idx);
        }
        let mut solution = String::new();
        for idx in self.captcha_task_selections.iter().flatten() {
            solution.push_str(&idx.to_string());
        }
        self.captcha_response = solution;

        if task_count > 0 {
            if let Some(next_unanswered) = ((task_idx + 1)..task_count)
                .chain(0..task_idx)
                .find(|&i| self.captcha_task_selections.get(i).copied().flatten().is_none())
            {
                self.active_captcha_task_idx = next_unanswered;
            } else if task_idx + 1 < task_count {
                self.active_captcha_task_idx = task_idx + 1;
            } else {
                self.active_captcha_task_idx = task_idx;
            }
            self.focused_captcha_item_idx = self
                .captcha_task_selections
                .get(self.active_captcha_task_idx)
                .copied()
                .flatten()
                .unwrap_or(0);
        }
    }

    /// Steps backward to the previous task in a multi-task CAPTCHA wizard.
    pub fn prev_captcha_task(&mut self) {
        self.active_captcha_task_idx = self.active_captcha_task_idx.saturating_sub(1);
        self.focused_captcha_item_idx = self
            .captcha_task_selections
            .get(self.active_captcha_task_idx)
            .copied()
            .flatten()
            .unwrap_or(0);
    }

    /// Steps forward to the next task in a multi-task CAPTCHA wizard.
    pub fn next_captcha_task(&mut self) {
        let max_idx = self
            .captcha_challenge
            .as_ref()
            .map(|ch| ch.tasks.len().saturating_sub(1))
            .unwrap_or(0);
        self.active_captcha_task_idx = (self.active_captcha_task_idx + 1).min(max_idx);
        self.focused_captcha_item_idx = self
            .captcha_task_selections
            .get(self.active_captcha_task_idx)
            .copied()
            .flatten()
            .unwrap_or(0);
    }

    /// Moves the candidate grid focus or legacy slider offset in the active CAPTCHA challenge.
    /// Returns `true` if the challenge handled the movement.
    pub fn move_captcha_focus(&mut self, dx: isize, dy: isize) -> bool {
        let Some(ref ch) = self.captcha_challenge else {
            return false;
        };
        if !ch.tasks.is_empty() {
            let task_idx = self
                .active_captcha_task_idx
                .min(ch.tasks.len().saturating_sub(1));
            let count = ch
                .tasks
                .get(task_idx)
                .map(|t| t.items_png.len())
                .unwrap_or(0);
            if count > 0 {
                let cols = if count <= 4 { 2isize } else { 3isize };
                let cur = self.focused_captcha_item_idx.min(count - 1) as isize;
                let next = (cur + dx + dy * cols).clamp(0, count as isize - 1) as usize;
                self.focused_captcha_item_idx = next;
            }
            true
        } else {
            let max_slide = (ch.bg_width.saturating_sub(ch.img_width) as f32).max(50.0);
            self.captcha_slider_offset =
                (self.captcha_slider_offset + (dx as f32) * 5.0).clamp(0.0, max_slide);
            true
        }
    }

    /// Selects the currently focused candidate image in the active multi-task CAPTCHA wizard step.
    /// Returns `Some((task_idx, item_idx))` if a candidate was selected.
    pub fn activate_focused_captcha_item(&mut self) -> Option<(usize, usize)> {
        let ch = self.captcha_challenge.as_ref()?;
        if ch.tasks.is_empty() {
            return None;
        }
        let task_idx = self
            .active_captcha_task_idx
            .min(ch.tasks.len().saturating_sub(1));
        let count = ch
            .tasks
            .get(task_idx)
            .map(|t| t.items_png.len())
            .unwrap_or(0);
        if count == 0 {
            return None;
        }
        let item_idx = self.focused_captcha_item_idx.min(count - 1);
        self.select_captcha_task_item(task_idx, item_idx);
        Some((task_idx, item_idx))
    }

    /// Selects candidate `digit_1_to_9 - 1` in the active multi-task CAPTCHA wizard step.
    /// Returns `Some((task_idx, item_idx))` if `digit_1_to_9` is within the task's candidate count.
    pub fn select_captcha_digit(&mut self, digit_1_to_9: usize) -> Option<(usize, usize)> {
        if !(1..=9).contains(&digit_1_to_9) {
            return None;
        }
        let ch = self.captcha_challenge.as_ref()?;
        if ch.tasks.is_empty() {
            return None;
        }
        let task_idx = self
            .active_captcha_task_idx
            .min(ch.tasks.len().saturating_sub(1));
        let count = ch
            .tasks
            .get(task_idx)
            .map(|t| t.items_png.len())
            .unwrap_or(0);
        let item_idx = digit_1_to_9 - 1;
        if item_idx >= count {
            return None;
        }
        self.select_captcha_task_item(task_idx, item_idx);
        Some((task_idx, item_idx))
    }

    /// Returns `true` if sage is enabled for `caps`.
    pub fn is_sage_active(&self, caps: &SiteCapabilities) -> bool {
        let in_options = self
            .options
            .split_whitespace()
            .any(|w| w.eq_ignore_ascii_case("sage"));
        if caps.supports_sage_field {
            self.sage || in_options
        } else {
            in_options
        }
    }

    /// Toggles `"sage"` according to `caps`:
    /// - When `caps.supports_sage_field` is `true` (`LynxChan`), toggles `self.sage` without
    ///   inserting `"sage"` into `self.options` (`email`).
    /// - When `false` (`FourChan`), toggles `"sage"` inside `self.options`.
    pub fn toggle_sage_for_site(&mut self, caps: &SiteCapabilities) {
        if caps.supports_sage_field {
            let currently_active = self.is_sage_active(caps);
            self.sage = !currently_active;
            if !self.sage {
                let filtered: Vec<&str> = self
                    .options
                    .split_whitespace()
                    .filter(|w| !w.eq_ignore_ascii_case("sage"))
                    .collect();
                self.options = filtered.join(" ");
            }
        } else {
            self.toggle_sage();
        }
    }

    /// Toggles the `"sage"` option token inside `self.options` (4chan style).
    pub fn toggle_sage(&mut self) {
        let tokens: Vec<&str> = self.options.split_whitespace().collect();
        if tokens.iter().any(|w| w.eq_ignore_ascii_case("sage")) {
            let filtered: Vec<&str> = tokens
                .into_iter()
                .filter(|w| !w.eq_ignore_ascii_case("sage"))
                .collect();
            self.options = filtered.join(" ");
            self.sage = false;
        } else if self.options.trim().is_empty() {
            self.options = "sage".to_string();
            self.sage = true;
        } else {
            self.options = format!("{} sage", self.options.trim());
            self.sage = true;
        }
    }

    /// Validates the 30-second CAPTCHA reload cooldown and transitions the draft into `is_loading_captcha = true`.
    /// Returns `Err(remaining_secs)` and sets `status_info` if a valid non-expired challenge is still in cooldown.
    pub fn begin_captcha_load(&mut self, now: Instant) -> Result<(), u64> {
        let cooldown_rem = if self.captcha_challenge.is_some() && !self.is_captcha_expired(now) {
            self.captcha_reload_cooldown_remaining(now)
        } else {
            0
        };
        if cooldown_rem > 0 {
            self.status_info = Some(format!(
                "⏳ Wait {}s before reloading CAPTCHA (continuing current challenge).",
                cooldown_rem
            ));
            return Err(cooldown_rem);
        }
        self.is_loading_captcha = true;
        if self.block_bypass_state.is_none() {
            self.clear_error();
        }
        Ok(())
    }

    /// Applies a loaded `CaptchaChallenge` or fetch error to the draft.
    pub fn apply_captcha_loaded(
        &mut self,
        result: Result<CaptchaChallenge, String>,
        has_ticket: bool,
        now: Instant,
    ) -> Result<Option<u64>, String> {
        match result {
            Ok(challenge) => {
                if let Some(cd_msg) = challenge.cooldown_msg.clone() {
                    let wait_secs = challenge.cooldown_secs;
                    let ticket_note = if has_ticket {
                        "ticket saved"
                    } else {
                        "no ticket"
                    };
                    self.is_loading_captcha = false;
                    self.captcha_challenge = None;
                    self.captcha_loaded_at = None;
                    if wait_secs > 0 {
                        self.set_structured_error(
                            format!(
                                "⏳ {} (waiting {}s — {}, auto-retrying...)",
                                cd_msg, wait_secs, ticket_note
                            ),
                            QuickReplyErrorKind::Generic,
                        );
                    } else {
                        let kind = if cd_msg.to_ascii_lowercase().contains("verify")
                            || cd_msg.to_ascii_lowercase().contains("email")
                        {
                            QuickReplyErrorKind::EmailVerificationRequired
                        } else {
                            QuickReplyErrorKind::Generic
                        };
                        self.set_structured_error(
                            format!(
                                "⏳ {} ({} — wait ~60s and click Load CAPTCHA, or verify email)",
                                cd_msg, ticket_note
                            ),
                            kind,
                        );
                    }
                    return Ok(Some(wait_secs));
                }
                self.is_loading_captcha = false;
                self.clear_error();
                self.status_info = None;
                self.image_text_captcha = None;
                self.captcha_task_selections = vec![None; challenge.tasks.len()];
                self.captcha_challenge = Some(challenge);
                self.captcha_loaded_at = Some(now);
                self.active_captcha_task_idx = 0;
                self.focused_captcha_item_idx = 0;
                self.captcha_response.clear();
                self.captcha_slider_offset = 0.0;
                Ok(None)
            }
            Err(err) => {
                self.is_loading_captcha = false;
                let msg = format!("Captcha: {}", err);
                self.status_error = Some(msg);
                self.error_kind = None;
                Err(err)
            }
        }
    }

    /// Validates draft fields under `caps` for a reply (`thread_no_opt = Some(no)`) or new thread (`None`),
    /// caps `password` to `caps.max_deletion_password_chars`, builds a [`PostSubmissionRequest`],
    /// and marks `self.is_submitting = true`.
    pub fn prepare_submission_for_site(
        &mut self,
        _site_id: &SiteId,
        caps: &SiteCapabilities,
        board_code: &str,
        thread_no_opt: Option<u64>,
        password: &str,
    ) -> Option<(PostSubmissionRequest, String, String)> {
        if self.is_submitting {
            return None;
        }
        let is_new_thread = thread_no_opt.is_none();
        let resto = thread_no_opt.unwrap_or(0);
        let eff_atts = self.effective_attachments();
        if eff_atts.len() > caps.max_attachments_per_post {
            self.set_structured_error(
                format!(
                    "Too many attachments ({} > max {}).",
                    eff_atts.len(),
                    caps.max_attachments_per_post
                ),
                QuickReplyErrorKind::Generic,
            );
            return None;
        }
        if self.comment.trim().is_empty() && eff_atts.is_empty() {
            self.set_structured_error(
                "Please enter a comment or attach a file.",
                QuickReplyErrorKind::Generic,
            );
            return None;
        }
        if is_new_thread && caps.requires_new_thread_file && eff_atts.is_empty() {
            self.set_structured_error(
                "New threads require a file attachment.",
                QuickReplyErrorKind::Generic,
            );
            return None;
        }
        if is_new_thread && caps.requires_new_thread_comment && self.comment.trim().is_empty() {
            self.set_structured_error(
                "New threads on this site require a comment.",
                QuickReplyErrorKind::Generic,
            );
            return None;
        }

        let (challenge_id, pre_solved) = if let Some(ref img_cap) = self.image_text_captcha {
            (img_cap.captcha_id.clone(), img_cap.pre_solved)
        } else {
            let cid = self
                .captcha_challenge
                .as_ref()
                .map(|c| c.challenge.clone())
                .unwrap_or_default();
            (cid, false)
        };
        let subject_val = if is_new_thread || self.show_subject {
            self.subject.clone()
        } else {
            String::new()
        };
        let capped_pwd = caps.cap_deletion_password(password);
        let sage_active = self.is_sage_active(caps);
        let first_path = eff_atts
            .first()
            .and_then(|a| a.disk_path().cloned());
        let first_clip = eff_atts
            .first()
            .and_then(|a| a.clipboard_png_bytes().map(<[u8]>::to_vec));

        let req = PostSubmissionRequest {
            board: board_code.trim_matches('/').to_string(),
            resto,
            name: self.name.clone(),
            options: self.options.clone(),
            subject: subject_val.clone(),
            comment: self.comment.clone(),
            password: capped_pwd,
            spoiler: self.spoiler,
            sage: sage_active,
            randomize_filename: self.randomize_filename,
            flag: self.selected_board_flag.clone(),
            file_path: first_path,
            clipboard_image_png: first_clip,
            attachments: eff_atts,
            captcha_challenge: challenge_id,
            captcha_response: self.captcha_response.clone(),
            captcha_pre_solved: pre_solved,
        };
        let comment_val = self.comment.clone();
        self.is_submitting = true;
        self.clear_error();
        self.status_info = None;
        Some((req, subject_val, comment_val))
    }

    /// Returns `true` when this draft uses 4chan's geographic country flag (no custom `board_flag`).
    pub fn is_geo_flag_selected(&self) -> bool {
        let f = self.selected_board_flag.trim();
        f.is_empty() || f == "0"
    }

    /// Returns `true` when this draft should submit the configured `ExtraFlag` after posting.
    pub fn should_send_extra_flag(&self) -> bool {
        !self.suppress_extra_flag && self.is_geo_flag_selected()
    }

    /// Returns the sorted `(code, label)` options for a 4chan board's native `board_flags` picker.
    pub fn sorted_board_flag_options(
        board_info: &crate::model::api::Board,
    ) -> Vec<(String, String)> {
        let Some(ref flags) = board_info.board_flags else {
            return Vec::new();
        };
        if flags.is_empty() {
            return Vec::new();
        }
        let default_label = if board_info.country_flags == Some(1) {
            "Geographic Location"
        } else {
            "None"
        };
        let mut opts: Vec<(String, String)> = flags
            .iter()
            .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        opts.sort_by_key(|a| a.1.to_lowercase());
        opts.insert(0, (String::new(), default_label.to_string()));
        opts
    }

    /// Legacy 4chan-defaults wrapper around [`Self::prepare_submission_for_site`].
    pub fn prepare_submission(
        &mut self,
        board_code: &str,
        thread_no_opt: Option<u64>,
        password: &str,
    ) -> Option<(PostSubmissionRequest, String, String)> {
        self.prepare_submission_for_site(
            &SiteId::four_chan(),
            &SiteCapabilities::four_chan(),
            board_code,
            thread_no_opt,
            password,
        )
    }

    /// Projects a complete toolkit-free [`QuickReplyViewSpec`] consumed identically by
    /// `ChanIcedView` and `ChanEguiView`.
    #[allow(clippy::too_many_arguments)]
    pub fn project_view_spec(
        &self,
        site: &ChanSite,
        default_site: &SiteId,
        tab_kind: &TabKind,
        destination_options: Vec<PostDestinationOption>,
        selected_destination: Option<PostDestinationOption>,
        has_active_pass: bool,
        now: Instant,
    ) -> QuickReplyViewSpec {
        let caps = site.capabilities();
        let effective_dest = selected_destination
            .as_ref()
            .map(|o| &o.destination)
            .or(self.destination.as_ref());
        let is_new_thread = effective_dest
            .map(PostDestination::is_new_thread)
            .unwrap_or_else(|| {
                matches!(
                    tab_kind,
                    TabKind::View(ChanRoute::Board { .. })
                        | TabKind::View(ChanRoute::Catalog { .. })
                )
            });
        let is_dead_target = selected_destination.as_ref().is_some_and(|o| o.is_dead);
        let header_title = format_quick_reply_header_title(
            effective_dest,
            Some(&site.id),
            Some(default_site),
            tab_kind,
        );
        let show_subject_row = is_new_thread || self.show_subject || !self.subject.is_empty();
        let is_sage = self.is_sage_active(&caps);
        let comment_char_count = self.comment.chars().count();
        let comment_line_count = self.comment.lines().count().max(1);

        let eff_atts = self.effective_attachments();
        let can_add_more_attachments = eff_atts.len() < caps.max_attachments_per_post;
        let attachments: Vec<QuickReplyAttachmentSpec> = eff_atts
            .into_iter()
            .enumerate()
            .map(|(index, att)| QuickReplyAttachmentSpec {
                index,
                display_name: att.display_name(),
                is_clipboard_png: att.is_clipboard_png(),
                disk_path: att.disk_path().cloned(),
                clipboard_png: att.clipboard_png_bytes().map(<[u8]>::to_vec),
            })
            .collect();

        let file_input_display = if caps.max_attachments_per_post == 1 {
            if let Some(first) = attachments.first() {
                if first.is_clipboard_png {
                    "📋 Clipboard PNG attached".to_string()
                } else if let Some(ref p) = first.disk_path {
                    p.to_string_lossy().into_owned()
                } else {
                    String::new()
                }
            } else {
                String::new()
            }
        } else {
            self.pending_file_path_input.clone()
        };
        let file_input_placeholder = if caps.max_attachments_per_post > 1 {
            format!(
                "Add file path ({}/{} attached, or Browse / Paste Img)...",
                attachments.len(),
                caps.max_attachments_per_post
            )
        } else {
            "File path (or drop file / paste image)...".to_string()
        };

        let captcha_prompt = if let Some(ref bypass) = self.block_bypass_state {
            CaptchaPrompt::BlockBypassRequired {
                can_renew_via_captcha: bypass.can_renew_via_captcha,
                domain: bypass.domain.clone(),
                challenge: self.image_text_captcha.clone(),
            }
        } else if site.dialect == ChanDialect::FourChan && has_active_pass {
            CaptchaPrompt::NotRequired {
                reason: "✓ 4chan Pass Active — No CAPTCHA required".to_string(),
            }
        } else if let Some(ref ch) = self.captcha_challenge
            && ch.is_noop()
        {
            CaptchaPrompt::NotRequired {
                reason: "✓ No CAPTCHA required for this post (noop)".to_string(),
            }
        } else if site.dialect == ChanDialect::LynxChan {
            CaptchaPrompt::ImageText {
                challenge: self.image_text_captcha.clone(),
            }
        } else {
            CaptchaPrompt::FourChanTwister {
                challenge: self.captcha_challenge.clone(),
            }
        };

        let cooldown_rem = self.captcha_reload_cooldown_remaining(now);
        let captcha_load_button_label = if self.is_loading_captcha {
            "Loading CAPTCHA...".to_string()
        } else if self.has_any_captcha_loaded() {
            if cooldown_rem > 0 {
                format!("Reload ({cooldown_rem}s)")
            } else {
                "Reload".to_string()
            }
        } else if self.block_bypass_state.is_some() {
            "Load Bypass CAPTCHA".to_string()
        } else {
            "Load CAPTCHA".to_string()
        };

        let captcha_ttl_badge = self.captcha_ttl_remaining(now).map(|ttl| {
            if ttl == 0 {
                ("⚠ Expired".to_string(), CaptchaTtlUrgency::Expired)
            } else if ttl <= 20 {
                (format!("⏱ {ttl}s"), CaptchaTtlUrgency::ExpiringSoon)
            } else {
                (format!("⏱ {ttl}s"), CaptchaTtlUrgency::Normal)
            }
        });

        let captcha_focus_button_label = self.has_any_captcha_loaded().then(|| {
            if self.captcha_focused {
                "⌨ Solving".to_string()
            } else {
                "⌨ Focus".to_string()
            }
        });

        let error_banner = self.status_error.as_ref().map(|msg| {
            let kind = self
                .error_kind
                .clone()
                .unwrap_or_else(|| classify_raw_posting_error(msg, site));
            QuickReplyErrorBanner::from_message_and_kind(msg.clone(), kind)
        });

        let mut pref_h = Self::MIN_PANEL_HEIGHT;
        let mut bottom_est = 116.0_f32;
        if show_subject_row {
            pref_h += 30.0;
        }
        if caps.max_attachments_per_post > 1 && !attachments.is_empty() {
            let att_extra = ((attachments.len() as f32) * 24.0).min(96.0);
            pref_h += att_extra;
            bottom_est += att_extra;
        }
        match &captcha_prompt {
            CaptchaPrompt::NotRequired { .. } => {}
            CaptchaPrompt::FourChanTwister {
                challenge: Some(ch),
            } => {
                if !ch.tasks.is_empty() {
                    pref_h += 255.0;
                    bottom_est += 240.0;
                } else {
                    pref_h += 205.0;
                    bottom_est += 190.0;
                }
            }
            CaptchaPrompt::FourChanTwister { challenge: None } => {}
            CaptchaPrompt::ImageText {
                challenge: Some(_),
            } => {
                pref_h += 165.0;
                bottom_est += 155.0;
            }
            CaptchaPrompt::ImageText { challenge: None } => {}
            CaptchaPrompt::BlockBypassRequired { challenge, .. } => {
                if challenge.is_some() {
                    pref_h += 210.0;
                    bottom_est += 195.0;
                } else {
                    pref_h += 110.0;
                    bottom_est += 95.0;
                }
            }
        }
        if let Some(ref banner) = error_banner {
            if !banner.actions.is_empty() {
                pref_h += 95.0;
                bottom_est += 85.0;
            } else {
                pref_h += 48.0;
                bottom_est += 42.0;
            }
        }
        if self.status_info.is_some() {
            pref_h += 40.0;
            bottom_est += 36.0;
        }

        let submit_button_label = if self.is_submitting {
            "⏳ Submitting...".to_string()
        } else if is_new_thread {
            "Create Thread".to_string()
        } else {
            "Post Reply".to_string()
        };
        let submit_enabled = !self.is_submitting && !is_dead_target;

        QuickReplyViewSpec {
            site_id: site.id.clone(),
            capabilities: caps,
            header_title,
            preferred_docked_height: pref_h.min(800.0),
            estimated_bottom_height: bottom_est,
            destination_options,
            selected_destination,
            is_new_thread,
            is_dead_target,
            show_subject_row,
            is_sage,
            comment_char_count,
            comment_line_count,
            attachments,
            can_add_more_attachments,
            file_input_display,
            file_input_placeholder,
            captcha_prompt,
            captcha_load_button_label,
            captcha_ttl_badge,
            captcha_focus_button_label,
            error_banner,
            info_banner: self.status_info.clone(),
            submit_button_label,
            submit_enabled,
            board_flag_options: Vec::new(),
            selected_board_flag: self.selected_board_flag.clone(),
            extra_flag_label: None,
            extra_flag_checked: false,
            extra_flag_geo_required: !self.is_geo_flag_selected(),
            enable_math_tags: false,
        }
    }

    /// Clamps a raw byte offset to a valid UTF-8 character boundary within `0..=comment.len()`.
    pub fn clamp_comment_byte(comment: &str, raw: usize) -> usize {
        let mut b = raw.min(comment.len());
        while b > 0 && !comment.is_char_boundary(b) {
            b -= 1;
        }
        b
    }

    /// Returns the ordered `(start_byte, end_byte)` cursor/selection range in `self.comment`,
    /// defaulting to `(self.comment.len(), self.comment.len())` when `self.comment_cursor` is `None`.
    pub fn resolved_comment_byte_range(&self) -> (usize, usize) {
        let len = self.comment.len();
        let (a, b) = self.comment_cursor.unwrap_or((len, len));
        let ca = Self::clamp_comment_byte(&self.comment, a);
        let cb = Self::clamp_comment_byte(&self.comment, b);
        (ca.min(cb), ca.max(cb))
    }

    /// Updates `self.comment_cursor` to the clamped UTF-8 byte range `(start_byte, end_byte)`.
    pub fn set_comment_cursor_bytes(&mut self, a: usize, b: usize) {
        let ca = Self::clamp_comment_byte(&self.comment, a);
        let cb = Self::clamp_comment_byte(&self.comment, b);
        self.comment_cursor = Some((ca.min(cb), cb.max(ca)));
    }

    /// Inserts `text` at `self.resolved_comment_byte_range()` (replacing any active selection)
    /// and advances `self.comment_cursor` immediately after the inserted text.
    pub fn insert_at_comment_cursor(&mut self, text: &str) {
        let (start_b, end_b) = self.resolved_comment_byte_range();
        self.comment.replace_range(start_b..end_b, text);
        let next_b = start_b + text.len();
        self.comment_cursor = Some((next_b, next_b));
    }

    /// Formats the sidebar tab title for a newly created thread from its subject, comment, or thread number.
    pub fn format_submitted_thread_title(
        board: &str,
        thread_no: u64,
        subject: &str,
        comment: &str,
    ) -> String {
        let clean_sub = scry_core::sanitize_tab_title(subject);
        if !clean_sub.is_empty() {
            return format!("/{}/ - {}", board, clean_sub);
        }
        let clean_com = scry_core::sanitize_tab_title(comment);
        if !clean_com.is_empty() {
            format!("/{}/ - {}", board, clean_com)
        } else {
            format!("/{}/ - #{}", board, thread_no)
        }
    }
}

/// Minimum display width (px) for rendered CAPTCHA challenge images across Iced and egui.
pub const CAPTCHA_IMAGE_MIN_WIDTH: f32 = 140.0;

/// Bounded display dimensions (px) for rendered CAPTCHA challenges shared by Iced and egui.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaptchaDisplayBounds {
    pub max_width: f32,
    pub min_height: f32,
    pub max_height: f32,
}

impl CaptchaDisplayBounds {
    /// Bounds for LynxChan image-text CAPTCHA challenges.
    pub const IMAGE_TEXT: Self = Self {
        max_width: 310.0,
        min_height: 45.0,
        max_height: 110.0,
    };

    /// Bounds for 4chan two-layer slider CAPTCHA challenges.
    pub const SLIDER: Self = Self {
        max_width: 320.0,
        min_height: 40.0,
        max_height: 120.0,
    };
}

/// Clamps a CAPTCHA challenge's natural `(width, height)` into a bounded display size
/// `(display_w, display_h)` shared identically by Iced and egui Quick Reply views.
///
/// When `available_width` is `Some(avail)`, the upper width cap shrinks to `(avail - 12.0)`
/// (floored at [`CAPTCHA_IMAGE_MIN_WIDTH`]) so narrow panels never clip or overflow the frame.
pub fn clamp_captcha_display_size(
    natural_width: u32,
    natural_height: u32,
    available_width: Option<f32>,
    bounds: CaptchaDisplayBounds,
) -> (f32, f32) {
    let min_w = CAPTCHA_IMAGE_MIN_WIDTH;
    let max_w_cap = bounds.max_width.max(min_w);
    let effective_max_w = match available_width {
        Some(avail) if avail.is_finite() => (avail - 12.0).clamp(min_w, max_w_cap),
        _ => max_w_cap,
    };
    let w = (natural_width as f32).clamp(min_w, effective_max_w);
    let h = (natural_height as f32).clamp(bounds.min_height, bounds.max_height.max(bounds.min_height));
    (w, h)
}

/// Per-tab inline post deletion confirmation state (`mode=usrdel` / `contentActions.js`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeleteConfirmationState {
    pub site_id: Option<SiteId>,
    pub thread_no: Option<u64>,
    pub post_no: u64,
    pub board_code: String,
    pub has_file: bool,
    pub password: String,
    pub is_deleting: bool,
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_post_draft_sage_toggle_and_title_formatting() {
        let mut draft = PostDraft::default();
        draft.toggle_sage();
        assert_eq!(draft.options, "sage");
        draft.toggle_sage();
        assert_eq!(draft.options, "");
        draft.options = "noko".to_string();
        draft.toggle_sage();
        assert_eq!(draft.options, "noko sage");

        assert_eq!(
            PostDraft::format_submitted_thread_title("g", 42, "Rust", "body"),
            "/g/ - Rust"
        );
        assert_eq!(
            PostDraft::format_submitted_thread_title("g", 42, "", "Hello world"),
            "/g/ - Hello world"
        );
        assert_eq!(
            PostDraft::format_submitted_thread_title(
                "g",
                42,
                "",
                "First line of a very long OP comment\nthat exceeds thirty-six characters without truncation"
            ),
            "/g/ - First line of a very long OP comment that exceeds thirty-six characters without truncation"
        );
        assert_eq!(
            PostDraft::format_submitted_thread_title("g", 42, "", ""),
            "/g/ - #42"
        );
    }

    #[test]
    fn test_post_destination_captcha_invalidation_and_keep_open() {
        let mut draft = PostDraft::default();
        assert!(draft.is_content_empty());

        draft.set_destination(PostDestination::Reply {
            board_code: "g".to_string(),
            thread_no: 100,
        });
        draft.captcha_challenge = Some(CaptchaChallenge::default());
        draft.captcha_response = "123".to_string();

        // Switching between two Reply targets on the same board preserves CAPTCHA state
        draft.set_destination(PostDestination::Reply {
            board_code: "G".to_string(),
            thread_no: 200,
        });
        assert!(draft.captcha_challenge.is_some());
        assert_eq!(draft.captcha_response, "123");

        // Switching to NewThread on the same board invalidates CAPTCHA state (`thread_id=0` vs `>0`)
        draft.set_destination(PostDestination::NewThread {
            board_code: "g".to_string(),
        });
        assert!(draft.captcha_challenge.is_none());
        assert!(draft.captcha_response.is_empty());

        // Switching across boards invalidates CAPTCHA state
        draft.captcha_challenge = Some(CaptchaChallenge::default());
        draft.captcha_response = "456".to_string();
        draft.set_destination(PostDestination::NewThread {
            board_code: "a".to_string(),
        });
        assert!(draft.captcha_challenge.is_none());
        assert!(draft.captcha_response.is_empty());

        // keep_open controls post-submit `is_open` while preserving destination
        draft.is_open = true;
        draft.keep_open = true;
        draft.comment = "hello".to_string();
        assert!(!draft.is_content_empty());
        draft.clear_after_submit();
        assert!(draft.is_open);
        assert!(draft.is_content_empty());
        assert_eq!(
            draft.destination,
            Some(PostDestination::NewThread {
                board_code: "a".to_string()
            })
        );
    }

    #[test]
    fn test_clamp_captcha_display_size_handles_available_width_and_bounds() {
        // Without available_width, clamps to [CAPTCHA_IMAGE_MIN_WIDTH, bounds.max_width].
        assert_eq!(
            clamp_captcha_display_size(300, 100, None, CaptchaDisplayBounds::IMAGE_TEXT),
            (300.0, 100.0)
        );
        assert_eq!(
            clamp_captcha_display_size(50, 10, None, CaptchaDisplayBounds::IMAGE_TEXT),
            (CAPTCHA_IMAGE_MIN_WIDTH, CaptchaDisplayBounds::IMAGE_TEXT.min_height)
        );
        assert_eq!(
            clamp_captcha_display_size(800, 400, None, CaptchaDisplayBounds::SLIDER),
            (
                CaptchaDisplayBounds::SLIDER.max_width,
                CaptchaDisplayBounds::SLIDER.max_height
            )
        );

        // With narrow available_width, shrinks upper cap cleanly without panicking.
        assert_eq!(
            clamp_captcha_display_size(300, 80, Some(212.0), CaptchaDisplayBounds::IMAGE_TEXT),
            (200.0, 80.0)
        );
        assert_eq!(
            clamp_captcha_display_size(300, 80, Some(100.0), CaptchaDisplayBounds::IMAGE_TEXT),
            (CAPTCHA_IMAGE_MIN_WIDTH, 80.0)
        );
        assert_eq!(
            clamp_captcha_display_size(300, 80, Some(f32::NAN), CaptchaDisplayBounds::IMAGE_TEXT),
            (300.0, 80.0)
        );
    }
}
