use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::archive::Archive;
use super::board::{Board, BoardsResponse};
use super::catalog::{CatalogPage, CatalogResponse, CatalogThread};
use super::endpoint::SiteId;
use super::index::{IndexPage, PageThread};
use super::post::{
    LynxChanAttachmentSpec, MediaRef, Post, PostAttachment, Thread, extract_html_quote_targets,
    fnv1a_64, sanitize_markup_for_lynxchan,
};
use super::posting::{
    DeletePostRequest, PostSubmissionOutcome, PostSubmissionRequest, PostWriteError,
};
use super::ApiError;
use crate::model::draft::{DraftAttachmentSource, SiteCapabilities};
use crate::model::db::format_unix_timestamp;

/// Pure-Rust civil-to-epoch conversion (Howard Hinnant algorithm) for ISO-8601 / RFC 3339 timestamps.
pub(crate) fn parse_iso8601_unix_secs(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.len() < 19 {
        return None;
    }
    let year = s.get(0..4)?.parse::<i64>().ok()?;
    if s.as_bytes().get(4).copied()? != b'-' {
        return None;
    }
    let month = s.get(5..7)?.parse::<u32>().ok()?;
    if !(1..=12).contains(&month) || s.as_bytes().get(7).copied()? != b'-' {
        return None;
    }
    let day = s.get(8..10)?.parse::<u32>().ok()?;
    if !(1..=31).contains(&day) {
        return None;
    }
    let sep = s.as_bytes().get(10).copied()?;
    if sep != b'T' && sep != b't' && sep != b' ' {
        return None;
    }
    let hour = s.get(11..13)?.parse::<u64>().ok()?;
    if hour > 23 || s.as_bytes().get(13).copied()? != b':' {
        return None;
    }
    let minute = s.get(14..16)?.parse::<u64>().ok()?;
    if minute > 59 || s.as_bytes().get(16).copied()? != b':' {
        return None;
    }
    let second = s.get(17..19)?.parse::<u64>().ok()?;
    if second > 60 {
        return None;
    }

    let mut rem = s.get(19..).unwrap_or("");
    if let Some(after_dot) = rem.strip_prefix('.') {
        let frac_digits = after_dot
            .as_bytes()
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        rem = after_dot.get(frac_digits..).unwrap_or("");
    }

    let tz_offset_secs: i64 = if rem.is_empty() || rem.eq_ignore_ascii_case("z") {
        0
    } else if let Some(sign) = rem.as_bytes().first().copied()
        && (sign == b'+' || sign == b'-')
    {
        let tz_body = rem.get(1..)?;
        let (tz_h_str, tz_m_str) = if let Some((h, m)) = tz_body.split_once(':') {
            (h, m)
        } else if tz_body.len() >= 4 {
            (tz_body.get(0..2)?, tz_body.get(2..4)?)
        } else {
            return None;
        };
        let tz_h = tz_h_str.parse::<i64>().ok()?;
        let tz_m = tz_m_str.get(..2.min(tz_m_str.len()))?.parse::<i64>().ok()?;
        let total = tz_h * 3600 + tz_m * 60;
        if sign == b'+' { total } else { -total }
    } else {
        0
    };

    // Days since 1970-01-01
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;

    let utc_secs = days
        .saturating_mul(86_400)
        .saturating_add((hour * 3600 + minute * 60 + second) as i64)
        .saturating_sub(tz_offset_secs);
    (utc_secs >= 0).then_some(utc_secs as u64)
}

/// Splits LynxChan `"Name#trip"` / `"Name##securetrip"` into `(name, Option<trip>)`.
pub(crate) fn split_lynxchan_name_and_trip(raw_name: &str) -> (String, Option<String>) {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return ("Anonymous".to_string(), None);
    }
    let Some(hash_idx) = trimmed.find('#') else {
        return (trimmed.to_string(), None);
    };
    let author_part = trimmed.get(..hash_idx).unwrap_or("").trim();
    let author = if author_part.is_empty() {
        "Anonymous".to_string()
    } else {
        author_part.to_string()
    };
    let after_first = trimmed.get(hash_idx + 1..).unwrap_or("");
    let trip = if let Some(secure_rest) = after_first.strip_prefix('#') {
        let t = secure_rest.trim();
        (!t.is_empty()).then(|| format!("!!{t}"))
    } else {
        let t = after_first.trim();
        (!t.is_empty()).then(|| format!("!{t}"))
    };
    (author, trip)
}

fn extract_iso_country_from_lynx(
    flag_code: Option<&str>,
    flag_path: Option<&str>,
) -> Option<String> {
    if let Some(fc) = flag_code {
        let stripped = fc.trim().trim_start_matches('-');
        if stripped.len() == 2 && stripped.chars().all(|c| c.is_ascii_alphabetic()) {
            return Some(stripped.to_ascii_uppercase());
        }
    }
    if let Some(fp) = flag_path {
        let trimmed = fp.trim();
        if let Some(rest) = trimmed
            .strip_prefix("/.static/flags/")
            .or_else(|| trimmed.strip_prefix(".static/flags/"))
        {
            let stem = rest.split('.').next().unwrap_or("");
            if stem.len() == 2 && stem.chars().all(|c| c.is_ascii_alphabetic()) {
                return Some(stem.to_ascii_uppercase());
            }
        }
    }
    None
}

