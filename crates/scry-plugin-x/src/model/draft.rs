use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::post::XMediaKind;

pub const STANDARD_POST_CHAR_LIMIT: usize = 280;
pub const LONG_FORM_POST_CHAR_LIMIT: usize = 25_000;
pub const TWITTER_URL_WEIGHTED_LEN: usize = 23;
pub const MAX_IMAGE_ATTACHMENTS: usize = 4;
pub const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;
pub const MAX_GIF_BYTES: u64 = 15 * 1024 * 1024;
pub const MAX_VIDEO_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_ALT_TEXT_CHARS: usize = 1_000;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum XDraftTarget {
    #[default]
    NewPost,
    Reply {
        status_id: u64,
        author_handle: String,
    },
    QuotePost {
        status_id: u64,
        author_handle: String,
    },
}

impl XDraftTarget {
    pub fn chip_label(&self) -> String {
        match self {
            Self::NewPost => "New Post".to_string(),
            Self::Reply {
                status_id,
                author_handle,
            } => {
                let h = author_handle.trim().trim_start_matches('@');
                if h.is_empty() {
                    format!("Replying to #{status_id}")
                } else {
                    format!("Replying to @{h} #{status_id}")
                }
            }
            Self::QuotePost {
                status_id,
                author_handle,
            } => {
                let h = author_handle.trim().trim_start_matches('@');
                if h.is_empty() {
                    format!("Quoting #{status_id}")
                } else {
                    format!("Quoting @{h} #{status_id}")
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XDraftAttachment {
    pub path: PathBuf,
    pub mime_type: String,
    pub kind: XMediaKind,
    pub size_bytes: u64,
    #[serde(default)]
    pub alt_text: String,
    #[serde(skip)]
    pub ephemeral_bytes: Option<Vec<u8>>,
}

impl XDraftAttachment {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, DraftValidationError> {
        let p = scry_plugin_sdk::normalize_local_file_path(path.as_ref().to_path_buf());
        let meta = std::fs::metadata(&p).map_err(|e| DraftValidationError::UnreadableFile {
            path: p.clone(),
            reason: e.to_string(),
        })?;
        if !meta.is_file() {
            return Err(DraftValidationError::UnreadableFile {
                path: p,
                reason: "Not a regular file".to_string(),
            });
        }
        let size_bytes = meta.len();
        let (kind, mime_type) = classify_media_path(&p)?;
        Ok(Self {
            path: p,
            mime_type: mime_type.to_string(),
            kind,
            size_bytes,
            alt_text: String::new(),
            ephemeral_bytes: None,
        })
    }

    pub fn from_ephemeral_png(label_name: impl Into<PathBuf>, png_bytes: Vec<u8>) -> Self {
        let size_bytes = png_bytes.len() as u64;
        Self {
            path: label_name.into(),
            mime_type: "image/png".to_string(),
            kind: XMediaKind::Image,
            size_bytes,
            alt_text: String::new(),
            ephemeral_bytes: Some(png_bytes),
        }
    }

    pub fn media_category(&self) -> &'static str {
        match self.kind {
            XMediaKind::Image => "tweet_image",
            XMediaKind::Gif => "tweet_gif",
            XMediaKind::Video => "tweet_video",
        }
    }

    pub fn display_name(&self) -> String {
        self.path
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| self.path.display().to_string())
    }
}

pub fn format_byte_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", (bytes as f64) / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KiB", (bytes as f64) / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub fn classify_media_path(path: &Path) -> Result<(XMediaKind, &'static str), DraftValidationError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => Ok((XMediaKind::Image, "image/jpeg")),
        "png" => Ok((XMediaKind::Image, "image/png")),
        "webp" => Ok((XMediaKind::Image, "image/webp")),
        "gif" => Ok((XMediaKind::Gif, "image/gif")),
        "mp4" => Ok((XMediaKind::Video, "video/mp4")),
        other => Err(DraftValidationError::UnsupportedMediaFormat {
            extension: other.to_string(),
        }),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct XDraft {
    #[serde(default)]
    pub target: XDraftTarget,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub long_form: bool,
    #[serde(default)]
    pub attachments: Vec<XDraftAttachment>,
}

impl XDraft {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.attachments.is_empty()
    }

    pub fn char_limit(&self) -> usize {
        if self.long_form {
            LONG_FORM_POST_CHAR_LIMIT
        } else {
            STANDARD_POST_CHAR_LIMIT
        }
    }

    pub fn weighted_metrics(&self) -> WeightedTextMetrics {
        compute_weighted_post_length(&self.text)
    }

    pub fn load_from_path(path: &Path) -> Option<Self> {
        let raw = std::fs::read_to_string(path).ok()?;
        serde_json::from_str::<Self>(&raw).ok()
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeightedTextMetrics {
    pub weighted_len: usize,
    pub url_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftValidationError {
    EmptyDraft,
    TextTooLong {
        weighted_len: usize,
        limit: usize,
    },
    TooManyImages {
        count: usize,
    },
    MultipleExclusiveMedia,
    MixedMediaCategories,
    EmptyAttachment {
        name: String,
    },
    AttachmentTooLarge {
        name: String,
        size_bytes: u64,
        max_bytes: u64,
    },
    AltTextTooLong {
        len: usize,
        max_len: usize,
    },
    UnsupportedMediaFormat {
        extension: String,
    },
    UnreadableFile {
        path: PathBuf,
        reason: String,
    },
}

impl std::fmt::Display for DraftValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyDraft => write!(f, "Post draft has no text or media attachments."),
            Self::TextTooLong {
                weighted_len,
                limit,
            } => write!(
                f,
                "Post length ({weighted_len}) exceeds the {limit}-character limit."
            ),
            Self::TooManyImages { count } => {
                write!(f, "Up to {MAX_IMAGE_ATTACHMENTS} images allowed per post (got {count}).")
            }
            Self::MultipleExclusiveMedia => {
                write!(f, "Only 1 GIF or 1 video may be attached per post.")
            }
            Self::MixedMediaCategories => {
                write!(f, "Cannot combine images with a GIF or video in the same post.")
            }
            Self::EmptyAttachment { name } => write!(f, "Attachment '{name}' is empty (0 bytes)."),
            Self::AttachmentTooLarge {
                name,
                size_bytes,
                max_bytes,
            } => write!(
                f,
                "Attachment '{name}' ({size_bytes} bytes) exceeds maximum allowed size ({max_bytes} bytes)."
            ),
            Self::AltTextTooLong { len, max_len } => {
                write!(f, "Alt-text length ({len}) exceeds {max_len} characters.")
            }
            Self::UnsupportedMediaFormat { extension } => write!(
                f,
                "Unsupported media format '.{extension}' (supported: jpg, png, webp, gif, mp4)."
            ),
            Self::UnreadableFile { path, reason } => {
                write!(f, "Cannot read media file {}: {reason}", path.display())
            }
        }
    }
}

fn find_http_url_byte_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let bytes = text.as_bytes();
    let mut idx = 0usize;

    while idx < bytes.len() {
        if !text.is_char_boundary(idx) {
            idx += 1;
            continue;
        }
        let rem = &text[idx..];
        let rem_bytes = rem.as_bytes();
        let scheme_len = if rem_bytes.len() >= 8 && rem_bytes[..8].eq_ignore_ascii_case(b"https://")
        {
            Some(8usize)
        } else if rem_bytes.len() >= 7 && rem_bytes[..7].eq_ignore_ascii_case(b"http://") {
            Some(7usize)
        } else {
            None
        };

        let Some(slen) = scheme_len else {
            if let Some(ch) = rem.chars().next() {
                idx += ch.len_utf8();
            } else {
                break;
            }
            continue;
        };

        // Ensure URL is preceded by start-of-string, whitespace, or opening delimiter
        if idx > 0
            && let Some(prev_ch) = text[..idx].chars().next_back()
            && prev_ch.is_ascii_alphanumeric()
        {
            idx += slen;
            continue;
        }

        let mut end = idx + slen;
        let mut open_parens = 0usize;
        let mut open_brackets = 0usize;
        for (off, ch) in text[end..].char_indices() {
            if ch.is_whitespace() || matches!(ch, '<' | '>' | '"' | '`') {
                break;
            }
            match ch {
                '(' => open_parens += 1,
                ')' => {
                    if open_parens == 0 {
                        break;
                    }
                    open_parens -= 1;
                }
                '[' => open_brackets += 1,
                ']' => {
                    if open_brackets == 0 {
                        break;
                    }
                    open_brackets -= 1;
                }
                _ => {}
            }
            end = idx + slen + off + ch.len_utf8();
        }

        // Trim trailing sentence punctuation not part of the URL
        while end > idx + slen {
            let Some(last_ch) = text[idx..end].chars().next_back() else {
                break;
            };
            if matches!(last_ch, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | ')')
                && !(last_ch == ')' && open_parens > 0)
            {
                end -= last_ch.len_utf8();
            } else {
                break;
            }
        }

        // Require at least one host character + dot (or localhost/port) after scheme
        let after_scheme = &text[idx + slen..end];
        let host_part = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
        if !host_part.is_empty() && (host_part.contains('.') || host_part.contains(':')) {
            ranges.push(idx..end);
            idx = end;
        } else {
            idx += slen;
        }
    }

    ranges
}

fn is_twitter_single_weight_codepoint(cp: u32) -> bool {
    matches!(
        cp,
        0x0000..=0x10FF | 0x2000..=0x200D | 0x2010..=0x201F | 0x2032..=0x2037
    )
}

fn is_emoji_modifier(cp: u32) -> bool {
    matches!(cp, 0x1F3FB..=0x1F3FF)
}

fn is_regional_indicator(cp: u32) -> bool {
    matches!(cp, 0x1F1E6..=0x1F1FF)
}

fn is_emoji_base(cp: u32) -> bool {
    matches!(
        cp,
        0x2300..=0x27BF | 0x2B50..=0x2B55 | 0x1F000..=0x1FAFF
    )
}

fn count_segment_weighted_chars(segment: &str) -> usize {
    let chars: Vec<char> = segment.chars().collect();
    let mut i = 0usize;
    let mut weight = 0usize;

    while i < chars.len() {
        let cp = chars[i] as u32;

        // Regional indicator flag pair (2 regional indicators = 1 flag emoji = weight 2)
        if is_regional_indicator(cp) {
            weight += 2;
            if i + 1 < chars.len() && is_regional_indicator(chars[i + 1] as u32) {
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }

        // Emoji sequence (including skin-tone modifiers, VS16 \u{FE0F}, keycap \u{20E3}, and ZWJ \u{200D} chains)
        if is_emoji_base(cp)
            || (i + 1 < chars.len() && matches!(chars[i + 1] as u32, 0xFE0F | 0x20E3))
        {
            weight += 2;
            i += 1;
            loop {
                if i < chars.len()
                    && (chars[i] as u32 == 0xFE0F
                        || chars[i] as u32 == 0x20E3
                        || is_emoji_modifier(chars[i] as u32))
                {
                    i += 1;
                    continue;
                }
                if i + 1 < chars.len() && chars[i] as u32 == 0x200D {
                    // Consume ZWJ + joined emoji codepoint
                    i += 2;
                    continue;
                }
                break;
            }
            continue;
        }

        if is_twitter_single_weight_codepoint(cp) {
            weight += 1;
        } else {
            weight += 2;
        }
        i += 1;
    }

    weight
}

/// Computes Twitter-text v3 weighted character length:
/// - Every HTTP/HTTPS URL counts as `23` characters (`t.co` wrapped length).
/// - Latin / ASCII / standard single-weight ranges count as `1`.
/// - CJK ideographs and Emoji grapheme sequences count as `2`.
pub fn compute_weighted_post_length(text: &str) -> WeightedTextMetrics {
    let url_ranges = find_http_url_byte_ranges(text);
    let mut weighted_len = 0usize;
    let mut cursor = 0usize;

    for r in &url_ranges {
        if r.start > cursor && text.is_char_boundary(cursor) && text.is_char_boundary(r.start) {
            weighted_len += count_segment_weighted_chars(&text[cursor..r.start]);
        }
        weighted_len += TWITTER_URL_WEIGHTED_LEN;
        cursor = r.end;
    }

    if cursor < text.len() && text.is_char_boundary(cursor) {
        weighted_len += count_segment_weighted_chars(&text[cursor..]);
    }

    WeightedTextMetrics {
        weighted_len,
        url_count: url_ranges.len(),
    }
}

pub fn validate_draft_attachments(
    attachments: &[XDraftAttachment],
) -> Result<(), DraftValidationError> {
    if attachments.is_empty() {
        return Ok(());
    }

    let mut image_count = 0usize;
    let mut gif_count = 0usize;
    let mut video_count = 0usize;

    for att in attachments {
        if att.size_bytes == 0 {
            return Err(DraftValidationError::EmptyAttachment {
                name: att.display_name(),
            });
        }
        let alt_chars = att.alt_text.chars().count();
        if alt_chars > MAX_ALT_TEXT_CHARS {
            return Err(DraftValidationError::AltTextTooLong {
                len: alt_chars,
                max_len: MAX_ALT_TEXT_CHARS,
            });
        }
        match att.kind {
            XMediaKind::Image => {
                image_count += 1;
                if att.size_bytes > MAX_IMAGE_BYTES {
                    return Err(DraftValidationError::AttachmentTooLarge {
                        name: att.display_name(),
                        size_bytes: att.size_bytes,
                        max_bytes: MAX_IMAGE_BYTES,
                    });
                }
            }
            XMediaKind::Gif => {
                gif_count += 1;
                if att.size_bytes > MAX_GIF_BYTES {
                    return Err(DraftValidationError::AttachmentTooLarge {
                        name: att.display_name(),
                        size_bytes: att.size_bytes,
                        max_bytes: MAX_GIF_BYTES,
                    });
                }
            }
            XMediaKind::Video => {
                video_count += 1;
                if att.size_bytes > MAX_VIDEO_BYTES {
                    return Err(DraftValidationError::AttachmentTooLarge {
                        name: att.display_name(),
                        size_bytes: att.size_bytes,
                        max_bytes: MAX_VIDEO_BYTES,
                    });
                }
            }
        }
    }

    let categories_used = usize::from(image_count > 0)
        + usize::from(gif_count > 0)
        + usize::from(video_count > 0);
    if categories_used > 1 {
        return Err(DraftValidationError::MixedMediaCategories);
    }
    if gif_count > 1 || video_count > 1 {
        return Err(DraftValidationError::MultipleExclusiveMedia);
    }
    if image_count > MAX_IMAGE_ATTACHMENTS {
        return Err(DraftValidationError::TooManyImages { count: image_count });
    }

    Ok(())
}

pub fn validate_draft_for_submission(draft: &XDraft) -> Result<(), DraftValidationError> {
    if draft.is_empty() {
        return Err(DraftValidationError::EmptyDraft);
    }
    validate_draft_attachments(&draft.attachments)?;
    let metrics = draft.weighted_metrics();
    let limit = draft.char_limit();
    if metrics.weighted_len > limit {
        return Err(DraftValidationError::TextTooLong {
            weighted_len: metrics.weighted_len,
            limit,
        });
    }
    Ok(())
}
