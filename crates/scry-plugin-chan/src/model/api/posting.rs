use crate::model::api::post::decode_html_entities;
use crate::model::draft::DraftAttachment;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Distorted image text CAPTCHA challenge (e.g. LynxChan `GET /captcha.js` 6-char challenge).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ImageTextCaptcha {
    /// Unique challenge identifier (`24-hex-id` or full `captchaid` cookie token).
    pub captcha_id: String,
    /// Raw JPEG/PNG image bytes of the distorted text challenge.
    pub image_bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Seconds until expiration (default 300s on LynxChan, extended to 3600s after `/solveCaptcha.js`).
    pub ttl_secs: u64,
    /// `true` once pre-validated via `POST /solveCaptcha.js?json=1`.
    pub pre_solved: bool,
    #[serde(default)]
    pub set_cookies: Vec<String>,
}

/// Outcome of renewing a LynxChan block-bypass cookie via `POST /renewBypass.js?json=1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BypassRenewOutcome {
    /// Non-PoW `bypass` cookie (`bypass.len() <= 372`) is immediately active.
    Active { set_cookies: Vec<String> },
    /// Attack-mode PoW `bypass` cookie (`bypass.len() > 372`) requires browser `/validateBypass.js`
    /// clearance (never computed automatically by scry).
    RequiresBrowserPow {
        domain: String,
        open_url: String,
        set_cookies: Vec<String>,
    },
}

/// Structured error returned by imageboard write/CAPTCHA/bypass endpoints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostWriteError {
    /// Server reported `{"status": "bypassable"}` requiring a LynxChan `bypass` cookie.
    BlockBypassRequired {
        can_renew_via_captcha: bool,
        domain: String,
        open_url: String,
        message: String,
    },
    /// Edge `POWBlock` / Cloudflare gate or attack-mode PoW bypass requiring browser cookie import.
    BrowserClearanceRequired {
        domain: String,
        open_url: String,
        message: String,
    },
    /// 4chan IP-range block / email verification requirement.
    EmailVerificationRequired { message: String },
    /// Standard validation, cooldown, or server rejection message.
    Message(String),
}

impl PostWriteError {
    pub fn message(&self) -> &str {
        match self {
            Self::BlockBypassRequired { message, .. }
            | Self::BrowserClearanceRequired { message, .. }
            | Self::EmailVerificationRequired { message }
            | Self::Message(message) => message.as_str(),
        }
    }
}

impl std::fmt::Display for PostWriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl From<String> for PostWriteError {
    fn from(s: String) -> Self {
        Self::Message(s)
    }
}

/// A single multi-choice task inside a 2026 4chan T-Captcha challenge (`tasks` array in `twister` JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CaptchaTask {
    /// Cleaned instruction text (with hidden decoy spans removed).
    pub prompt_text: String,
    /// Inline reference images decoded from `<img src="data:image/...;base64,...">` in `str`.
    pub prompt_images_png: Vec<Vec<u8>>,
    /// Decoded PNG image when the task prompt itself is an image (`img` field on the task).
    pub title_image_png: Option<Vec<u8>>,
    /// Candidate option PNG images (`items` array) — the user selects 1 image index (`0..items_png.len()`) per task.
    pub items_png: Vec<Vec<u8>>,
}

/// Decoded 4chan T-Captcha challenge returned by `https://sys.4chan.org/captcha`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CaptchaChallenge {
    pub challenge: String,
    pub ttl: u64,
    pub cd: u64,
    pub img_width: u32,
    pub img_height: u32,
    pub bg_width: u32,
    pub img_png_bytes: Vec<u8>,
    pub bg_png_bytes: Option<Vec<u8>>,
    #[serde(default)]
    pub tasks: Vec<CaptchaTask>,
    #[serde(default)]
    pub ticket: Option<String>,
    #[serde(default)]
    pub remove_ticket: bool,
    #[serde(default)]
    pub set_cookies: Vec<String>,
    /// Cooldown or rate-limit message (`pcd_msg` / `error`) returned alongside a `ticket` by 4chan.
    #[serde(default)]
    pub cooldown_msg: Option<String>,
    /// Seconds to wait before retrying `/captcha?ticket=...` (`pcd` / `cd`).
    #[serde(default)]
    pub cooldown_secs: u64,
}