fn extract_sha256_and_ext(path: &str, original_name: &str, mime: Option<&str>) -> (String, String) {
    let clean_path = path.trim().split(['?', '#']).next().unwrap_or("");
    let basename = clean_path.rsplit('/').next().unwrap_or(clean_path);
    let (stem_raw, path_ext) = match basename.rsplit_once('.') {
        Some((st, ex)) if !st.is_empty() && !ex.is_empty() => (st, Some(format!(".{}", ex.to_ascii_lowercase()))),
        _ => (basename, None),
    };
    let orig_ext = original_name
        .rsplit_once('.')
        .and_then(|(_, ex)| (!ex.is_empty() && ex.len() <= 8).then(|| format!(".{}", ex.to_ascii_lowercase())));
    let mime_ext = mime.and_then(|m| match m.trim().to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => Some(".jpg".to_string()),
        "image/png" => Some(".png".to_string()),
        "image/gif" => Some(".gif".to_string()),
        "image/webp" => Some(".webp".to_string()),
        "image/bmp" | "image/x-ms-bmp" => Some(".bmp".to_string()),
        "audio/ogg" | "application/ogg" => Some(".ogg".to_string()),
        "video/webm" | "audio/webm" => Some(".webm".to_string()),
        "video/mp4" => Some(".mp4".to_string()),
        "text/plain" => Some(".txt".to_string()),
        _ => None,
    });
    let ext = path_ext
        .or(orig_ext)
        .or(mime_ext)
        .unwrap_or_else(|| ".jpg".to_string());

    let is_hex_64 = stem_raw.len() == 64 && stem_raw.chars().all(|c| c.is_ascii_hexdigit());
    let file_id = if is_hex_64 {
        stem_raw.to_ascii_lowercase()
    } else {
        let h = fnv1a_64(clean_path.as_bytes());
        format!("{h:016x}")
    };
    (file_id, ext)
}

fn strip_original_filename_ext<'a>(original_name: &'a str, dot_ext: &str) -> &'a str {
    let trimmed = original_name.trim();
    let stem_len = trimmed.len().saturating_sub(dot_ext.len());
    if trimmed.len() > dot_ext.len()
        && let Some(suffix) = trimmed.get(stem_len..)
        && suffix.eq_ignore_ascii_case(dot_ext)
        && let Some(stem) = trimmed.get(..stem_len)
    {
        stem
    } else {
        trimmed
    }
}

fn compute_lynx_thumb_dims(
    w: Option<u32>,
    h: Option<u32>,
    spoiler_or_generic: bool,
    max_box: f32,
) -> (Option<u32>, Option<u32>) {
    if spoiler_or_generic {
        return (Some(125), Some(125));
    }
    let Some((ow, oh)) = w.zip(h).filter(|&(pw, ph)| pw > 0 && ph > 0) else {
        return (Some(125), Some(125));
    };
    let scale = (max_box / (ow as f32))
        .min(max_box / (oh as f32))
        .min(1.0);
    let tw = ((ow as f32) * scale).round().max(1.0) as u32;
    let th = ((oh as f32) * scale).round().max(1.0) as u32;
    (Some(tw), Some(th))
}

fn deserialize_null_bool<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(match Option::<Value>::deserialize(deserializer)? {
        Some(Value::Bool(b)) => b,
        Some(Value::Number(n)) => n.as_i64().is_some_and(|v| v != 0),
        Some(Value::String(s)) => {
            let t = s.trim();
            t.eq_ignore_ascii_case("true") || t == "1"
        }
        _ => false,
    })
}

fn deserialize_null_string<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_null_vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_opt_u64_lenient<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(match Option::<Value>::deserialize(deserializer)? {
        Some(Value::Number(n)) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|&f| f >= 0.0).map(|f| f as u64)),
        Some(Value::String(s)) => s.trim().parse::<u64>().ok(),
        _ => None,
    })
}

fn deserialize_opt_u32_lenient<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(deserialize_opt_u64_lenient(deserializer)?
        .and_then(|v| u32::try_from(v).ok().or(Some(u32::MAX))))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LynxFileWire {
    #[serde(default)]
    original_name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_string")]
    path: String,
    #[serde(default, deserialize_with = "deserialize_null_string")]
    thumb: String,
    #[serde(default)]
    mime: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_u64_lenient")]
    size: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_opt_u32_lenient")]
    width: Option<u32>,
    #[serde(default, deserialize_with = "deserialize_opt_u32_lenient")]
    height: Option<u32>,
    #[serde(default)]
    sha256: Option<String>,
}

