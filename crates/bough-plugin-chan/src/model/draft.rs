use std::fmt;
use std::path::PathBuf;

use crate::model::api::CaptchaChallenge;
use crate::model::api::posting::PostSubmissionRequest;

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
    pub destination: PostDestination,
    pub label: String,
    pub is_dead: bool,
}

impl fmt::Display for PostDestinationOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// Per-tab draft state for the Quick Reply / New Thread composer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PostDraft {
    pub is_open: bool,
    pub is_collapsed: bool,
    pub keep_open: bool,
    pub destination: Option<PostDestination>,
    pub preview_mode: bool,
    pub show_subject: bool,
    pub name: String,
    pub options: String,
    pub subject: String,
    pub comment: String,
    /// Optional UTF-8 byte selection/cursor range `(start_byte, end_byte)` within `self.comment`.
    /// When `None`, defaults to the end of `self.comment`.
    pub comment_cursor: Option<(usize, usize)>,
    pub file_path: Option<PathBuf>,
    pub clipboard_image_png: Option<Vec<u8>>,
    pub spoiler: bool,
    pub randomize_filename: bool,
    pub captcha_challenge: Option<CaptchaChallenge>,
    pub captcha_loaded_at: Option<std::time::Instant>,
    pub captcha_focused: bool,
    pub active_captcha_task_idx: usize,
    pub focused_captcha_item_idx: usize,
    pub captcha_slider_offset: f32,
    pub captcha_response: String,
    pub captcha_task_selections: Vec<Option<usize>>,
    pub is_loading_captcha: bool,
    pub is_submitting: bool,
    pub status_error: Option<String>,
    pub status_info: Option<String>,
}

impl PostDraft {
    pub const CAPTCHA_RELOAD_COOLDOWN_SECS: u64 = 30;

    /// Returns `true` when no comment text or file/clipboard attachment has been entered.
    pub fn is_content_empty(&self) -> bool {
        self.comment.trim().is_empty()
            && self.file_path.is_none()
            && self.clipboard_image_png.is_none()
    }