impl CaptchaChallenge {
    /// Returns `true` if 4chan returned `"challenge": "noop"` (no captcha verification required).
    pub fn is_noop(&self) -> bool {
        self.challenge.eq_ignore_ascii_case("noop")
    }
}

/// Request payload for creating a new thread (`resto == 0`) or replying to an existing thread (`resto > 0`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PostSubmissionRequest {
    pub board: String,
    pub resto: u64,
    pub name: String,
    pub options: String,
    pub subject: String,
    pub comment: String,
    pub password: String,
    pub spoiler: bool,
    pub sage: bool,
    pub randomize_filename: bool,
    /// Optional 4chan native board/troll flag code (e.g. `"AC"`, `"CM"`, or `""`/`"0"` for geo/none).
    pub flag: String,
    pub file_path: Option<PathBuf>,
    pub clipboard_image_png: Option<Vec<u8>>,
    pub attachments: Vec<DraftAttachment>,
    pub captcha_challenge: String,
    pub captcha_response: String,
    pub captcha_pre_solved: bool,
}

impl PostSubmissionRequest {
    /// Returns the ordered list of `0..N` attachments on this submission, falling back to legacy
    /// `clipboard_image_png` / `file_path` fields when `attachments` was not populated directly.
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
}

/// Outcome of a successful thread or reply submission to `sys.4chan.org/{board}/post`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostSubmissionOutcome {
    pub board: String,
    pub thread_no: u64,
    pub post_no: u64,
    pub set_cookies: Vec<String>,
}

/// Outcome of authenticating a 4chan Pass Token and PIN against `sys.4chan.org/auth`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassAuthOutcome {
    pub message: String,
    pub set_cookies: Vec<String>,
}

/// Request payload for deleting a post or its file attachment (`mode=usrdel` / `contentActions.js`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletePostRequest {
    pub board: String,
    pub thread_no: Option<u64>,
    pub post_no: u64,
    pub password: String,
    pub image_only: bool,
}