impl LynxFileWire {
    fn into_attachment(
        self,
        site_id: &SiteId,
        board: &str,
        thread_no: u64,
        post_time: u64,
        index: usize,
    ) -> Option<PostAttachment> {
        if self.path.trim().is_empty() {
            return None;
        }
        let orig_name_raw = self.original_name.as_deref().unwrap_or("file");
        let (derived_id, dot_ext) =
            extract_sha256_and_ext(&self.path, orig_name_raw, self.mime.as_deref());
        let sha_id = self
            .sha256
            .as_deref()
            .filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()))
            .map(str::to_ascii_lowercase)
            .unwrap_or(derived_id);
        let clean_stem_name = strip_original_filename_ext(orig_name_raw, &dot_ext);
        let thumb_lower = self.thumb.to_ascii_lowercase();
        let spoiler = thumb_lower.contains("spoiler");
        let generic_thumb = spoiler
            || thumb_lower.contains("genericthumb")
            || thumb_lower.contains("audiothumb")
            || thumb_lower.contains("mimethumbs");
        let (tn_w, tn_h) = compute_lynx_thumb_dims(self.width, self.height, generic_thumb, 220.0);
        let remote_thumb = if self.thumb.trim().is_empty() {
            self.path.clone()
        } else {
            self.thumb
        };
        let mut att = PostAttachment::from_lynxchan_sha256(LynxChanAttachmentSpec {
            site_id,
            board,
            thread_no,
            post_time,
            index,
            sha256: &sha_id,
            filename: if clean_stem_name.is_empty() {
                "file"
            } else {
                clean_stem_name
            },
            ext: &dot_ext,
            mime: self.mime,
            fsize: self.size.unwrap_or(0),
            w: self.width,
            h: self.height,
            tn_w,
            tn_h,
            spoiler,
            remote_url: self.path,
            remote_thumb_url: remote_thumb,
        });
        // Ensure custom spoiler/generic thumb stem doesn't collide with unspoilered t_{sha256}
        if spoiler {
            let spoiler_stem = format!("spoiler_{sha_id}");
            att.thumb = MediaRef::ThreadThumbnail {
                site: Some(site_id.clone()),
                board: board.trim_matches('/').to_lowercase(),
                thread_no,
                post_time,
                thumb_stem: spoiler_stem,
                fallback_orig_filename: None,
            };
        }
        Some(att)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LynxReplyWire {
    #[serde(default, deserialize_with = "deserialize_opt_u64_lenient")]
    post_id: Option<u64>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    trip: Option<String>,
    #[serde(default)]
    signed_role: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    markdown: Option<String>,
    #[serde(default)]
    creation: Option<String>,
    #[serde(default)]
    flag: Option<String>,
    #[serde(default)]
    flag_name: Option<String>,
    #[serde(default)]
    flag_code: Option<String>,
    #[serde(default)]
    ban_message: Option<String>,
    #[serde(default)]
    last_edit_time: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_vec")]
    files: Vec<LynxFileWire>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LynxThreadWire {
    #[serde(default)]
    board_uri: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_u64_lenient")]
    thread_id: Option<u64>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    trip: Option<String>,
    #[serde(default)]
    signed_role: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    markdown: Option<String>,
    #[serde(default)]
    creation: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_bool")]
    pinned: bool,
    #[serde(default, deserialize_with = "deserialize_null_bool")]
    locked: bool,
    #[serde(default, deserialize_with = "deserialize_null_bool")]
    archived: bool,
    #[serde(default, deserialize_with = "deserialize_null_bool")]
    auto_sage: bool,
    #[serde(default, deserialize_with = "deserialize_null_bool")]
    #[allow(dead_code)]
    cyclic: bool,
    #[serde(default, deserialize_with = "deserialize_opt_u32_lenient")]
    unique_posters: Option<u32>,
    #[serde(default, deserialize_with = "deserialize_opt_u32_lenient")]
    omitted_posts: Option<u32>,
    #[serde(default, deserialize_with = "deserialize_opt_u32_lenient")]
    omitted_files: Option<u32>,
    #[serde(default)]
    flag: Option<String>,
    #[serde(default)]
    flag_name: Option<String>,
    #[serde(default)]
    flag_code: Option<String>,
    #[serde(default)]
    ban_message: Option<String>,
    #[serde(default)]
    last_edit_time: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_vec")]
    files: Vec<LynxFileWire>,
    #[serde(default, deserialize_with = "deserialize_null_vec")]
    posts: Vec<LynxReplyWire>,
}

fn format_lynx_comment_html(
    markdown: Option<&str>,
    message: Option<&str>,
    ban_message: Option<&str>,
    last_edit_time: Option<&str>,
) -> Option<String> {
    let base = match markdown.filter(|m| !m.is_empty()) {
        Some(md) => sanitize_markup_for_lynxchan(md),
        None => message
            .filter(|m| !m.is_empty())
            .map(|m| m.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"))
            .unwrap_or_default(),
    };
    let mut out = base;
    if let Some(edit_ts) = last_edit_time.filter(|s| !s.trim().is_empty()) {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("[Edited: {}]", edit_ts.trim()));
    }
    if let Some(ban) = ban_message.filter(|s| !s.trim().is_empty()) {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("({})", ban.trim()));
    }
    (!out.is_empty()).then_some(out)
}