    /// Resets any loaded or in-flight CAPTCHA challenge state.
    pub fn clear_captcha_state(&mut self) {
        self.captcha_challenge = None;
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
            self.status_error = None;
            self.status_info = None;
        }
        self.destination = Some(next);
    }

    /// Clears the draft fields after a successful post or thread submission while preserving user name,
    /// `destination`, `keep_open`, and `randomize_filename`.
    pub fn clear_after_submit(&mut self) {
        self.is_open = self.keep_open;
        self.is_collapsed = false;
        self.preview_mode = false;
        self.options.clear();
        self.subject.clear();
        self.comment.clear();
        self.comment_cursor = None;
        self.file_path = None;
        self.clipboard_image_png = None;
        self.spoiler = false;
        self.clear_captcha_state();
        self.is_submitting = false;
        self.status_error = None;
        self.status_info = None;
    }

    /// Returns the remaining seconds on the 30-second CAPTCHA reload cooldown, or `0` if ready to reload.
    pub fn captcha_reload_cooldown_remaining(&self, now: std::time::Instant) -> u64 {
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
    pub fn captcha_ttl_remaining(&self, now: std::time::Instant) -> Option<u64> {
        let ch = self.captcha_challenge.as_ref()?;
        if ch.is_noop() || ch.ttl == 0 {
            return None;
        }
        let loaded_at = self.captcha_loaded_at?;
        let elapsed = now.saturating_duration_since(loaded_at).as_secs();
        Some(ch.ttl.saturating_sub(elapsed))
    }

    /// Returns `true` if a CAPTCHA challenge was loaded and its `ttl` has elapsed.
    pub fn is_captcha_expired(&self, now: std::time::Instant) -> bool {
        self.captcha_ttl_remaining(now) == Some(0)
    }

    /// Returns `true` if a valid CAPTCHA challenge is present and all required tasks/inputs are filled.
    pub fn is_captcha_complete(&self) -> bool {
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

    /// Toggles the `"sage"` option token inside `self.options`.
    pub fn toggle_sage(&mut self) {
        let tokens: Vec<&str> = self.options.split_whitespace().collect();
        if tokens.iter().any(|w| w.eq_ignore_ascii_case("sage")) {
            let filtered: Vec<&str> = tokens
                .into_iter()
                .filter(|w| !w.eq_ignore_ascii_case("sage"))
                .collect();
            self.options = filtered.join(" ");
        } else if self.options.trim().is_empty() {
            self.options = "sage".to_string();
        } else {
            self.options = format!("{} sage", self.options.trim());
        }
    }

    /// Validates the 30-second CAPTCHA reload cooldown and transitions the draft into `is_loading_captcha = true`.
    /// Returns `Err(remaining_secs)` and sets `status_info` if a valid non-expired challenge is still in cooldown.
    pub fn begin_captcha_load(&mut self, now: std::time::Instant) -> Result<(), u64> {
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
        self.status_error = None;
        Ok(())
    }

    /// Applies a loaded `CaptchaChallenge` or fetch error to the draft.
    /// Returns `Ok(None)` when a playable challenge was loaded, `Ok(Some(wait_secs))` when a server cooldown
    /// was returned (`wait_secs > 0` indicates an automatic retry timer should be scheduled), or `Err(err)` on network/parse error.
    pub fn apply_captcha_loaded(
        &mut self,
        result: Result<CaptchaChallenge, String>,
        has_ticket: bool,
        now: std::time::Instant,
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
                        self.status_error = Some(format!(
                            "⏳ {} (waiting {}s — {}, auto-retrying...)",
                            cd_msg, wait_secs, ticket_note
                        ));
                    } else {
                        self.status_error = Some(format!(
                            "⏳ {} ({} — wait ~60s and click Load CAPTCHA, or verify email)",
                            cd_msg, ticket_note
                        ));
                    }
                    return Ok(Some(wait_secs));
                }
                self.is_loading_captcha = false;
                self.status_error = None;
                self.status_info = None;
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
                self.status_error = Some(format!("Captcha: {}", err));
                Err(err)
            }
        }
    }

    /// Validates draft fields for a reply (`thread_no_opt = Some(no)`) or new thread (`thread_no_opt = None`),
    /// builds a `PostSubmissionRequest`, and marks `self.is_submitting = true`.
    /// Populates `self.status_error` and returns `None` when validation fails or a submission is already in flight.
    pub fn prepare_submission(
        &mut self,
        board_code: &str,
        thread_no_opt: Option<u64>,
        password: &str,
    ) -> Option<(PostSubmissionRequest, String, String)> {
        if self.is_submitting {
            return None;
        }
        let is_new_thread = thread_no_opt.is_none();
        let resto = thread_no_opt.unwrap_or(0);
        if self.comment.trim().is_empty()
            && self.file_path.is_none()
            && self.clipboard_image_png.is_none()
        {
            self.status_error = Some("Please enter a comment or attach a file.".to_string());
            return None;
        }
        if is_new_thread && self.file_path.is_none() && self.clipboard_image_png.is_none() {
            self.status_error = Some("New threads require a file attachment.".to_string());
            return None;
        }
        let challenge_id = self
            .captcha_challenge
            .as_ref()
            .map(|c| c.challenge.clone())
            .unwrap_or_default();
        let subject_val = if is_new_thread || self.show_subject {
            self.subject.clone()
        } else {
            String::new()
        };
        let req = PostSubmissionRequest {
            board: board_code.trim_matches('/').to_string(),
            resto,
            name: self.name.clone(),
            options: self.options.clone(),
            subject: subject_val.clone(),
            comment: self.comment.clone(),
            password: password.to_string(),
            spoiler: self.spoiler,
            randomize_filename: self.randomize_filename,
            file_path: self.file_path.clone(),
            clipboard_image_png: self.clipboard_image_png.clone(),
            captcha_challenge: challenge_id,
            captcha_response: self.captcha_response.clone(),
        };
        let comment_val = self.comment.clone();
        self.is_submitting = true;
        self.status_error = None;
        self.status_info = None;
        Some((req, subject_val, comment_val))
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
        self.comment_cursor = Some((ca.min(cb), ca.max(cb)));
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
        let clean_sub = bough_core::sanitize_tab_title(subject);
        if !clean_sub.is_empty() {
            return format!("/{}/ - {}", board, clean_sub);
        }
        let clean_com = bough_core::sanitize_tab_title(comment);
        if !clean_com.is_empty() {
            format!("/{}/ - {}", board, clean_com)
        } else {
            format!("/{}/ - #{}", board, thread_no)
        }
    }
}

/// Per-tab inline post deletion confirmation state (`mode=usrdel`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeleteConfirmationState {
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
}