/// Pure-Rust standard Base64 decoder (handles both standard and URL-safe alphabets and whitespace).
pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.is_empty() {
        return Some(Vec::new());
    }

    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }

    let mut out = Vec::with_capacity((clean.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;

    for &b in &clean {
        if b == b'=' {
            break;
        }
        let v = val(b)?;
        buf = (buf << 6) | (v as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }

    Some(out)
}

/// Finds the byte index just past the matching closing `}` for a JSON object starting at `start_idx`.
fn find_balanced_json_end(s: &str, start_idx: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if bytes.get(start_idx).copied() != Some(b'{') {
        return None;
    }
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, &b) in bytes[start_idx..].iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(start_idx + offset + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// Checks whether an inline CSS `style="..."` attribute hides a decoy element (`display:none`, `opacity:0`, `width < 3px`),
/// matching `Chan4CaptchaTitleFormatter` in KurobaEx.
fn is_hidden_captcha_style(style_attr: &str) -> bool {
    for decl in style_attr.split(';') {
        let Some((k, v)) = decl.split_once(':') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim().to_ascii_lowercase();
        if key == "display" && val == "none" {
            return true;
        }
        if key == "opacity" && val.parse::<f32>().ok() == Some(0.0) {
            return true;
        }
        if key == "width"
            && let Some(px_str) = val.strip_suffix("px")
            && let Ok(px) = px_str.trim().parse::<i32>()
            && px < 3
        {
            return true;
        }
    }
    false
}

/// Extracts an attribute value (`attr_name="..."` or `attr_name='...'`) from an HTML opening tag.
fn extract_html_attr(tag_inner: &str, attr_name: &str) -> Option<String> {
    let lower = tag_inner.to_ascii_lowercase();
    let needle = format!("{}=", attr_name.to_ascii_lowercase());
    let start = lower.find(&needle)? + needle.len();
    let rest = tag_inner.get(start..)?.trim_start();
    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(stripped[..end].to_string())
    } else if let Some(stripped) = rest.strip_prefix('\'') {
        let end = stripped.find('\'')?;
        Some(stripped[..end].to_string())
    } else {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        Some(rest[..end].to_string())
    }
}

/// Formats a 4chan task prompt HTML string (`str`), stripping hidden decoy elements and extracting inline base64 PNGs
/// following `Chan4CaptchaTitleFormatter.kt` in KurobaEx.
pub fn format_captcha_task_title(raw_title: &str) -> (String, Vec<Vec<u8>>) {
    let mut cleaned = raw_title
        .replace("Use the scroll bar below to ", "")
        .replace(", then click Next.", "");
    if let Some(idx) = cleaned.find("find the image that") {
        cleaned.replace_range(idx..idx + 4, "Find");
    }

    let mut out_text = String::with_capacity(cleaned.len());
    let mut inline_images = Vec::new();
    let mut hidden_depth = 0usize;
    let mut hidden_tag_stack: Vec<String> = Vec::new();

    let mut cursor = 0;
    while cursor < cleaned.len() {
        let rest = &cleaned[cursor..];
        if let Some(lt_rel) = rest.find('<') {
            if hidden_depth == 0 {
                out_text.push_str(&rest[..lt_rel]);
            }
            let tag_start = cursor + lt_rel;
            let after_lt = &cleaned[tag_start + 1..];
            let Some(gt_rel) = after_lt.find('>') else {
                if hidden_depth == 0 {
                    out_text.push_str(&cleaned[tag_start..]);
                }
                break;
            };
            let tag_inner = after_lt[..gt_rel].trim();
            cursor = tag_start + 1 + gt_rel + 1;

            if let Some(closing) = tag_inner.strip_prefix('/') {
                let tag_name = closing
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if hidden_depth > 0
                    && hidden_tag_stack
                        .last()
                        .map(|t| t == &tag_name)
                        .unwrap_or(false)
                {
                    hidden_tag_stack.pop();
                    hidden_depth = hidden_depth.saturating_sub(1);
                }
                continue;
            }

            let is_self_closing = tag_inner.ends_with('/');
            let tag_name = tag_inner
                .trim_end_matches('/')
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();

            if hidden_depth > 0 {
                if !is_self_closing && !matches!(tag_name.as_str(), "img" | "br" | "hr") {
                    hidden_tag_stack.push(tag_name);
                    hidden_depth += 1;
                }
                continue;
            }

            if let Some(style_val) = extract_html_attr(tag_inner, "style")
                && is_hidden_captcha_style(&style_val)
            {
                if !is_self_closing && !matches!(tag_name.as_str(), "img" | "br" | "hr") {
                    hidden_tag_stack.push(tag_name);
                    hidden_depth += 1;
                }
                continue;
            }

            if tag_name == "img" {
                if let Some(src) = extract_html_attr(tag_inner, "src") {
                    let b64_part = src
                        .split_once(",")
                        .map(|(_, data)| data)
                        .unwrap_or(src.as_str());
                    if let Some(bytes) = decode_base64(b64_part)
                        && !bytes.is_empty()
                    {
                        inline_images.push(bytes);
                    }
                }
            } else if tag_name == "br" {
                out_text.push(' ');
            }
        } else {
            if hidden_depth == 0 {
                out_text.push_str(rest);
            }
            break;
        }
    }

    let decoded = decode_html_entities(&out_text);
    let normalized = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    (normalized, inline_images)
}

/// Extracts the inner captcha JSON string from either a raw JSON payload or 4chan's HTML `.postMessage({"twister":{...}})` wrapper,
/// matching `LoadChan4CaptchaUseCase.extractCaptchaInfoRawJson` in KurobaEx.
pub fn extract_captcha_json_from_response(raw_body: &str) -> Result<String, String> {
    if raw_body.contains("https://mcl.spur.us") {
        return Err(
            "4chan SpurUs anti-bot check detected (mcl.spur.us) — load a captcha once in your browser and re-import cookies in Settings → Session & Auth."
                .to_string(),
        );
    }

    let is_cloudflare_html = raw_body.contains("<title>Just a moment")
        || raw_body.contains("<title>Please wait")
        || raw_body.contains("Checking your browser before accessing")
        || raw_body.contains("Browser Integrity Check")
        || raw_body.contains("__cf_chl_");
    if is_cloudflare_html {
        return Err(
            "Blocked by Cloudflare challenge — copy your browser's requestHeaders / cf_clearance and matching User-Agent into Settings → Session & Auth."
                .to_string(),
        );
    }

    if let Some(pm_idx) = raw_body.find(".postMessage(") {
        let json_start = pm_idx + ".postMessage(".len();
        let after = &raw_body[json_start..];
        let trimmed_offset = after.len() - after.trim_start().len();
        let brace_start = json_start + trimmed_offset;
        if let Some(brace_end) = find_balanced_json_end(raw_body, brace_start) {
            let outer_json = &raw_body[brace_start..brace_end];
            if let Some(inner) = outer_json
                .strip_prefix("{\"twister\":")
                .and_then(|s| s.strip_suffix('}'))
            {
                return Ok(inner.trim().to_string());
            }
            return Ok(outer_json.to_string());
        }
    }

    Ok(raw_body.trim().to_string())
}

/// Extracts cooldown seconds from `pcd`, `cd`, or `cd_until` in a 4chan captcha JSON object.
fn extract_cooldown_secs(val: &serde_json::Value) -> u64 {
    let as_secs = |v: &serde_json::Value| -> Option<u64> {
        v.as_u64()
            .or_else(|| v.as_f64().map(|f| f.ceil().max(0.0) as u64))
    };
    if let Some(pcd) = val.get("pcd").and_then(as_secs)
        && pcd > 0
    {
        return pcd;
    }
    if let Some(cd) = val.get("cd").and_then(as_secs)
        && cd > 0
    {
        return cd;
    }
    if let Some(cd_until) = val.get("cd_until").and_then(as_secs) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if cd_until > now {
            return cd_until - now;
        }
    }
    0
}

/// Parses the payload from `https://sys.4chan.org/captcha` (supports both `.postMessage({"twister":{...}})` HTML,
/// 2026 `"tasks"` multi-choice image grid JSON, and legacy `"c"`/`"img"`/`"bg"` slider JSON).
pub fn parse_captcha_json(raw_body: &str) -> Result<CaptchaChallenge, String> {
    let extracted = extract_captcha_json_from_response(raw_body)?;
    let outer_val: serde_json::Value =
        serde_json::from_str(&extracted).map_err(|e| format!("Invalid captcha JSON: {}", e))?;
    let val = outer_val.get("twister").unwrap_or(&outer_val);

    // IMPORTANT: Always extract `ticket` BEFORE checking `pcd_msg` / `error`, matching
    // `LoadChan4CaptchaUseCase.await` in KurobaEx! When 4chan returns a cooldown (`pcd_msg`),
    // it also issues a new `"ticket"` in the same JSON object that must be persisted and sent
    // on the next `/captcha?board=...&ticket=...` request after the cooldown expires.
    let ticket = val
        .get("ticket")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string());
    let remove_ticket = val.get("ticket").and_then(|v| v.as_bool()) == Some(false);

    if let Some(raw_msg) = val
        .get("pcd_msg")
        .or_else(|| val.get("error"))
        .and_then(|v| v.as_str())
    {
        let cooldown_secs = extract_cooldown_secs(val);
        let cleaned_msg = clean_error_fragment(raw_msg);
        let msg = if cleaned_msg.is_empty() {
            raw_msg.to_string()
        } else {
            cleaned_msg
        };
        return Ok(CaptchaChallenge {
            challenge: String::new(),
            ttl: 0,
            cd: cooldown_secs,
            ticket,
            remove_ticket,
            cooldown_msg: Some(msg),
            cooldown_secs,
            ..Default::default()
        });
    }

    let challenge = val
        .get("challenge")
        .or_else(|| val.get("c"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let ttl = val.get("ttl").and_then(|v| v.as_u64()).unwrap_or(120);
    let cd = val.get("cd").and_then(|v| v.as_u64()).unwrap_or(0);

    if challenge.eq_ignore_ascii_case("noop") {
        return Ok(CaptchaChallenge {
            challenge: "noop".to_string(),
            ttl,
            cd,
            ticket,
            remove_ticket,
            ..Default::default()
        });
    }
    if challenge.is_empty() {
        return Err("Captcha challenge token ('challenge' / 'c') missing from response".to_string());
    }

    // 1. Check for 2026 4chan `tasks` multi-choice image grid format (`LoadChan4CaptchaUseCase.CaptchaInfoRaw`)
    if let Some(tasks_arr) = val.get("tasks").and_then(|v| v.as_array()) {
        let mut tasks = Vec::with_capacity(tasks_arr.len());
        for task_val in tasks_arr {
            let (prompt_text, prompt_images_png) =
                if let Some(raw_str) = task_val.get("str").and_then(|v| v.as_str()) {
                    format_captcha_task_title(raw_str)
                } else {
                    (String::new(), Vec::new())
                };
            let title_image_png = task_val
                .get("img")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .and_then(decode_base64);
            let mut items_png = Vec::new();
            if let Some(items_arr) = task_val.get("items").and_then(|v| v.as_array()) {
                for item in items_arr {
                    if let Some(b64) = item.as_str()
                        && let Some(bytes) = decode_base64(b64)
                    {
                        items_png.push(bytes);
                    }
                }
            }
            tasks.push(CaptchaTask {
                prompt_text,
                prompt_images_png,
                title_image_png,
                items_png,
            });
        }

        return Ok(CaptchaChallenge {
            challenge,
            ttl,
            cd,
            tasks,
            ticket,
            remove_ticket,
            ..Default::default()
        });
    }

    // 2. Legacy slider/text format (`img` / `bg`)
    let img_width = val
        .get("img_width")
        .or_else(|| val.get("tw"))
        .and_then(|v| v.as_u64())
        .unwrap_or(220) as u32;
    let img_height = val
        .get("img_height")
        .or_else(|| val.get("th"))
        .and_then(|v| v.as_u64())
        .unwrap_or(80) as u32;
    let bg_width = val
        .get("bg_width")
        .or_else(|| val.get("bw"))
        .and_then(|v| v.as_u64())
        .unwrap_or(img_width as u64 + 50) as u32;

    let img_b64 = val.get("img").and_then(|v| v.as_str()).unwrap_or_default();
    let img_png_bytes =
        decode_base64(img_b64).ok_or_else(|| "Failed to decode captcha foreground PNG".to_string())?;

    let bg_png_bytes = val
        .get("bg")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .and_then(decode_base64);

    Ok(CaptchaChallenge {
        challenge,
        ttl,
        cd,
        img_width,
        img_height,
        bg_width,
        img_png_bytes,
        bg_png_bytes,
        ticket,
        remove_ticket,
        ..Default::default()
    })
}

/// Builds a `multipart/form-data` request body and returns `(content_type_header, body_bytes)`.
pub fn build_multipart_post_body(req: &PostSubmissionRequest) -> Result<(String, Vec<u8>), String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(123456789);
    let boundary = format!("----scryChanBoundary{:x}", nanos);
    let mut body = Vec::with_capacity(4096);

    let mut push_field = |name: &str, value: &str| {
        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{}\"\r\n\r\n", name).as_bytes(),
        );
        body.extend_from_slice(value.as_bytes());
        body.extend_from_slice(b"\r\n");
    };

    push_field("MAX_FILE_SIZE", "10485760");
    push_field("mode", "regist");
    if req.resto > 0 {
        push_field("resto", &req.resto.to_string());
    }
    push_field("name", req.name.trim());
    push_field("email", req.options.trim());
    if req.resto == 0 || !req.subject.trim().is_empty() {
        push_field("sub", req.subject.trim());
    }
    push_field("com", &req.comment);
    push_field("pwd", req.password.trim());

    if req.spoiler {
        push_field("spoiler", "on");
    }
    if !req.flag.trim().is_empty() {
        push_field("flag", req.flag.trim());
    }

    if !req.captcha_challenge.trim().is_empty() {
        push_field("t-challenge", req.captcha_challenge.trim());
        push_field("t-response", req.captcha_response.trim());
    }

    // File attachment (either from clipboard PNG or disk file path)
    if let Some(png_bytes) = &req.clipboard_image_png {
        let filename = if req.randomize_filename {
            format!("{}.png", nanos)
        } else {
            "clipboard.png".to_string()
        };
        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"upfile\"; filename=\"{}\"\r\n",
                filename
            )
            .as_bytes(),
        );
        body.extend_from_slice(b"Content-Type: image/png\r\n\r\n");
        body.extend_from_slice(png_bytes);
        body.extend_from_slice(b"\r\n");
    } else if let Some(path) = &req.file_path {
        let file_bytes = std::fs::read(path)
            .map_err(|e| format!("Failed to read attachment '{}': {}", path.display(), e))?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bin")
            .to_ascii_lowercase();
        let mime = match ext.as_str() {
            "jpg" | "jpeg" => "image/jpeg",
            "png" => "image/png",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "webm" => "video/webm",
            "mp4" => "video/mp4",
            "pdf" => "application/pdf",
            _ => "application/octet-stream",
        };
        let filename = if req.randomize_filename {
            format!("{}.{}", nanos, ext)
        } else {
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("upload.bin")
                .replace('"', "_")
        };
        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"upfile\"; filename=\"{}\"\r\n",
                filename
            )
            .as_bytes(),
        );
        body.extend_from_slice(format!("Content-Type: {}\r\n\r\n", mime).as_bytes());
        body.extend_from_slice(&file_bytes);
        body.extend_from_slice(b"\r\n");
    }

    body.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());
    let content_type = format!("multipart/form-data; boundary={}", boundary);
    Ok((content_type, body))
}