fn convert_lynx_thread_wire(
    wire: LynxThreadWire,
    site_id: &SiteId,
    default_board: &str,
) -> Option<Vec<Post>> {
    let thread_no = wire.thread_id.filter(|&id| id > 0)?;
    let board = wire
        .board_uri
        .as_deref()
        .map(|b| b.trim().trim_matches('/').to_ascii_lowercase())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| default_board.trim().trim_matches('/').to_ascii_lowercase());

    let op_time = wire
        .creation
        .as_deref()
        .and_then(parse_iso8601_unix_secs)
        .unwrap_or(0);
    let (op_name, parsed_trip) =
        split_lynxchan_name_and_trip(wire.name.as_deref().unwrap_or("Anonymous"));
    let op_trip = wire
        .trip
        .filter(|s| !s.trim().is_empty())
        .or(parsed_trip);
    let op_com = format_lynx_comment_html(
        wire.markdown.as_deref(),
        wire.message.as_deref(),
        wire.ban_message.as_deref(),
        wire.last_edit_time.as_deref(),
    );
    let op_quotes = op_com
        .as_deref()
        .map(extract_html_quote_targets)
        .unwrap_or_default();

    let op_attachments: Vec<PostAttachment> = wire
        .files
        .into_iter()
        .enumerate()
        .filter_map(|(idx, f)| f.into_attachment(site_id, &board, thread_no, op_time, idx))
        .collect();

    let reply_files_in_preview: u32 = wire
        .posts
        .iter()
        .map(|r| r.files.len() as u32)
        .sum();
    let total_replies = wire
        .omitted_posts
        .unwrap_or(0)
        .saturating_add(wire.posts.len() as u32);
    let total_images = (op_attachments.len() as u32)
        .saturating_add(reply_files_in_preview)
        .saturating_add(wire.omitted_files.unwrap_or(0));

    let op_country = extract_iso_country_from_lynx(wire.flag_code.as_deref(), wire.flag.as_deref());
    let op_flag_override = wire.flag.filter(|s| !s.trim().is_empty());

    let _ = wire.email;
    let mut op = Post {
        no: thread_no,
        resto: 0,
        sticky: wire.pinned.then_some(1),
        closed: wire.locked.then_some(1),
        archived: wire.archived.then_some(1),
        bumplimit: wire.auto_sage.then_some(1),
        time: op_time,
        now: Some(format_unix_timestamp(op_time)),
        name: op_name,
        trip: op_trip,
        id: wire.id.filter(|s| !s.trim().is_empty()),
        capcode: wire.signed_role.filter(|s| !s.trim().is_empty()),
        country: op_country,
        country_name: wire.flag_name.filter(|s| !s.trim().is_empty()),
        sub: wire.subject.filter(|s| !s.trim().is_empty()),
        com: op_com,
        omitted_posts: wire.omitted_posts,
        omitted_images: wire.omitted_files,
        replies: Some(total_replies),
        images: Some(total_images),
        unique_ips: wire.unique_posters,
        quote_targets: op_quotes,
        attachments: op_attachments,
        site_id: Some(site_id.clone()),
        origin_board: (!board.is_empty()).then(|| board.clone()),
        flag_url_override: op_flag_override,
        ..Default::default()
    };
    op.sync_legacy_fields_from_primary_attachment();

    let mut posts = Vec::with_capacity(1 + wire.posts.len());
    posts.push(op);

    for rep in wire.posts {
        let Some(post_no) = rep.post_id.filter(|&id| id > 0) else {
            continue;
        };
        let rep_time = rep
            .creation
            .as_deref()
            .and_then(parse_iso8601_unix_secs)
            .unwrap_or(op_time);
        let (rep_name, rep_parsed_trip) =
            split_lynxchan_name_and_trip(rep.name.as_deref().unwrap_or("Anonymous"));
        let rep_trip = rep
            .trip
            .filter(|s| !s.trim().is_empty())
            .or(rep_parsed_trip);
        let rep_com = format_lynx_comment_html(
            rep.markdown.as_deref(),
            rep.message.as_deref(),
            rep.ban_message.as_deref(),
            rep.last_edit_time.as_deref(),
        );
        let rep_quotes = rep_com
            .as_deref()
            .map(extract_html_quote_targets)
            .unwrap_or_default();
        let rep_atts: Vec<PostAttachment> = rep
            .files
            .into_iter()
            .enumerate()
            .filter_map(|(idx, f)| f.into_attachment(site_id, &board, thread_no, rep_time, idx))
            .collect();
        let rep_country =
            extract_iso_country_from_lynx(rep.flag_code.as_deref(), rep.flag.as_deref());
        let rep_flag_override = rep.flag.filter(|s| !s.trim().is_empty());
        let _ = rep.email;

        let mut reply_post = Post {
            no: post_no,
            resto: thread_no,
            time: rep_time,
            now: Some(format_unix_timestamp(rep_time)),
            name: rep_name,
            trip: rep_trip,
            id: rep.id.filter(|s| !s.trim().is_empty()),
            capcode: rep.signed_role.filter(|s| !s.trim().is_empty()),
            country: rep_country,
            country_name: rep.flag_name.filter(|s| !s.trim().is_empty()),
            sub: rep.subject.filter(|s| !s.trim().is_empty()),
            com: rep_com,
            quote_targets: rep_quotes,
            attachments: rep_atts,
            site_id: Some(site_id.clone()),
            origin_board: (!board.is_empty()).then(|| board.clone()),
            flag_url_override: rep_flag_override,
            ..Default::default()
        };
        reply_post.sync_legacy_fields_from_primary_attachment();
        posts.push(reply_post);
    }

    Some(posts)
}

/// Parses LynxChan OP-at-root `/{board}/res/{threadId}.json` (or already-normalized `Thread` JSON).
pub(crate) fn parse_lynxchan_thread(
    json_str: &str,
    site_id: &SiteId,
    default_board: &str,
) -> Result<Thread, ApiError> {
    let val: Value = serde_json::from_str(json_str)?;
    if val.get("threadId").is_some() {
        let wire: LynxThreadWire = serde_json::from_value(val)?;
        let posts = convert_lynx_thread_wire(wire, site_id, default_board)
            .ok_or_else(|| ApiError::InvalidFormat("Missing threadId in LynxChan thread JSON".to_string()))?;
        Ok(Thread::new(posts))
    } else {
        let mut thread: Thread = serde_json::from_value(val)?;
        thread.stamp_context(site_id, default_board, 0);
        Ok(thread)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LynxIndexWire {
    #[serde(default, deserialize_with = "deserialize_null_vec")]
    threads: Vec<LynxThreadWire>,
}

/// Parses LynxChan `/{board}/{page}.json` (including `/overboard/`, `/sfw/`, and `/{b1}+{b2}/`).
pub(crate) fn parse_lynxchan_index_page(
    json_str: &str,
    site_id: &SiteId,
    default_board: &str,
) -> Result<IndexPage, ApiError> {
    let val: Value = serde_json::from_str(json_str)?;
    let is_lynx = val
        .get("threads")
        .and_then(Value::as_array)
        .is_some_and(|arr| arr.first().is_none_or(|t| t.get("threadId").is_some()));
    if is_lynx {
        let wire: LynxIndexWire = serde_json::from_value(val)?;
        let threads = wire
            .threads
            .into_iter()
            .filter_map(|tw| convert_lynx_thread_wire(tw, site_id, default_board).map(PageThread::new))
            .collect();
        Ok(IndexPage { threads })
    } else {
        let mut page: IndexPage = serde_json::from_value(val)?;
        for pt in &mut page.threads {
            let tno = pt.op().map(|op| op.no).unwrap_or(0);
            for p in &mut pt.posts {
                p.stamp_context(site_id, default_board, tno);
            }
        }
        Ok(page)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LynxCatalogItemWire {
    #[serde(default)]
    board_uri: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_u64_lenient")]
    thread_id: Option<u64>,
    #[serde(default, deserialize_with = "deserialize_opt_u32_lenient")]
    page: Option<u32>,
    #[serde(default, deserialize_with = "deserialize_opt_u32_lenient")]
    post_count: Option<u32>,
    #[serde(default, deserialize_with = "deserialize_opt_u32_lenient")]
    file_count: Option<u32>,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    markdown: Option<String>,
    #[serde(default)]
    thumb: Option<String>,
    #[serde(default)]
    mime: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_bool")]
    locked: bool,
    #[serde(default, deserialize_with = "deserialize_null_bool")]
    pinned: bool,
    #[serde(default, deserialize_with = "deserialize_null_bool")]
    auto_sage: bool,
    #[serde(default)]
    last_bump: Option<String>,
    #[serde(default)]
    creation: Option<String>,
}

fn catalog_thumb_stem_from_url(thumb_url: &str, thread_no: u64) -> String {
    let clean = thumb_url.trim().split(['?', '#']).next().unwrap_or("");
    let lower = clean.to_ascii_lowercase();
    if lower.contains("spoiler") {
        return format!("spoiler_cat_{thread_no}");
    }
    let base = clean.rsplit('/').next().unwrap_or("");
    let without_ext = match base.rsplit_once('.') {
        Some((st, _)) if !st.is_empty() => st,
        _ => base,
    };
    let mut sanitized = String::with_capacity(without_ext.len());
    for c in without_ext.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            sanitized.push(c);
        }
    }
    if sanitized.is_empty() {
        format!("cat_{thread_no}")
    } else {
        sanitized
    }
}

/// Parses LynxChan flat `/{board}/catalog.json` array (or already-normalized paged `CatalogResponse`).
pub(crate) fn parse_lynxchan_catalog(
    json_str: &str,
    site_id: &SiteId,
    default_board: &str,
) -> Result<CatalogResponse, ApiError> {
    let val: Value = serde_json::from_str(json_str)?;
    let Some(arr) = val.as_array() else {
        return Err(ApiError::InvalidFormat(
            "Expected JSON array for LynxChan catalog.json".to_string(),
        ));
    };
    if arr.is_empty() {
        return Ok(vec![CatalogPage {
            page: 1,
            threads: Vec::new(),
        }]);
    }
    if arr.first().is_some_and(|first| first.get("threads").is_some()) {
        let pages: CatalogResponse = serde_json::from_value(val)?;
        return Ok(pages);
    }

    let items: Vec<LynxCatalogItemWire> = serde_json::from_value(val)?;
    let fallback_b = default_board.trim().trim_matches('/').to_ascii_lowercase();
    let mut threads = Vec::with_capacity(items.len());

    for item in items {
        let Some(thread_id) = item.thread_id.filter(|&id| id > 0) else {
            continue;
        };
        let board = item
            .board_uri
            .as_deref()
            .map(|b| b.trim().trim_matches('/').to_ascii_lowercase())
            .filter(|b| !b.is_empty())
            .unwrap_or_else(|| fallback_b.clone());
        let bump_ts = item
            .last_bump
            .as_deref()
            .and_then(parse_iso8601_unix_secs)
            .unwrap_or(0);
        let creation_ts = item.creation.as_deref().and_then(parse_iso8601_unix_secs);
        let time = creation_ts.unwrap_or(bump_ts);
        let time_is_bump_fallback = creation_ts.is_none();

        let thumb_clean = item.thumb.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let has_thumb = thumb_clean.is_some();
        let spoiler = thumb_clean
            .is_some_and(|t| t.to_ascii_lowercase().contains("spoiler"));
        let thumb_stem = thumb_clean.map(|t| catalog_thumb_stem_from_url(t, thread_id));
        let thumb_ref = thumb_stem.as_ref().map(|stem| MediaRef::CatalogThumbnail {
            site: Some(site_id.clone()),
            board: board.clone(),
            thread_no: thread_id,
            post_time: time,
            thumb_stem: stem.clone(),
        });

        let com = format_lynx_comment_html(
            item.markdown.as_deref(),
            item.message.as_deref(),
            None,
            None,
        );
        // LynxChan postCount includes OP in some views or replies; Aleph displays postCount & fileCount (+1 if OP has thumb)
        let replies = item.post_count.unwrap_or(0);
        let images = item
            .file_count
            .unwrap_or(0)
            .saturating_add(u32::from(has_thumb));
        let _ = (item.page, item.mime);

        threads.push(CatalogThread {
            no: thread_id,
            resto: 0,
            sticky: item.pinned.then_some(1),
            closed: item.locked.then_some(1),
            bumplimit: item.auto_sage.then_some(1),
            now: Some(format_unix_timestamp(time)),
            time,
            name: "Anonymous".to_string(),
            sub: item.subject.filter(|s| !s.trim().is_empty()),
            com,
            spoiler: spoiler.then_some(1),
            replies: Some(replies),
            images: Some(images),
            last_modified: Some(bump_ts),
            site_id: Some(site_id.clone()),
            origin_board: (!board.is_empty()).then_some(board),
            thumb_stem_override: thumb_stem,
            thumb_url_override: thumb_clean.map(str::to_string),
            thumb: thumb_ref,
            time_is_bump_fallback,
            ..Default::default()
        });
    }

    Ok(vec![CatalogPage { page: 1, threads }])
}

/// Parses LynxChan `/webring.json`, `/index.json`, or `/boards.js?json=1` into [`BoardsResponse`].
pub(crate) fn parse_lynxchan_boards(json_str: &str) -> Result<BoardsResponse, ApiError> {
    let val: Value = serde_json::from_str(json_str)?;
    let arr_opt = if let Some(arr) = val.as_array() {
        Some(arr)
    } else if let Some(arr) = val.get("boards").and_then(Value::as_array) {
        Some(arr)
    } else if let Some(arr) = val.get("topBoards").and_then(Value::as_array) {
        Some(arr)
    } else {
        val.get("data")
            .and_then(|d| d.get("boards"))
            .and_then(Value::as_array)
    };

    let Some(arr) = arr_opt else {
        return Err(ApiError::InvalidFormat(
            "Unrecognized LynxChan boards directory JSON".to_string(),
        ));
    };

    let mut boards = Vec::with_capacity(arr.len());
    for entry in arr {
        let code = entry
            .get("uri")
            .or_else(|| entry.get("boardUri"))
            .or_else(|| entry.get("board"))
            .and_then(Value::as_str)
            .map(|s| s.trim().trim_matches('/').to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        let Some(board_code) = code else { continue };
        let title = entry
            .get("title")
            .or_else(|| entry.get("boardName"))
            .and_then(Value::as_str)
            .unwrap_or(&board_code)
            .to_string();
        let desc = entry
            .get("subtitle")
            .or_else(|| entry.get("boardDescription"))
            .or_else(|| entry.get("meta_description"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let sfw = entry
            .get("sfw")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| {
                !entry
                    .get("specialSettings")
                    .and_then(Value::as_array)
                    .is_some_and(|sp| sp.iter().any(|v| v.as_str() == Some("sfw")))
            });

        boards.push(Board {
            board: board_code,
            title,
            ws_board: u8::from(sfw),
            per_page: 15,
            pages: 10,
            max_filesize: 33_554_432,
            max_webm_filesize: Some(33_554_432),
            max_comment_chars: 4096,
            max_webm_duration: None,
            bump_limit: 500,
            image_limit: 500,
            cooldowns: None,
            meta_description: desc,
            spoilers: Some(1),
            custom_spoilers: None,
            is_archived: Some(1),
            board_flags: None,
            country_flags: Some(1),
            user_ids: None,
            oekaki: None,
            sjis_tags: None,
            code_tags: Some(1),
            math_tags: Some(1),
            text_only: None,
            forced_anon: None,
            webm_audio: Some(1),
            require_subject: None,
            min_image_width: None,
            min_image_height: None,
        });
    }

    Ok(BoardsResponse {
        boards,
        troll_flags: None,
    })
}

/// Parses LynxChan `/archives.js?json=1&boards={board}` for `parse_archive` compatibility.
pub(crate) fn parse_lynxchan_archive(json_str: &str) -> Result<Archive, ApiError> {
    let val: Value = serde_json::from_str(json_str)?;
    if let Some(arr) = val.as_array() {
        let ids: Vec<u64> = arr.iter().filter_map(Value::as_u64).collect();
        return Ok(Archive::new(ids));
    }
    let threads = val
        .get("data")
        .and_then(|d| d.get("threads"))
        .or_else(|| val.get("threads"))
        .and_then(Value::as_array)
        .ok_or_else(|| ApiError::InvalidFormat("Expected data.threads in LynxChan archives.js".to_string()))?;
    let ids: Vec<u64> = threads
        .iter()
        .filter_map(|t| t.get("threadId").and_then(Value::as_u64).or_else(|| t.as_u64()))
        .collect();
    Ok(Archive::new(ids))
}

/// Searches a LynxChan `/archives.js?json=1&boards={board}` payload for `target_thread_no`,
/// synthesizing an archived `Thread` when the archived summary entry is present.
pub(crate) fn find_thread_in_lynxchan_archives_js(
    json_str: &str,
    site_id: &SiteId,
    board: &str,
    target_thread_no: u64,
) -> Option<Thread> {
    let val: Value = serde_json::from_str(json_str).ok()?;
    let threads = val
        .get("data")
        .and_then(|d| d.get("threads"))
        .or_else(|| val.get("threads"))
        .and_then(Value::as_array)?;

    for entry in threads {
        let tid = entry
            .get("threadId")
            .and_then(Value::as_u64)
            .or_else(|| entry.as_u64())?;
        if tid != target_thread_no {
            continue;
        }
        let eff_b = entry
            .get("boardUri")
            .and_then(Value::as_str)
            .map(|s| s.trim().trim_matches('/').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| board.trim().trim_matches('/').to_ascii_lowercase());
        let time = entry
            .get("creation")
            .and_then(Value::as_str)
            .and_then(parse_iso8601_unix_secs)
            .unwrap_or(0);
        let sub = entry
            .get("subject")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        let com = format_lynx_comment_html(
            entry.get("markdown").and_then(Value::as_str),
            entry.get("message").and_then(Value::as_str),
            None,
            None,
        );
        let op = Post {
            no: target_thread_no,
            resto: 0,
            archived: Some(1),
            time,
            now: Some(format_unix_timestamp(time)),
            name: "Anonymous".to_string(),
            sub,
            com,
            site_id: Some(site_id.clone()),
            origin_board: Some(eff_b),
            ..Default::default()
        };
        let mut t = Thread::new(vec![op]);
        t.external_archive_synced = true;
        return Some(t);
    }
    None
}

/// Builds a `multipart/form-data` payload from `(name, value)` text fields.
pub(crate) fn build_lynxchan_multipart_fields(fields: &[(&str, &str)]) -> (String, Vec<u8>) {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(987654321);
    let boundary = format!("----scryLynxBoundary{nanos:x}");
    let mut body = Vec::with_capacity(512);
    for (name, val) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(val.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

/// Extracts the value of `cookie_name` from `Set-Cookie` header strings.
pub(crate) fn extract_cookie_value_from_set_cookies(
    set_cookies: &[String],
    cookie_name: &str,
) -> Option<String> {
    for hdr in set_cookies {
        let first_pair = hdr.split(';').next().unwrap_or("").trim();
        if let Some((k, v)) = first_pair.split_once('=')
            && k.trim().eq_ignore_ascii_case(cookie_name)
        {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Extracts a LynxChan CAPTCHA identifier from `Set-Cookie: captchaid=...` or `Location: /.global/captchas/{id}`.
pub(crate) fn extract_captcha_id_from_redirect_or_cookies(
    location: Option<&str>,
    set_cookies: &[String],
) -> String {
    if let Some(cid) = extract_cookie_value_from_set_cookies(set_cookies, "captchaid") {
        return cid;
    }
    if let Some(loc) = location {
        let clean = loc.trim().split(['?', '#']).next().unwrap_or("");
        let base = clean.rsplit('/').next().unwrap_or("");
        if !base.is_empty() {
            return base.to_string();
        }
    }
    "lynxchan_captcha".to_string()
}

fn format_lynxchan_error_data(status: &str, data: Option<&Value>) -> String {
    match data {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        Some(Value::Object(map)) if !map.is_empty() => {
            if let Some(msg) = map
                .get("reason")
                .or_else(|| map.get("message"))
                .or_else(|| map.get("error"))
                .and_then(Value::as_str)
                && !msg.trim().is_empty()
            {
                return format!("{status}: {}", msg.trim());
            }
            let parts: Vec<String> = map
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            format!("{status}: {}", parts.join(", "))
        }
        _ => format!("LynxChan error ({status})"),
    }
}

/// Parses a LynxChan `/*.js?json=1` response (`{ "status": "...", "data": ... }`).
pub(crate) fn parse_lynxchan_form_status(
    json_str: &str,
    domain: &str,
    open_url: &str,
    existing_bypass_cookie: Option<&str>,
) -> Result<Value, PostWriteError> {
    let val: Value = serde_json::from_str(json_str).map_err(|e| {
        PostWriteError::Message(format!("Invalid LynxChan JSON response: {e}"))
    })?;
    let status = val
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let data = val.get("data").cloned().unwrap_or(Value::Null);

    if status.eq_ignore_ascii_case("ok") {
        return Ok(data);
    }
    if status.eq_ignore_ascii_case("bypassable") {
        let data_str = data.as_str().unwrap_or("");
        let demands_pow = existing_bypass_cookie.is_some_and(|b| b.len() > 372)
            || data_str.to_ascii_lowercase().contains("validatebypass")
            || data_str.to_ascii_lowercase().contains("pow");
        let can_renew_via_captcha = !demands_pow;
        let message = if can_renew_via_captcha {
            format!(
                "Block bypass required on {domain}. Load and solve the bypass CAPTCHA below (or import your browser bypass cookie)."
            )
        } else {
            format!(
                "Attack-mode PoW block bypass required on {domain}. Validate bypass in your browser and import cookies."
            )
        };
        return Err(PostWriteError::BlockBypassRequired {
            can_renew_via_captcha,
            domain: domain.to_string(),
            open_url: open_url.to_string(),
            message,
        });
    }

    Err(PostWriteError::Message(format_lynxchan_error_data(
        if status.is_empty() { "error" } else { status },
        val.get("data"),
    )))
}

fn mime_for_extension(ext: &str) -> &'static str {
    match ext.trim().trim_start_matches('.').to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ogg" => "audio/ogg",
        "webm" => "video/webm",
        "mp4" => "video/mp4",
        "txt" => "text/plain",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// Builds a `multipart/form-data` body for LynxChan `POST /newThread.js?json=1` or `POST /replyThread.js?json=1`.
pub(crate) fn build_lynxchan_multipart_post_body(
    req: &PostSubmissionRequest,
    stored_captcha_id: Option<&str>,
) -> Result<(String, Vec<u8>), PostWriteError> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(123456789);
    let boundary = format!("----scryLynxPostBoundary{nanos:x}");
    let mut body = Vec::with_capacity(4096);

    let mut push_field = |name: &str, val: &str| {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(val.as_bytes());
        body.extend_from_slice(b"\r\n");
    };

    let clean_board = req.board.trim().trim_matches('/');
    push_field("boardUri", clean_board);
    if req.resto > 0 {
        push_field("threadId", &req.resto.to_string());
    }
    push_field("message", &req.comment);
    if req.resto == 0 || !req.subject.trim().is_empty() {
        push_field("subject", req.subject.trim());
    }
    if !req.name.trim().is_empty() {
        push_field("name", req.name.trim());
    }
    if !req.options.trim().is_empty() {
        push_field("email", req.options.trim());
    }
    let capped_pwd = SiteCapabilities::lynx_chan().cap_deletion_password(&req.password);
    if !capped_pwd.is_empty() {
        push_field("password", &capped_pwd);
    }
    if req.spoiler {
        push_field("spoiler", "true");
    }
    if req.sage {
        push_field("sage", "true");
    }

    let captcha_val = if req.captcha_pre_solved {
        stored_captcha_id
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                let c = req.captcha_challenge.trim();
                (!c.is_empty()).then_some(c)
            })
            .or_else(|| {
                let r = req.captcha_response.trim();
                (!r.is_empty()).then_some(r)
            })
    } else {
        let r = req.captcha_response.trim();
        (!r.is_empty()).then_some(r)
    };
    if let Some(cap) = captcha_val {
        push_field("captcha", cap);
    }

    for (idx, att) in req.effective_attachments().into_iter().enumerate() {
        match att.source {
            DraftAttachmentSource::ClipboardPng {
                filename,
                png_bytes,
            } => {
                let clean_fn = if req.randomize_filename {
                    format!("{nanos}_{idx}.png")
                } else {
                    filename.replace('"', "_")
                };
                body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
                body.extend_from_slice(
                    format!(
                        "Content-Disposition: form-data; name=\"files\"; filename=\"{clean_fn}\"\r\n"
                    )
                    .as_bytes(),
                );
                body.extend_from_slice(b"Content-Type: image/png\r\n\r\n");
                body.extend_from_slice(&png_bytes);
                body.extend_from_slice(b"\r\n");
            }
            DraftAttachmentSource::DiskFile(path) => {
                let file_bytes = std::fs::read(&path).map_err(|e| {
                    PostWriteError::Message(format!(
                        "Failed to read attachment '{}': {e}",
                        path.display()
                    ))
                })?;
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("bin")
                    .to_ascii_lowercase();
                let mime = mime_for_extension(&ext);
                let clean_fn = if req.randomize_filename {
                    format!("{nanos}_{idx}.{ext}")
                } else {
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("upload.bin")
                        .replace('"', "_")
                };
                body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
                body.extend_from_slice(
                    format!(
                        "Content-Disposition: form-data; name=\"files\"; filename=\"{clean_fn}\"\r\n"
                    )
                    .as_bytes(),
                );
                body.extend_from_slice(format!("Content-Type: {mime}\r\n\r\n").as_bytes());
                body.extend_from_slice(&file_bytes);
                body.extend_from_slice(b"\r\n");
            }
        }
    }

    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok((format!("multipart/form-data; boundary={boundary}"), body))
}

/// Parses `{ "status": "ok", "data": <threadId|postId> }` from LynxChan `newThread.js` / `replyThread.js`.
pub(crate) fn parse_lynxchan_post_response(
    board: &str,
    resto: u64,
    json_str: &str,
    set_cookies: Vec<String>,
    domain: &str,
    open_url: &str,
    existing_bypass_cookie: Option<&str>,
) -> Result<PostSubmissionOutcome, PostWriteError> {
    let data = parse_lynxchan_form_status(json_str, domain, open_url, existing_bypass_cookie)?;
    let parsed_id = data
        .as_u64()
        .or_else(|| data.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
        .or_else(|| data.get("postId").and_then(Value::as_u64))
        .or_else(|| data.get("threadId").and_then(Value::as_u64))
        .unwrap_or(0);
    let thread_no = if resto > 0 { resto } else { parsed_id };
    let post_no = if parsed_id > 0 { parsed_id } else { thread_no };
    Ok(PostSubmissionOutcome {
        board: board.trim().trim_matches('/').to_string(),
        thread_no,
        post_no,
        set_cookies,
    })
}

/// Builds the `multipart/form-data` body for LynxChan `POST /contentActions.js?json=1` post/file deletion.
pub(crate) fn build_lynxchan_delete_multipart_body(
    req: &DeletePostRequest,
    thread_no: Option<u64>,
) -> (String, Vec<u8>) {
    let b = req.board.trim().trim_matches('/');
    let capped_pwd = SiteCapabilities::lynx_chan().cap_deletion_password(&req.password);
    let target_key = match thread_no.filter(|&t| t > 0 && t != req.post_no) {
        Some(t) => format!("{b}-{t}-{}", req.post_no),
        None => format!("{b}-{}", req.post_no),
    };
    let mut pairs: Vec<(&str, &str)> = vec![("action", "delete"), ("password", &capped_pwd)];
    if req.image_only {
        pairs.push(("deleteUploads", "true"));
    }
    pairs.push((&target_key, "true"));
    build_lynxchan_multipart_fields(&pairs)
}