/// Strips HTML tags from an error fragment and decodes HTML entities.
fn clean_error_fragment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let decoded = decode_html_entities(&out);
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Extracts an error message from a 4chan `sys.4chan.org` HTML response if present.
pub fn extract_chan_html_error(html: &str) -> Option<String> {
    if let Some(idx) = html.find("id=\"errmsg\"") {
        let after = &html[idx..];
        if let Some(gt) = after.find('>') {
            let content = &after[gt + 1..];
            let end = content
                .find("</span>")
                .or_else(|| content.find("</h3>"))
                .unwrap_or(content.len().min(400));
            let cleaned = clean_error_fragment(&content[..end]);
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
    }
    None
}

/// Parses the HTML response from `https://sys.4chan.org/{board}/post` (`mode=regist`).
pub fn parse_post_response_html(
    board: &str,
    resto: u64,
    html: &str,
    set_cookies: Vec<String>,
) -> Result<PostSubmissionOutcome, String> {
    if let Some(err) = extract_chan_html_error(html) {
        return Err(err);
    }

    // Look for `<!-- thread:123456,no:123789 -->`
    if let Some(marker_idx) = html.find("<!-- thread:") {
        let after = &html[marker_idx + "<!-- thread:".len()..];
        if let Some(end_idx) = after.find("-->") {
            let inner = after[..end_idx].trim();
            if let Some((t_part, no_part)) = inner.split_once(",no:") {
                let parsed_thread = t_part.trim().parse::<u64>().unwrap_or(0);
                let parsed_post = no_part.trim().parse::<u64>().unwrap_or(0);
                if parsed_post > 0 {
                    let final_thread = if parsed_thread > 0 {
                        parsed_thread
                    } else if resto > 0 {
                        resto
                    } else {
                        parsed_post
                    };
                    return Ok(PostSubmissionOutcome {
                        board: board.trim_matches('/').to_string(),
                        thread_no: final_thread,
                        post_no: parsed_post,
                        set_cookies,
                    });
                }
            }
        }
    }

    if html.contains("uploaded!") || html.contains("Post successful") {
        let fallback_thread = if resto > 0 { resto } else { 1 };
        return Ok(PostSubmissionOutcome {
            board: board.trim_matches('/').to_string(),
            thread_no: fallback_thread,
            post_no: fallback_thread,
            set_cookies,
        });
    }

    Err("Unexpected response from server (no post confirmation found)".to_string())
}

/// URL-encodes a single form parameter value.
pub fn url_encode_form_value(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Builds the `application/x-www-form-urlencoded` body for `mode=usrdel`.
pub fn build_delete_form_body(req: &DeletePostRequest) -> String {
    let mut form = format!(
        "mode=usrdel&{}=delete&pwd={}",
        req.post_no,
        url_encode_form_value(req.password.trim())
    );
    if req.image_only {
        form.push_str("&onlyimgdel=on");
    }
    form
}

/// Parses the HTML response from `mode=usrdel`.
pub fn parse_delete_response_html(html: &str) -> Result<(), String> {
    if let Some(err) = extract_chan_html_error(html) {
        return Err(err);
    }
    Ok(())
}

/// Parses the response from `https://sys.4chan.org/auth` (4chan Pass login).
pub fn parse_pass_auth_response(
    body: &str,
    set_cookies: Vec<String>,
) -> Result<PassAuthOutcome, String> {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(body)
        && let Some(status) = val.get("status").and_then(|v| v.as_str())
    {
        if status.eq_ignore_ascii_case("SUCCESS") {
            let msg = val
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("4chan Pass authenticated!")
                .to_string();
            return Ok(PassAuthOutcome {
                message: msg,
                set_cookies,
            });
        } else {
            let err = val
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("4chan Pass authentication failed");
            return Err(err.to_string());
        }
    }

    if let Some(err) = extract_chan_html_error(body) {
        return Err(err);
    }

    let has_pass_cookie = set_cookies
        .iter()
        .any(|c| c.contains("pass_id=") || c.contains("4chan_pass="));
    if has_pass_cookie || body.contains("Success!") || body.contains("Your device is now authorized")
    {
        return Ok(PassAuthOutcome {
            message: "4chan Pass authorized".to_string(),
            set_cookies,
        });
    }

    Err("4chan Pass login failed: invalid Token or PIN".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_base64_and_captcha_json_parsing() {
        // 1x1 transparent PNG in base64
        let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let json = format!(
            r#"{{"c":"challenge_123","ttl":120,"cd":5,"img":"{}","img_width":200,"img_height":80,"bg":"{}","bg_width":260}}"#,
            png_b64, png_b64
        );
        let challenge = parse_captcha_json(&json).expect("Valid captcha JSON");
        assert_eq!(challenge.challenge, "challenge_123");
        assert_eq!(challenge.ttl, 120);
        assert_eq!(challenge.img_width, 200);
        assert_eq!(challenge.bg_width, 260);
        assert!(challenge.img_png_bytes.starts_with(b"\x89PNG"));
        assert!(challenge.bg_png_bytes.as_ref().unwrap().starts_with(b"\x89PNG"));
    }

    #[test]
    fn test_parse_post_and_error_responses() {
        let success_html = r#"<html><body><span id="msg">Post successful!</span><!-- thread:110203754,no:110209999 --></body></html>"#;
        let outcome = parse_post_response_html("g", 110203754, success_html, vec![]).unwrap();
        assert_eq!(outcome.board, "g");
        assert_eq!(outcome.thread_no, 110203754);
        assert_eq!(outcome.post_no, 110209999);

        let err_html = r#"<html><body><span id="errmsg" style="color: red;">Error: You must wait 12 seconds before posting a reply.</span></body></html>"#;
        let err = parse_post_response_html("g", 110203754, err_html, vec![]).unwrap_err();
        assert_eq!(err, "Error: You must wait 12 seconds before posting a reply.");
    }

    #[test]
    fn test_kuroba_postmessage_tasks_captcha_and_decoy_stripping() {
        let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let html = format!(
            r#"<!DOCTYPE html><html><body><script>window.parent.postMessage({{"twister":{{"challenge":"ch_2026","ttl":120,"ticket":"ticket_abc_999","tasks":[{{"str":"Use the scroll bar below to find the image that <span style=\"display:none\">DECOY1</span><span style=\"opacity:0\">DECOY2</span><span style=\"width:1px\">DECOY3</span><b>is not like the others</b>, then click Next.","items":["{0}","{0}","{0}","{0}"]}}]}}}}, '*');</script></body></html>"#,
            png_b64
        );
        let challenge = parse_captcha_json(&html).expect("Should parse postMessage twister HTML");
        assert_eq!(challenge.challenge, "ch_2026");
        assert_eq!(challenge.ttl, 120);
        assert_eq!(challenge.ticket.as_deref(), Some("ticket_abc_999"));
        assert!(!challenge.remove_ticket);
        assert_eq!(challenge.tasks.len(), 1);
        assert_eq!(
            challenge.tasks[0].prompt_text,
            "Find the image that is not like the others"
        );
        assert_eq!(challenge.tasks[0].items_png.len(), 4);
    }

    #[test]
    fn test_cloudflare_html_challenge_detection() {
        let cf_html = r#"<!DOCTYPE html><html><head><title>Just a moment...</title></head><body>Checking your browser before accessing sys.4chan.org.</body></html>"#;
        let err = parse_captcha_json(cf_html).unwrap_err();
        assert!(err.contains("Blocked by Cloudflare"));
    }

    #[test]
    fn test_pcd_cooldown_preserves_ticket_and_cleans_html() {
        let cooldown_html = r#"<!DOCTYPE html><html><body><script>window.parent.postMessage({"twister":{"pcd":60,"pcd_msg":"Please wait a while before making a post, or <a href=\"https://sys.4chan.org/signin\" target=\"_blank\">verify your email</a>","ticket":"cooldown_ticket_xyz"}}, '*');</script></body></html>"#;
        let challenge = parse_captcha_json(cooldown_html)
            .expect("Cooldown response should return Ok(CaptchaChallenge) so ticket is saved");
        assert_eq!(challenge.ticket.as_deref(), Some("cooldown_ticket_xyz"));
        assert_eq!(challenge.cooldown_secs, 60);
        assert_eq!(
            challenge.cooldown_msg.as_deref(),
            Some("Please wait a while before making a post, or verify your email")
        );
    }
}
