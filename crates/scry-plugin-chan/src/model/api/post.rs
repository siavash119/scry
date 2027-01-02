use crate::model::api::endpoint::{ChanSite, SiteId};
use serde::{Deserialize, Serialize};

/// Non-sentinel high bit tag encoding FoolFuuka `ArchiveSubpost` (`subnum > 0`) stream item keys
/// strictly below `scry_core::VIRTUAL_STREAM_SENTINEL_START`.
pub const ARCHIVE_SUBPOST_KEY_TAG: u64 = 1_u64 << 62;

/// Non-sentinel high bit tag encoding cross-thread / cross-board inline quote child keys
/// strictly below [`ARCHIVE_SUBPOST_KEY_TAG`] and `scry_core::VIRTUAL_STREAM_SENTINEL_START`.
pub const CROSS_THREAD_KEY_TAG: u64 = 1_u64 << 61;

/// Returns `true` when `key` is a synthetic cross-thread inline child key minted by
/// [`encode_cross_thread_child_key`].
pub fn is_cross_thread_child_key(key: u64) -> bool {
    (key & CROSS_THREAD_KEY_TAG) != 0
        && (key & ARCHIVE_SUBPOST_KEY_TAG) == 0
        && key < (1_u64 << 63)
}

pub(crate) const FNV1A_64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A_64_PRIME: u64 = 0x0100_0000_01b3;

pub(crate) fn fnv1a_64_step(mut state: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        state ^= u64::from(b);
        state = state.wrapping_mul(FNV1A_64_PRIME);
    }
    state
}

pub(crate) fn fnv1a_64(bytes: &[u8]) -> u64 {
    fnv1a_64_step(FNV1A_64_OFFSET_BASIS, bytes)
}

/// Encodes `(board_code, post_key)` into a deterministic, collision-free `u64` inline child key
/// strictly below [`ARCHIVE_SUBPOST_KEY_TAG`] and `scry_core::VIRTUAL_STREAM_SENTINEL_START`.
pub fn encode_cross_thread_child_key(board_code: &str, post_key: u64) -> u64 {
    let board = board_code.trim().trim_matches('/').to_ascii_lowercase();
    let (raw_no, subnum) = decode_archive_subpost_key(post_key).unwrap_or((post_key, 0));
    if !board.is_empty() && board.len() <= 5 && subnum == 0 && raw_no < (1_u64 << 33) {
        let mut board_packed = 0_u64;
        let mut ok = true;
        for b in board.bytes() {
            let digit = match b {
                b'a'..=b'z' => u64::from(b - b'a' + 1),
                b'0'..=b'9' => u64::from(b - b'0' + 27),
                _ => {
                    ok = false;
                    break;
                }
            };
            board_packed = board_packed * 37 + digit;
        }
        if ok && board_packed < (1_u64 << 27) {
            return CROSS_THREAD_KEY_TAG | (board_packed << 33) | raw_no;
        }
    }

    let h = fnv1a_64(board.as_bytes());
    let h = fnv1a_64_step(h, &[0xFF]);
    let h = fnv1a_64_step(h, &raw_no.to_le_bytes());
    let h = fnv1a_64_step(h, &subnum.to_le_bytes());
    CROSS_THREAD_KEY_TAG | (1_u64 << 60) | (h & ((1_u64 << 60) - 1))
}

/// Encodes `(no, subnum)` into a deterministic, collision-free `u64` stream key strictly below
/// `scry_core::VIRTUAL_STREAM_SENTINEL_START`. Standard posts (`subnum == 0`) keep `no`.
pub fn encode_archive_subpost_key(no: u64, subnum: u64) -> u64 {
    let max_valid = scry_core::VIRTUAL_STREAM_SENTINEL_START - 1;
    if subnum == 0 {
        return no.min(max_valid);
    }
    let packed = ARCHIVE_SUBPOST_KEY_TAG | ((no & 0x3FFF_FFFF_FFFF) << 16) | subnum.min(0xFFFF);
    packed.min(max_valid)
}

/// Decodes a synthetic `ArchiveSubpost` stream key back into `(no, subnum)` if tagged.
pub fn decode_archive_subpost_key(key: u64) -> Option<(u64, u64)> {
    if (key & ARCHIVE_SUBPOST_KEY_TAG) != 0 && key < (1_u64 << 63) {
        let no = (key >> 16) & 0x3FFF_FFFF_FFFF;
        let subnum = key & 0xFFFF;
        (subnum > 0).then_some((no, subnum))
    } else {
        None
    }
}

/// Formats a post or `ArchiveSubpost` stream key for display (`"12345"` or `"12345,1"`).
pub fn format_post_key_display(key: u64) -> String {
    match decode_archive_subpost_key(key) {
        Some((no, sub)) => format!("{no},{sub}"),
        None => key.to_string(),
    }
}

fn is_zero_u64(v: &u64) -> bool {
    *v == 0
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Self-describing media lookup handle replacing multi-variant `MediaQuery` on `ChanRepository::peek_media`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum MediaRef {
    #[default]
    Empty,
    ThreadThumbnail {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<SiteId>,
        board: String,
        thread_no: u64,
        post_time: u64,
        thumb_stem: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fallback_orig_filename: Option<String>,
    },
    ThreadOriginal {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<SiteId>,
        board: String,
        thread_no: u64,
        post_time: u64,
        filename: String,
    },
    BoardThumbnail {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<SiteId>,
        board: String,
        post_time: u64,
        thumb_stem: String,
    },
    BoardOriginal {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<SiteId>,
        board: String,
        op_time: u64,
        filename: String,
    },
    CatalogThumbnail {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<SiteId>,
        board: String,
        thread_no: u64,
        post_time: u64,
        thumb_stem: String,
    },
    Flag {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<SiteId>,
        flag_id: String,
    },
}

impl MediaRef {
    pub const fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }

    pub fn site(&self) -> Option<&SiteId> {
        match self {
            Self::Empty => None,
            Self::ThreadThumbnail { site, .. }
            | Self::ThreadOriginal { site, .. }
            | Self::BoardThumbnail { site, .. }
            | Self::BoardOriginal { site, .. }
            | Self::CatalogThumbnail { site, .. }
            | Self::Flag { site, .. } => site.as_ref(),
        }
    }

    pub fn flag(site: Option<SiteId>, code_or_path: &str) -> Self {
        let slug = sanitize_flag_id(code_or_path);
        if slug.is_empty() {
            Self::Empty
        } else {
            Self::Flag {
                site,
                flag_id: slug,
            }
        }
    }
}

/// Sanitizes a country code (`"US"`) or LynxChan relative flag path (`"/.static/flags/us.png"`,
/// `"/{board}/flags/custom"`) into a filesystem-safe stem without extension.
pub fn sanitize_flag_id(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    let without_static = trimmed
        .strip_prefix(".static/flags/")
        .unwrap_or(trimmed);
    let without_ext = without_static
        .strip_suffix(".png")
        .or_else(|| without_static.strip_suffix(".gif"))
        .or_else(|| without_static.strip_suffix(".jpg"))
        .or_else(|| without_static.strip_suffix(".webp"))
        .unwrap_or(without_static);
    let mut out = String::with_capacity(without_ext.len());
    for ch in without_ext.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch.to_ascii_lowercase());
        } else if ch == '/' && !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

pub(crate) fn sanitize_media_stem_component(raw: &str, fallback: &str) -> String {
    let sanitize_once = |s: &str| -> String {
        let mut out = String::with_capacity(s.len());
        for ch in s.chars() {
            if matches!(
                ch,
                '/' | '\\' | '\0' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
            ) || ch.is_control()
            {
                out.push('_');
            } else {
                out.push(ch);
            }
        }
        while out.contains("..") {
            out = out.replace("..", "_");
        }
        out
    };
    let cleaned = sanitize_once(raw);
    let trimmed = cleaned.trim().trim_matches('.').trim_matches('_').trim_matches('.');
    let chosen = if trimmed.is_empty() || !trimmed.chars().any(char::is_alphanumeric) {
        sanitize_once(fallback)
    } else {
        trimmed.to_string()
    };
    let capped: String = chosen.chars().take(160).collect();
    let final_stem = capped.trim().trim_matches('.');
    if final_stem.is_empty() || final_stem == "." || final_stem == ".." {
        "media".to_string()
    } else {
        final_stem.to_string()
    }
}

pub(crate) fn normalize_dot_ext(ext: &str) -> String {
    let trimmed = ext.trim();
    if trimmed.is_empty() {
        return ".jpg".to_string();
    }
    let bare = trimmed.strip_prefix('.').unwrap_or(trimmed);
    if (1..=10).contains(&bare.len()) && bare.chars().all(|c| c.is_ascii_alphanumeric()) {
        format!(".{}", bare.to_ascii_lowercase())
    } else {
        ".bin".to_string()
    }
}

fn hash_file_id_to_u64(file_id: &str) -> u64 {
    if let Ok(parsed) = file_id.parse::<u64>() {
        return parsed;
    }
    let h = fnv1a_64(file_id.as_bytes());
    (h & 0x001F_FFFF_FFFF_FFFF).max(1)
}

/// Normalized per-file attachment (`0..N` on [`Post`]) unifying 4chan `{tim}{ext}` single-file
/// posts and LynxChan SHA-256 `files: File[]` multi-attachment posts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostAttachment {
    pub index: usize,
    pub file_id: String,
    pub filename: String,
    pub ext: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    pub fsize: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tn_w: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tn_h: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub md5: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub spoiler: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_thumb_url: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_archive_url: bool,
    #[serde(default)]
    pub thumb: MediaRef,
    #[serde(default)]
    pub original: MediaRef,
}

/// Input descriptor for [`PostAttachment::from_lynxchan_sha256`].
#[derive(Debug, Clone)]
pub struct LynxChanAttachmentSpec<'a> {
    pub site_id: &'a SiteId,
    pub board: &'a str,
    pub thread_no: u64,
    pub post_time: u64,
    pub index: usize,
    pub sha256: &'a str,
    pub filename: &'a str,
    pub ext: &'a str,
    pub mime: Option<String>,
    pub fsize: u64,
    pub w: Option<u32>,
    pub h: Option<u32>,
    pub tn_w: Option<u32>,
    pub tn_h: Option<u32>,
    pub spoiler: bool,
    pub remote_url: String,
    pub remote_thumb_url: String,
}

impl PostAttachment {
    pub fn from_lynxchan_sha256(spec: LynxChanAttachmentSpec<'_>) -> Self {
        let clean_board = spec.board.trim_matches('/').to_lowercase();
        let dot_ext = normalize_dot_ext(spec.ext);
        let safe_id = sanitize_media_stem_component(spec.sha256, "media");
        let orig_fname = format!("{safe_id}{dot_ext}");
        let thumb_stem = format!("t_{safe_id}");
        let fallback_orig = matches!(
            dot_ext.as_str(),
            ".jpg" | ".jpeg" | ".png" | ".gif" | ".webp" | ".bmp"
        )
        .then(|| orig_fname.clone());
        Self {
            index: spec.index,
            file_id: safe_id.clone(),
            filename: spec.filename.to_string(),
            ext: dot_ext,
            mime: spec.mime,
            fsize: spec.fsize,
            w: spec.w,
            h: spec.h,
            tn_w: spec.tn_w,
            tn_h: spec.tn_h,
            md5: None,
            sha256: Some(safe_id),
            spoiler: spec.spoiler,
            remote_url: Some(spec.remote_url),
            remote_thumb_url: Some(spec.remote_thumb_url),
            is_archive_url: false,
            thumb: MediaRef::ThreadThumbnail {
                site: Some(spec.site_id.clone()),
                board: clean_board.clone(),
                thread_no: spec.thread_no,
                post_time: spec.post_time,
                thumb_stem,
                fallback_orig_filename: fallback_orig,
            },
            original: MediaRef::ThreadOriginal {
                site: Some(spec.site_id.clone()),
                board: clean_board,
                thread_no: spec.thread_no,
                post_time: spec.post_time,
                filename: orig_fname,
            },
        }
    }

    pub fn original_filename(&self) -> String {
        let safe_id = sanitize_media_stem_component(&self.file_id, "media");
        format!("{safe_id}{}", normalize_dot_ext(&self.ext))
    }

    pub fn thumb_stem(&self) -> String {
        let safe_id = sanitize_media_stem_component(&self.file_id, "media");
        if self.sha256.is_some() {
            format!("t_{safe_id}")
        } else {
            format!("{safe_id}s")
        }
    }

    pub fn is_video(&self) -> bool {
        matches!(
            self.ext.to_ascii_lowercase().as_str(),
            ".webm" | ".mp4"
        )
    }

    pub fn is_audio(&self) -> bool {
        matches!(
            self.ext.to_ascii_lowercase().as_str(),
            ".ogg" | ".mp3" | ".flac" | ".wav"
        )
    }

    pub fn is_raster_fallback_thumb(&self) -> bool {
        matches!(
            self.ext.to_ascii_lowercase().as_str(),
            ".jpg" | ".jpeg" | ".png" | ".gif" | ".webp" | ".bmp"
        )
    }

    pub fn thread_thumb_ref(
        &self,
        site: Option<SiteId>,
        board: &str,
        thread_no: u64,
        post_time: u64,
    ) -> MediaRef {
        MediaRef::ThreadThumbnail {
            site,
            board: board.trim_matches('/').to_lowercase(),
            thread_no,
            post_time,
            thumb_stem: self.thumb_stem(),
            fallback_orig_filename: self
                .is_raster_fallback_thumb()
                .then(|| self.original_filename()),
        }
    }

    pub fn thread_original_ref(
        &self,
        site: Option<SiteId>,
        board: &str,
        thread_no: u64,
        post_time: u64,
    ) -> MediaRef {
        MediaRef::ThreadOriginal {
            site,
            board: board.trim_matches('/').to_lowercase(),
            thread_no,
            post_time,
            filename: self.original_filename(),
        }
    }

    pub fn board_thumb_ref(
        &self,
        site: Option<SiteId>,
        board: &str,
        post_time: u64,
    ) -> MediaRef {
        MediaRef::BoardThumbnail {
            site,
            board: board.trim_matches('/').to_lowercase(),
            post_time,
            thumb_stem: self.thumb_stem(),
        }
    }

    pub fn board_original_ref(
        &self,
        site: Option<SiteId>,
        board: &str,
        op_time: u64,
    ) -> MediaRef {
        MediaRef::BoardOriginal {
            site,
            board: board.trim_matches('/').to_lowercase(),
            op_time,
            filename: self.original_filename(),
        }
    }

    pub fn stamp_context(
        &mut self,
        site: Option<SiteId>,
        board: &str,
        thread_no: u64,
        post_time: u64,
    ) {
        self.thumb = self.thread_thumb_ref(site.clone(), board, thread_no, post_time);
        self.original = self.thread_original_ref(site, board, thread_no, post_time);
    }

    pub fn resolved_original_url(&self, site: &ChanSite, board: &str) -> String {
        if let Some(ref u) = self.remote_url
            && !u.is_empty()
        {
            let resolved = if self.is_archive_url {
                site.resolve_external_archive_media_url(u)
            } else {
                site.resolve_media_or_static_url(u)
            };
            if let Some(resolved) = resolved {
                return resolved;
            }
        }
        if let Ok(tim) = self.file_id.parse::<u64>() {
            site.image_url(board, tim, &self.ext)
        } else {
            site.media_filename_url(board, &self.original_filename())
        }
    }

    pub fn resolved_thumb_url(
        &self,
        site: &ChanSite,
        board: &str,
        custom_spoiler: Option<u8>,
    ) -> String {
        if let Some(ref u) = self.remote_thumb_url
            && !u.is_empty()
        {
            let resolved = if self.is_archive_url {
                site.resolve_external_archive_media_url(u)
            } else {
                site.resolve_media_or_static_url(u)
            };
            if let Some(resolved) = resolved {
                return resolved;
            }
        }
        if self.spoiler {
            return site.spoiler_url(custom_spoiler);
        }
        if let Ok(tim) = self.file_id.parse::<u64>() {
            site.thumbnail_url(board, tim)
        } else {
            site.media_filename_url(board, &format!("{}.jpg", self.thumb_stem()))
        }
    }
}

/// Preserved `(board_code, thread_no, post_no)` target extracted from an HTML `<a href="…">`
/// quote anchor before HTML tag stripping.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct QuoteLinkTarget {
    pub board_code: String,
    pub thread_no: u64,
    pub post_no: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct Post {
    pub no: u64,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub subnum: u64,
    #[serde(default)]
    pub resto: u64,
    #[serde(default)]
    pub sticky: Option<u8>,
    #[serde(default)]
    pub closed: Option<u8>,
    #[serde(default)]
    pub now: Option<String>,
    pub time: u64,
    #[serde(default = "default_name")]
    pub name: String,
    #[serde(default)]
    pub trip: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub capcode: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub country_name: Option<String>,
    #[serde(default)]
    pub sub: Option<String>,
    #[serde(default)]
    pub com: Option<String>,
    #[serde(default)]
    pub tim: Option<u64>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub ext: Option<String>,
    #[serde(default)]
    pub fsize: Option<u64>,
    #[serde(default)]
    pub md5: Option<String>,
    #[serde(default)]
    pub w: Option<u32>,
    #[serde(default)]
    pub h: Option<u32>,
    #[serde(default)]
    pub tn_w: Option<u32>,
    #[serde(default)]
    pub tn_h: Option<u32>,
    #[serde(default)]
    pub filedeleted: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted: Option<u8>,
    #[serde(default)]
    pub spoiler: Option<u8>,
    #[serde(default)]
    pub custom_spoiler: Option<u8>,
    #[serde(default)]
    pub omitted_posts: Option<u32>,
    #[serde(default)]
    pub omitted_images: Option<u32>,
    #[serde(default)]
    pub replies: Option<u32>,
    #[serde(default)]
    pub images: Option<u32>,
    #[serde(default)]
    pub bumplimit: Option<u8>,
    #[serde(default)]
    pub imagelimit: Option<u8>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub semantic_url: Option<String>,
    #[serde(default)]
    pub since4pass: Option<u32>,
    #[serde(default)]
    pub unique_ips: Option<u32>,
    #[serde(default)]
    pub archived: Option<u8>,
    #[serde(default)]
    pub archived_on: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_thumb_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_media_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_source_domain: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub archive_media_unavailable: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quote_targets: Vec<QuoteLinkTarget>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<PostAttachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_id: Option<SiteId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_board: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flag_url_override: Option<String>,
    /// Hydrated `ExtraFlag` regional chain (e.g., `["California", "Los Angeles"]`) populated from
    /// `api.flagtism.com` or `archive.db`; never serialized into 4chan wire `thread.json`.
    #[serde(skip)]
    pub extra_flag_regions: Vec<String>,
}

#[derive(Deserialize)]
struct PostWire {
    no: u64,
    #[serde(default)]
    subnum: u64,
    #[serde(default)]
    resto: u64,
    #[serde(default)]
    sticky: Option<u8>,
    #[serde(default)]
    closed: Option<u8>,
    #[serde(default)]
    now: Option<String>,
    time: u64,
    #[serde(default = "default_name")]
    name: String,
    #[serde(default)]
    trip: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    capcode: Option<String>,
    #[serde(default)]
    country: Option<String>,
    #[serde(default)]
    country_name: Option<String>,
    #[serde(default)]
    sub: Option<String>,
    #[serde(default)]
    com: Option<String>,
    #[serde(default)]
    tim: Option<u64>,
    #[serde(default)]
    filename: Option<String>,
    #[serde(default)]
    ext: Option<String>,
    #[serde(default)]
    fsize: Option<u64>,
    #[serde(default)]
    md5: Option<String>,
    #[serde(default)]
    w: Option<u32>,
    #[serde(default)]
    h: Option<u32>,
    #[serde(default)]
    tn_w: Option<u32>,
    #[serde(default)]
    tn_h: Option<u32>,
    #[serde(default)]
    filedeleted: Option<u8>,
    #[serde(default, deserialize_with = "deserialize_optional_u8_or_bool")]
    deleted: Option<u8>,
    #[serde(default)]
    spoiler: Option<u8>,
    #[serde(default)]
    custom_spoiler: Option<u8>,
    #[serde(default)]
    omitted_posts: Option<u32>,
    #[serde(default)]
    omitted_images: Option<u32>,
    #[serde(default)]
    replies: Option<u32>,
    #[serde(default)]
    images: Option<u32>,
    #[serde(default)]
    bumplimit: Option<u8>,
    #[serde(default)]
    imagelimit: Option<u8>,
    #[serde(default)]
    tag: Option<String>,
    #[serde(default)]
    semantic_url: Option<String>,
    #[serde(default)]
    since4pass: Option<u32>,
    #[serde(default)]
    unique_ips: Option<u32>,
    #[serde(default)]
    archived: Option<u8>,
    #[serde(default)]
    archived_on: Option<u64>,
    #[serde(default)]
    archive_thumb_url: Option<String>,
    #[serde(default)]
    archive_media_url: Option<String>,
    #[serde(default)]
    archive_source_domain: Option<String>,
    #[serde(default)]
    archive_media_unavailable: bool,
    #[serde(default)]
    quote_targets: Vec<QuoteLinkTarget>,
    #[serde(default)]
    attachments: Vec<PostAttachment>,
    #[serde(default)]
    site_id: Option<SiteId>,
    #[serde(default)]
    origin_board: Option<String>,
    #[serde(default)]
    flag_url_override: Option<String>,
}

impl<'de> Deserialize<'de> for Post {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let mut wire = PostWire::deserialize(deserializer)?;
        if wire.quote_targets.is_empty()
            && let Some(ref com) = wire.com
        {
            wire.quote_targets = extract_html_quote_targets(com);
        }
        let mut post = Post {
            no: wire.no,
            subnum: wire.subnum,
            resto: wire.resto,
            sticky: wire.sticky,
            closed: wire.closed,
            now: wire.now,
            time: wire.time,
            name: wire.name,
            trip: wire.trip,
            id: wire.id,
            capcode: wire.capcode,
            country: wire.country,
            country_name: wire.country_name,
            sub: wire.sub,
            com: wire.com,
            tim: wire.tim,
            filename: wire.filename,
            ext: wire.ext,
            fsize: wire.fsize,
            md5: wire.md5,
            w: wire.w,
            h: wire.h,
            tn_w: wire.tn_w,
            tn_h: wire.tn_h,
            filedeleted: wire.filedeleted,
            deleted: wire.deleted,
            spoiler: wire.spoiler,
            custom_spoiler: wire.custom_spoiler,
            omitted_posts: wire.omitted_posts,
            omitted_images: wire.omitted_images,
            replies: wire.replies,
            images: wire.images,
            bumplimit: wire.bumplimit,
            imagelimit: wire.imagelimit,
            tag: wire.tag,
            semantic_url: wire.semantic_url,
            since4pass: wire.since4pass,
            unique_ips: wire.unique_ips,
            archived: wire.archived,
            archived_on: wire.archived_on,
            archive_thumb_url: wire.archive_thumb_url,
            archive_media_url: wire.archive_media_url,
            archive_source_domain: wire.archive_source_domain,
            archive_media_unavailable: wire.archive_media_unavailable,
            quote_targets: wire.quote_targets,
            attachments: wire.attachments,
            site_id: wire.site_id,
            origin_board: wire.origin_board,
            flag_url_override: wire.flag_url_override,
            extra_flag_regions: Vec::new(),
        };
        if !post.attachments.is_empty() && post.ext.is_none() {
            post.sync_legacy_fields_from_primary_attachment();
        }
        Ok(post)
    }
}

fn default_name() -> String {
    "Anonymous".to_string()
}

fn deserialize_optional_u8_or_bool<'de, D>(deserializer: D) -> Result<Option<u8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::{self, Visitor};
    use std::fmt;

    struct OptU8OrBoolVisitor;

    impl<'de> Visitor<'de> for OptU8OrBoolVisitor {
        type Value = Option<u8>;

        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            formatter.write_str("an integer 0/1, a boolean, or null")
        }

        fn visit_none<E>(self) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(None)
        }

        fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
        where
            D: serde::Deserializer<'de>,
        {
            deserializer.deserialize_any(self)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(None)
        }

        fn visit_bool<E>(self, v: bool) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(if v { Some(1) } else { Some(0) })
        }

        fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(Some(v as u8))
        }

        fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(Some(v as u8))
        }
    }

    deserializer.deserialize_option(OptU8OrBoolVisitor)
}

impl Post {
    /// Returns a suitable auto-generated title for a tab representing this post (typically an OP post):
    /// - If subject is present and non-empty, returns the clean single-line subject.
    /// - If no subject, returns the full clean single-line post comment body (untruncated so UI overflow ellipsis handles clipping).
    /// - If neither subject nor comment is present, falls back to `"#<no>"`.
    pub fn tab_title(&self) -> String {
        if let Some(sub) = self.clean_sub() {
            let single_line = sub.replace("\r\n", " ").replace(['\n', '\r'], " ");
            let trimmed = single_line.split_whitespace().collect::<Vec<_>>().join(" ");
            if !trimmed.is_empty() {
                return trimmed;
            }
        }

        if let Some(com) = self.clean_com() {
            let single_line = com.replace("\r\n", " ").replace(['\n', '\r'], " ");
            let trimmed = single_line.split_whitespace().collect::<Vec<_>>().join(" ");
            if !trimmed.is_empty() {
                return trimmed;
            }
        }

        format!("#{}", self.no)
    }

    /// Returns the decoded subject with all HTML entities resolved (e.g. &#039; -> ').
    pub fn clean_sub(&self) -> Option<String> {
        self.sub.as_ref().map(|s| decode_html_entities(s))
    }

    /// Returns the decoded comment with all HTML entities resolved.
    pub fn clean_com(&self) -> Option<String> {
        self.com.as_ref().map(|c| clean_html_comment(c))
    }

    /// Extracts all unique quote targets referenced in this post's comment.
    pub fn extract_quote_targets(&self) -> Vec<QuoteTarget> {
        let mut targets = Vec::new();
        if let Some(clean) = self.clean_com() {
            for line in clean.lines() {
                for span in tokenize_comment_spans(line) {
                    if let CommentToken::Quote { target, .. } = span.token
                        && !targets.contains(&target)
                    {
                        targets.push(target);
                    }
                }
            }
        }
        targets
    }

    /// Returns preserved `<a href="…">` quote link targets, falling back to scanning `self.com`
    /// when `self.quote_targets` was left empty (e.g. struct-literal construction).
    pub fn effective_quote_link_targets(&self) -> std::borrow::Cow<'_, [QuoteLinkTarget]> {
        if !self.quote_targets.is_empty() {
            return std::borrow::Cow::Borrowed(&self.quote_targets);
        }
        match self.com.as_deref() {
            Some(raw) if raw.contains("<a") || raw.contains("<A") => {
                std::borrow::Cow::Owned(extract_html_quote_targets(raw))
            }
            _ => std::borrow::Cow::Borrowed(&[]),
        }
    }

    /// Resolves a raw [`QuoteTarget`] against this post's preserved `<a href="…">` targets and
    /// `(current_board, current_thread_no)` context.
    pub fn resolve_quote_target(
        &self,
        current_board: &str,
        current_thread_no: u64,
        thread_has_local_post: impl Fn(u64) -> bool,
        raw_target: &QuoteTarget,
    ) -> ResolvedQuote {
        let clean_cur_board = current_board.trim().trim_matches('/').to_ascii_lowercase();
        let links = self.effective_quote_link_targets();

        match raw_target {
            QuoteTarget::Url(url) => ResolvedQuote::Url(url.clone()),
            QuoteTarget::CrossBoard(b) => {
                ResolvedQuote::CrossBoard(b.trim().trim_matches('/').to_ascii_lowercase())
            }
            QuoteTarget::Local(post_key) => {
                let raw_no = decode_archive_subpost_key(*post_key)
                    .map(|(n, _)| n)
                    .unwrap_or(*post_key);

                if let Some(link) = links.iter().find(|l| {
                    l.post_no == raw_no
                        && (l.board_code.is_empty()
                            || l.board_code.eq_ignore_ascii_case(&clean_cur_board))
                }) {
                    if link.thread_no > 0 && link.thread_no != current_thread_no {
                        let b = if link.board_code.is_empty() {
                            clean_cur_board
                        } else {
                            link.board_code.clone()
                        };
                        return ResolvedQuote::CrossThread {
                            board_code: b,
                            thread_no: Some(link.thread_no),
                            post_key: *post_key,
                        };
                    }
                    if thread_has_local_post(*post_key) {
                        return ResolvedQuote::Local(*post_key);
                    }
                }

                if thread_has_local_post(*post_key) {
                    ResolvedQuote::Local(*post_key)
                } else {
                    ResolvedQuote::CrossThread {
                        board_code: clean_cur_board,
                        thread_no: None,
                        post_key: *post_key,
                    }
                }
            }
            QuoteTarget::CrossThread {
                board_code,
                thread_no,
                post_no,
            } => {
                let clean_b = board_code.trim().trim_matches('/').to_ascii_lowercase();
                if let Some(p_no) = post_no {
                    if *thread_no == current_thread_no
                        && clean_b == clean_cur_board
                        && thread_has_local_post(*p_no)
                    {
                        return ResolvedQuote::Local(*p_no);
                    }
                    return ResolvedQuote::CrossThread {
                        board_code: clean_b,
                        thread_no: (*thread_no > 0).then_some(*thread_no),
                        post_key: *p_no,
                    };
                }

                // Bare `>>>/board/<target_post_no>` where `post_no` was None
                let target_post_no = *thread_no;
                if let Some(link) = links
                    .iter()
                    .find(|l| l.board_code.eq_ignore_ascii_case(&clean_b) && l.post_no == target_post_no)
                {
                    if link.thread_no == current_thread_no
                        && clean_b == clean_cur_board
                        && thread_has_local_post(target_post_no)
                    {
                        return ResolvedQuote::Local(target_post_no);
                    }
                    return ResolvedQuote::CrossThread {
                        board_code: clean_b,
                        thread_no: (link.thread_no > 0).then_some(link.thread_no),
                        post_key: target_post_no,
                    };
                }

                if clean_b == clean_cur_board && thread_has_local_post(target_post_no) {
                    return ResolvedQuote::Local(target_post_no);
                }

                ResolvedQuote::CrossThread {
                    board_code: clean_b,
                    thread_no: None,
                    post_key: target_post_no,
                }
            }
        }
    }

    /// Extracts all unique [`ResolvedQuote`] references from this post's comment in display order.
    pub fn extract_resolved_quotes(
        &self,
        current_board: &str,
        current_thread_no: u64,
        thread_has_local_post: impl Fn(u64) -> bool,
    ) -> Vec<ResolvedQuote> {
        let mut out = Vec::new();
        if let Some(clean) = self.clean_com() {
            for line in clean.lines() {
                for span in tokenize_comment_spans(line) {
                    if let CommentToken::Quote { target, .. } = span.token {
                        let resolved = self.resolve_quote_target(
                            current_board,
                            current_thread_no,
                            &thread_has_local_post,
                            &target,
                        );
                        if !out.contains(&resolved) {
                            out.push(resolved);
                        }
                    }
                }
            }
        }
        out
    }

    /// Returns the decoded poster name with all HTML entities resolved.
    /// Returns the trimmed non-empty board-assigned `PosterId`, if present.
    pub fn normalized_poster_id(&self) -> Option<&str> {
        self.id.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }

    pub fn clean_name(&self) -> String {
        decode_html_entities(&self.name)
    }

    /// Returns the decoded filename with all HTML entities resolved.
    pub fn clean_filename(&self) -> Option<String> {
        self.filename.as_ref().map(|f| decode_html_entities(f))
    }

    /// True if post is the Original Post (resto == 0 and not an archive sub-post).
    pub fn is_op(&self) -> bool {
        self.resto == 0 && self.subnum == 0
    }

    /// Returns the OP post number for this post's thread (`self.no` when `self.resto == 0`,
    /// otherwise `self.resto`).
    pub fn op_no(&self) -> u64 {
        if self.resto == 0 {
            self.no
        } else {
            self.resto
        }
    }

    /// True if this post is a FoolFuuka `ArchiveSubpost` (`subnum > 0`).
    pub fn is_archive_subpost(&self) -> bool {
        self.subnum > 0
    }

    /// Collision-free `u64` stream key (`no` for regular posts; synthetic key `< VIRTUAL_STREAM_SENTINEL_START` for `ArchiveSubpost`s).
    pub fn stream_key(&self) -> u64 {
        encode_archive_subpost_key(self.no, self.subnum)
    }

    /// Formatted post number (`"12345"` or `"12345,1"` for `ArchiveSubpost`s).
    pub fn display_no(&self) -> String {
        if self.subnum > 0 {
            format!("{},{}", self.no, self.subnum)
        } else {
            self.no.to_string()
        }
    }

    /// True if post is sticky.
    pub fn is_sticky(&self) -> bool {
        self.sticky.unwrap_or(0) == 1
    }

    /// True if thread is closed.
    pub fn is_closed(&self) -> bool {
        self.closed.unwrap_or(0) == 1
    }

    /// True if post has been deleted from the remote board but preserved in the local archive.
    pub fn is_deleted(&self) -> bool {
        self.deleted.map(|d| d != 0).unwrap_or(false)
    }

    /// True if this attachment's uploaded filename contains a `[sound=...]` Soundpost tag.
    pub fn has_soundpost_tag(&self) -> bool {
        self.filename
            .as_deref()
            .is_some_and(crate::model::soundpost::filename_has_soundpost_tag)
    }

    /// True if post contains at least one uploaded attachment/file.
    pub fn has_file(&self) -> bool {
        (!self.attachments.is_empty() || (self.tim.is_some() && self.ext.is_some()))
            && self.filedeleted.unwrap_or(0) == 0
    }

    /// Mirrors `attachments[0]` metadata onto legacy single-file `Post` fields so views and
    /// helpers inspecting `tim`/`ext`/`filename`/`fsize`/`w`/`h`/`tn_w`/`tn_h`/`spoiler` work
    /// transparently for LynxChan multi-attachment posts.
    pub fn sync_legacy_fields_from_primary_attachment(&mut self) {
        let Some(first) = self.attachments.first() else {
            return;
        };
        if self.tim.is_none() {
            self.tim = Some(hash_file_id_to_u64(&first.file_id));
        }
        if self.filename.is_none() && !first.filename.is_empty() {
            self.filename = Some(first.filename.clone());
        }
        if self.ext.is_none() && !first.ext.is_empty() {
            self.ext = Some(first.ext.clone());
        }
        if self.fsize.is_none() && first.fsize > 0 {
            self.fsize = Some(first.fsize);
        }
        if self.w.is_none() {
            self.w = first.w;
        }
        if self.h.is_none() {
            self.h = first.h;
        }
        if self.tn_w.is_none() {
            self.tn_w = first.tn_w;
        }
        if self.tn_h.is_none() {
            self.tn_h = first.tn_h;
        }
        if self.md5.is_none() {
            self.md5 = first.md5.clone();
        }
        if self.spoiler.is_none() && first.spoiler {
            self.spoiler = Some(1);
        }
    }

    /// Returns all normalized [`PostAttachment`]s (`0..N`) on this post, synthesizing a single
    /// [`PostAttachment`] when `self.attachments` was left empty on a 4chan/struct-literal post.
    pub fn effective_attachments(&self) -> std::borrow::Cow<'_, [PostAttachment]> {
        if self.filedeleted.unwrap_or(0) != 0 {
            return std::borrow::Cow::Borrowed(&[]);
        }
        if !self.attachments.is_empty() {
            return std::borrow::Cow::Borrowed(&self.attachments);
        }
        let (Some(tim), Some(ext)) = (self.tim, self.ext.as_deref()) else {
            return std::borrow::Cow::Borrowed(&[]);
        };
        let dot_ext = normalize_dot_ext(ext);
        let thread_no = if self.resto == 0 { self.no } else { self.resto };
        let board = self.origin_board.as_deref().unwrap_or("");
        let mut att = PostAttachment {
            index: 0,
            file_id: tim.to_string(),
            filename: self
                .clean_filename()
                .or_else(|| self.filename.clone())
                .unwrap_or_default(),
            ext: dot_ext,
            mime: None,
            fsize: self.fsize.unwrap_or(0),
            w: self.w,
            h: self.h,
            tn_w: self.tn_w,
            tn_h: self.tn_h,
            md5: self.md5.clone(),
            sha256: None,
            spoiler: self.is_spoiler(),
            remote_url: self.archive_media_url.clone(),
            remote_thumb_url: self.archive_thumb_url.clone(),
            is_archive_url: self.archive_media_url.is_some()
                || self.archive_thumb_url.is_some()
                || self.archive_source_domain.is_some(),
            thumb: MediaRef::Empty,
            original: MediaRef::Empty,
        };
        if !board.is_empty() && thread_no > 0 {
            att.stamp_context(self.site_id.clone(), board, thread_no, self.time);
        }
        std::borrow::Cow::Owned(vec![att])
    }

    /// Number of active [`PostAttachment`]s (`0..N`) attached to this post.
    pub fn attachment_count(&self) -> usize {
        if self.filedeleted.unwrap_or(0) != 0 {
            return 0;
        }
        if !self.attachments.is_empty() {
            self.attachments.len()
        } else if self.tim.is_some() && self.ext.is_some() {
            1
        } else {
            0
        }
    }

    /// True if the `attachment_idx`-th attachment's filename contains a `[sound=...]` Soundpost tag.
    pub fn attachment_has_soundpost_tag(&self, attachment_idx: usize) -> bool {
        self.attachment_at(attachment_idx)
            .is_some_and(|att| crate::model::soundpost::filename_has_soundpost_tag(&att.filename))
    }

    /// Returns the `attachment_idx`-th [`PostAttachment`] if in bounds (`0..attachment_count()`).
    pub fn attachment_at(&self, attachment_idx: usize) -> Option<std::borrow::Cow<'_, PostAttachment>> {
        if self.filedeleted.unwrap_or(0) != 0 {
            return None;
        }
        if !self.attachments.is_empty() {
            return self
                .attachments
                .get(attachment_idx)
                .map(std::borrow::Cow::Borrowed);
        }
        if attachment_idx == 0 {
            return self
                .effective_attachments()
                .into_owned()
                .into_iter()
                .next()
                .map(std::borrow::Cow::Owned);
        }
        None
    }

    /// Thumbnail [`MediaRef`] for `attachment_idx` (`0..attachment_count()`) on `(board, thread_no)`.
    pub fn thread_thumb_ref_at(
        &self,
        board: &str,
        thread_no: u64,
        attachment_idx: usize,
    ) -> MediaRef {
        if attachment_idx == 0 {
            return self.thread_thumb_ref(board, thread_no);
        }
        let eff_b = self.effective_board(board);
        let Some(att) = self.attachments.get(attachment_idx) else {
            return MediaRef::Empty;
        };
        if !att.thumb.is_empty()
            && matches!(
                &att.thumb,
                MediaRef::ThreadThumbnail {
                    board: b,
                    thread_no: t,
                    ..
                } if !b.is_empty() && *t > 0
            )
        {
            return att.thumb.clone();
        }
        att.thread_thumb_ref(self.site_id.clone(), eff_b, thread_no, self.time)
    }

    /// Original [`MediaRef`] for `attachment_idx` (`0..attachment_count()`) on `(board, thread_no)`.
    pub fn thread_original_ref_at(
        &self,
        board: &str,
        thread_no: u64,
        attachment_idx: usize,
    ) -> MediaRef {
        if attachment_idx == 0 {
            return self.thread_original_ref(board, thread_no);
        }
        let eff_b = self.effective_board(board);
        let Some(att) = self.attachments.get(attachment_idx) else {
            return MediaRef::Empty;
        };
        if !att.original.is_empty()
            && matches!(
                &att.original,
                MediaRef::ThreadOriginal {
                    board: b,
                    thread_no: t,
                    ..
                } if !b.is_empty() && *t > 0
            )
        {
            return att.original.clone();
        }
        att.thread_original_ref(self.site_id.clone(), eff_b, thread_no, self.time)
    }

    /// Returns a cloned [`Post`] projected onto `attachment_idx` (`0..attachment_count()`) so
    /// single-file repository/download/player/clipboard helpers operate on that exact attachment.
    pub fn single_attachment_post(&self, attachment_idx: usize) -> Option<Post> {
        let count = self.attachment_count();
        if count == 0 || attachment_idx >= count {
            return None;
        }
        if attachment_idx == 0 && (self.attachments.len() <= 1) {
            return Some(self.clone());
        }
        let att = self.attachment_at(attachment_idx)?.into_owned();
        let mut narrowed = self.clone();
        narrowed.attachments = vec![att];
        narrowed.tim = None;
        narrowed.filename = None;
        narrowed.ext = None;
        narrowed.fsize = None;
        narrowed.w = None;
        narrowed.h = None;
        narrowed.tn_w = None;
        narrowed.tn_h = None;
        narrowed.md5 = None;
        narrowed.spoiler = None;
        if attachment_idx > 0 {
            narrowed.archive_media_url = None;
            narrowed.archive_thumb_url = None;
        }
        narrowed.sync_legacy_fields_from_primary_attachment();
        Some(narrowed)
    }

    pub fn effective_board<'a>(&'a self, fallback_board: &'a str) -> &'a str {
        self.origin_board
            .as_deref()
            .filter(|b| !b.is_empty())
            .unwrap_or(fallback_board)
    }

    /// Stamps `(site_id, board, thread_no)` context onto this post and all its [`PostAttachment`]s.
    pub fn stamp_context(&mut self, site_id: &SiteId, board: &str, thread_no: u64) {
        let clean_b = board.trim_matches('/').to_lowercase();
        self.site_id = Some(site_id.clone());
        if self.origin_board.as_deref().is_none_or(str::is_empty) && !clean_b.is_empty() {
            self.origin_board = Some(clean_b.clone());
        }
        if self.attachments.is_empty() && self.has_file() {
            self.attachments = self.effective_attachments().into_owned();
        }
        let eff_b = self
            .origin_board
            .clone()
            .unwrap_or(clean_b);
        for att in &mut self.attachments {
            att.stamp_context(Some(site_id.clone()), &eff_b, thread_no, self.time);
        }
    }

    /// Primary attachment thumbnail [`MediaRef`] for `(board, thread_no)`.
    pub fn thread_thumb_ref(&self, board: &str, thread_no: u64) -> MediaRef {
        let eff_b = self.effective_board(board);
        if let Some(first) = self.attachments.first() {
            if !first.thumb.is_empty()
                && matches!(
                    &first.thumb,
                    MediaRef::ThreadThumbnail {
                        board: b,
                        thread_no: t,
                        ..
                    } if !b.is_empty() && *t > 0
                )
            {
                return first.thumb.clone();
            }
            return first.thread_thumb_ref(self.site_id.clone(), eff_b, thread_no, self.time);
        }
        self.effective_attachments()
            .first()
            .map(|a| a.thread_thumb_ref(self.site_id.clone(), eff_b, thread_no, self.time))
            .unwrap_or(MediaRef::Empty)
    }

    /// Primary attachment original [`MediaRef`] for `(board, thread_no)`.
    pub fn thread_original_ref(&self, board: &str, thread_no: u64) -> MediaRef {
        let eff_b = self.effective_board(board);
        if let Some(first) = self.attachments.first() {
            if !first.original.is_empty()
                && matches!(
                    &first.original,
                    MediaRef::ThreadOriginal {
                        board: b,
                        thread_no: t,
                        ..
                    } if !b.is_empty() && *t > 0
                )
            {
                return first.original.clone();
            }
            return first.thread_original_ref(self.site_id.clone(), eff_b, thread_no, self.time);
        }
        self.effective_attachments()
            .first()
            .map(|a| a.thread_original_ref(self.site_id.clone(), eff_b, thread_no, self.time))
            .unwrap_or(MediaRef::Empty)
    }

    /// Primary attachment board-index thumbnail [`MediaRef`].
    pub fn board_thumb_ref(&self, board: &str) -> MediaRef {
        let eff_b = self.effective_board(board);
        self.effective_attachments()
            .first()
            .map(|a| a.board_thumb_ref(self.site_id.clone(), eff_b, self.time))
            .unwrap_or(MediaRef::Empty)
    }

    /// Primary attachment board-index original [`MediaRef`].
    pub fn board_original_ref(&self, board: &str, op_time: u64) -> MediaRef {
        let eff_b = self.effective_board(board);
        self.effective_attachments()
            .first()
            .map(|a| a.board_original_ref(self.site_id.clone(), eff_b, op_time))
            .unwrap_or(MediaRef::Empty)
    }

    /// Poster flag [`MediaRef`] if a country or custom board flag is present.
    pub fn flag_ref(&self) -> Option<MediaRef> {
        let raw = self
            .flag_url_override
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.country.as_deref().filter(|s| !s.is_empty()))?;
        let r = MediaRef::flag(self.site_id.clone(), raw);
        (!r.is_empty()).then_some(r)
    }

    /// True if the post file is a video format (e.g. .webm or .mp4).
    pub fn is_video(&self) -> bool {
        if let Some(first) = self.attachments.first() {
            return first.is_video();
        }
        self.ext
            .as_deref()
            .map(|e| e.eq_ignore_ascii_case(".webm") || e.eq_ignore_ascii_case(".mp4"))
            .unwrap_or(false)
    }

    /// True if the post file is specifically a WebM.
    pub fn is_webm(&self) -> bool {
        if let Some(first) = self.attachments.first() {
            return first.ext.eq_ignore_ascii_case(".webm");
        }
        self.ext
            .as_deref()
            .map(|e| e.eq_ignore_ascii_case(".webm"))
            .unwrap_or(false)
    }

    /// True if post file is flagged as a spoiler.
    pub fn is_spoiler(&self) -> bool {
        self.spoiler.unwrap_or(0) == 1
            || self.attachments.first().is_some_and(|a| a.spoiler)
    }

    /// True if post or thread is archived.
    pub fn is_archived(&self) -> bool {
        self.archived == Some(1)
    }

    /// Full-size file URL on the specified site (preferring `archive_media_url` / `attachments[0]` when present).
    pub fn image_url(&self, site: &ChanSite, board: &str) -> Option<String> {
        if let Some(ref url) = self.archive_media_url
            && !url.is_empty()
            && let Some(resolved) = site.resolve_external_archive_media_url(url)
        {
            return Some(resolved);
        }
        let eff_b = self.effective_board(board);
        if let Some(first) = self.attachments.first() {
            return Some(first.resolved_original_url(site, eff_b));
        }
        let tim = self.tim?;
        let ext = self.ext.as_deref()?;
        Some(site.image_url(eff_b, tim, ext))
    }

    /// Thumbnail image URL on the specified site (preferring `archive_thumb_url` / `attachments[0]` when present).
    pub fn thumbnail_url(&self, site: &ChanSite, board: &str) -> Option<String> {
        if let Some(ref url) = self.archive_thumb_url
            && !url.is_empty()
            && let Some(resolved) = site.resolve_external_archive_media_url(url)
        {
            return Some(resolved);
        }
        let eff_b = self.effective_board(board);
        if let Some(first) = self.attachments.first() {
            return Some(first.resolved_thumb_url(site, eff_b, self.custom_spoiler));
        }
        let tim = self.tim?;
        if self.is_spoiler() {
            Some(site.spoiler_url(self.custom_spoiler))
        } else {
            Some(site.thumbnail_url(eff_b, tim))
        }
    }

    /// Country or custom board flag icon URL if present.
    pub fn flag_url(&self, site: &ChanSite) -> Option<String> {
        if let Some(ref u) = self.flag_url_override
            && !u.is_empty()
        {
            return site.resolve_media_or_static_url(u);
        }
        self.country.as_deref().map(|code| site.country_flag_url(code))
    }

    /// Extracts referenced reply post keys from HTML comment (e.g. `>>100000000`, `>>77702,1`, or `&gt;&gt;100000000`).
    pub fn extract_reply_quotes(&self) -> Vec<u64> {
        let Some(comment) = &self.com else { return Vec::new(); };
        if !comment.contains("&gt;&gt;") && !comment.contains(">>") {
            return Vec::new();
        }
        let mut quotes = Vec::new();

        // 1. Scan for &gt;&gt;12345678[,sub]
        let mut remainder = comment.as_str();
        while let Some(pos) = remainder.find("&gt;&gt;") {
            let after = &remainder[pos + 8..];
            if !after.starts_with("&gt;")
                && let Some((key, _)) = parse_post_key_prefix(after)
                && !quotes.contains(&key)
            {
                quotes.push(key);
            }
            remainder = after;
        }

        // 2. Scan for >>12345678[,sub]
        let mut remainder = comment.as_str();
        while let Some(pos) = remainder.find(">>") {
            let after = &remainder[pos + 2..];
            if !after.starts_with('>')
                && let Some((key, _)) = parse_post_key_prefix(after)
                && !quotes.contains(&key)
            {
                quotes.push(key);
            }
            remainder = after;
        }

        quotes
    }

    /// Strips HTML tags, converts `<br>` into `\n`, and unescapes HTML entities for plaintext rendering.
    pub fn clean_comment(&self) -> String {
        self.clean_com().unwrap_or_default()
    }
}

#[derive(Debug)]
struct IndexedPostStamp {
    no: u64,
    subnum: u64,
    deleted_bits: u16,
    com: Option<Box<str>>,
}

#[derive(Debug)]
pub(crate) struct ThreadIndex {
    stamps: Vec<IndexedPostStamp>,
    by_key: std::collections::HashMap<u64, usize>,
    replies_to: std::sync::Arc<std::collections::HashMap<u64, Vec<u64>>>,
}

impl ThreadIndex {
    fn matches_posts(&self, posts: &[Post]) -> bool {
        if posts.len() != self.stamps.len() {
            return false;
        }
        let mut p_slice = posts;
        let mut s_slice = self.stamps.as_slice();
        while let ([p, next_p @ ..], [s, next_s @ ..]) = (p_slice, s_slice) {
            p_slice = next_p;
            s_slice = next_s;
            let del_bits = match p.deleted {
                Some(v) => 0x0100_u16 | (v as u16),
                None => 0,
            };
            if p.no != s.no || p.subnum != s.subnum || del_bits != s.deleted_bits {
                return false;
            }
            match (&p.com, &s.com) {
                (None, None) => {}
                (Some(a), Some(b)) => {
                    if a.as_bytes() != b.as_bytes() {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        true
    }
}

/// Transient `#[serde(skip)]` $O(1)$ post-lookup and `replies_to` backlink index cache for [`Thread`].
#[derive(Debug, Default)]
pub struct ThreadIndexCache(std::sync::RwLock<Option<std::sync::Arc<ThreadIndex>>>);

impl Clone for ThreadIndexCache {
    fn clone(&self) -> Self {
        let cached = self.0.read().ok().and_then(|g| g.clone());
        Self(std::sync::RwLock::new(cached))
    }
}

impl PartialEq for ThreadIndexCache {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for ThreadIndexCache {}

impl ThreadIndexCache {
    pub(crate) fn build_for_posts(&self, posts: &[Post]) -> std::sync::Arc<ThreadIndex> {
        let mut stamps = Vec::with_capacity(posts.len());
        let mut by_key = std::collections::HashMap::with_capacity(posts.len());
        let mut replies_to: std::collections::HashMap<u64, Vec<u64>> =
            std::collections::HashMap::with_capacity(posts.len() / 2);

        for (idx, post) in posts.iter().enumerate() {
            stamps.push(IndexedPostStamp {
                no: post.no,
                subnum: post.subnum,
                deleted_bits: match post.deleted {
                    Some(v) => 0x0100_u16 | (v as u16),
                    None => 0,
                },
                com: post.com.as_deref().map(Box::from),
            });
            let sk = post.stream_key();
            by_key.entry(sk).or_insert(idx);
            if post.subnum == 0 {
                by_key.entry(post.no).or_insert(idx);
            }
            for quoted in post.extract_reply_quotes() {
                if quoted != sk {
                    let list = replies_to.entry(quoted).or_default();
                    if !list.contains(&sk) {
                        list.push(sk);
                    }
                }
            }
        }

        let built = std::sync::Arc::new(ThreadIndex {
            stamps,
            by_key,
            replies_to: std::sync::Arc::new(replies_to),
        });
        if let Ok(mut guard) = self.0.write() {
            *guard = Some(std::sync::Arc::clone(&built));
        }
        built
    }

    pub(crate) fn ensure_for_posts(&self, posts: &[Post]) -> std::sync::Arc<ThreadIndex> {
        if let Ok(guard) = self.0.read()
            && let Some(ref cached) = *guard
            && cached.matches_posts(posts)
        {
            return std::sync::Arc::clone(cached);
        }
        self.build_for_posts(posts)
    }

    pub(crate) fn is_warmed_for_posts(&self, posts: &[Post]) -> bool {
        self.0
            .read()
            .ok()
            .and_then(|g| g.as_ref().map(|idx| idx.matches_posts(posts)))
            .unwrap_or(false)
    }

    pub(crate) fn invalidate(&self) {
        if let Ok(mut guard) = self.0.write() {
            *guard = None;
        }
    }

    pub(crate) fn find_post_with_index<'a>(
        &self,
        posts: &'a [Post],
        no: u64,
    ) -> Option<(usize, &'a Post)> {
        let idx_arc = self.ensure_for_posts(posts);
        if let Some(&idx) = idx_arc.by_key.get(&no)
            && let Some(p) = posts.get(idx)
            && (p.stream_key() == no || (p.subnum == 0 && p.no == no))
        {
            return Some((idx, p));
        }
        None
    }

    pub(crate) fn replies_to_for_posts(&self, posts: &[Post], post_no: u64) -> Vec<u64> {
        self.ensure_for_posts(posts)
            .replies_to
            .get(&post_no)
            .cloned()
            .unwrap_or_default()
    }
}

/// Returns `true` when `poster_id` is a special staff/system 4chan ID rather than a hashed user ID.
pub fn is_special_poster_id(poster_id: &str) -> bool {
    matches!(
        poster_id.trim(),
        "Heaven" | "Mod" | "Admin" | "Manager" | "Developer" | "Founder"
    )
}

/// Computes a deterministic RGB badge background color for a board-assigned `PosterId`.
///
/// - Special staff/system IDs (`Heaven`, `Mod`, `Admin`, `Developer`, `Manager`, `Founder`) use
///   distinct staff colors.
/// - 6-character hex IDs (8chan.moe / LynxChan) decode directly to `#rrggbb` matching LynxChan's
///   native web styling.
/// - Other IDs (such as 4chan's 8-character base64 IDs) use 4chan's classic DJB-style hash.
pub fn poster_id_badge_rgb(poster_id: &str) -> [u8; 3] {
    let trimmed = poster_id.trim();
    match trimmed {
        "Heaven" => return [138, 108, 198],
        "Mod" => return [128, 0, 128],
        "Admin" | "Founder" => return [204, 17, 5],
        "Developer" => return [0, 64, 210],
        "Manager" => return [214, 0, 118],
        _ => {}
    }
    if trimmed.len() == 6
        && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&trimmed[0..2], 16),
            u8::from_str_radix(&trimmed[2..4], 16),
            u8::from_str_radix(&trimmed[4..6], 16),
        )
    {
        return [r, g, b];
    }
    let mut hash: u32 = 0;
    for b in trimmed.bytes() {
        hash = (hash << 5).wrapping_sub(hash).wrapping_add(b as u32);
    }
    [
        ((hash >> 16) & 0xff) as u8,
        ((hash >> 8) & 0xff) as u8,
        (hash & 0xff) as u8,
    ]
}

/// Formats a normalized capcode label (`## Mod`, `## Admin`, etc.) for post headers.
pub fn format_capcode_label(capcode: &str) -> String {
    let trimmed = capcode.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "mod" => "## Mod".to_string(),
        "admin" | "admin_highlight" => "## Admin".to_string(),
        "developer" => "## Developer".to_string(),
        "manager" => "## Manager".to_string(),
        "founder" => "## Founder".to_string(),
        "verified" => "## Verified".to_string(),
        _ => {
            if trimmed.starts_with("##") {
                trimmed.to_string()
            } else {
                format!("## {trimmed}")
            }
        }
    }
}

/// Returns a semantic RGB foreground color for a post capcode (`Mod`, `Admin`, `Developer`, etc.).
pub fn capcode_badge_rgb(capcode: &str) -> [u8; 3] {
    match capcode.trim().to_ascii_lowercase().as_str() {
        "mod" => [168, 85, 247],
        "admin" | "admin_highlight" | "founder" => [239, 68, 68],
        "developer" => [59, 130, 246],
        "manager" => [236, 72, 153],
        "verified" => [34, 197, 94],
        _ => [245, 158, 11],
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Thread {
    pub posts: Vec<Post>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_archive_source: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub external_archive_synced: bool,
    #[doc(hidden)]
    #[serde(skip)]
    pub index_cache: ThreadIndexCache,
}

impl Thread {
    pub fn new(posts: Vec<Post>) -> Self {
        Self {
            posts,
            external_archive_source: None,
            external_archive_synced: false,
            index_cache: ThreadIndexCache::default(),
        }
    }

    fn ensure_index(&self) -> std::sync::Arc<ThreadIndex> {
        self.index_cache.ensure_for_posts(&self.posts)
    }

    /// Pre-computes the transient $O(1)$ post-lookup and `replies_to` backlink index on background workers.
    pub fn warm_index(&self) {
        let _ = self.ensure_index();
    }

    /// Clears the cached transient post-lookup and backlink index so the next query rebuilds it.
    pub fn invalidate_index(&self) {
        self.index_cache.invalidate();
    }

    /// Returns `true` when this thread currently holds an up-to-date pre-computed index.
    pub fn is_index_warmed(&self) -> bool {
        self.index_cache.is_warmed_for_posts(&self.posts)
    }

    /// Returns the shared pre-computed `post_key -> [reply_stream_keys]` backlink map for this thread.
    pub fn replies_map(&self) -> std::sync::Arc<std::collections::HashMap<u64, Vec<u64>>> {
        std::sync::Arc::clone(&self.ensure_index().replies_to)
    }

    /// True if the thread OP is archived or closed, or if recovered/synced after a 404 via `ExternalArchive`.
    pub fn is_dead(&self) -> bool {
        self.is_archived()
            || self.is_closed()
            || self.external_archive_source.is_some()
            || self.external_archive_synced
    }

    /// True if the OP is archived.
    pub fn is_archived(&self) -> bool {
        self.op().map(|op| op.is_archived()).unwrap_or(false)
    }

    /// True if the OP is closed.
    pub fn is_closed(&self) -> bool {
        self.op().map(|op| op.is_closed()).unwrap_or(false)
    }

    /// Returns the OP (Original Post) of the thread.
    pub fn op(&self) -> Option<&Post> {
        self.posts.first().filter(|p| p.is_op())
    }

    /// Stamps `(site_id, default_board, thread_no)` context onto all posts and attachments in this thread.
    pub fn stamp_context(&mut self, site_id: &SiteId, default_board: &str, fallback_thread_no: u64) {
        let resolved_tno = self
            .posts
            .first()
            .map(|p| if p.resto == 0 { p.no } else { p.resto })
            .filter(|&n| n > 0)
            .unwrap_or(fallback_thread_no);
        for p in &mut self.posts {
            p.stamp_context(site_id, default_board, resolved_tno);
        }
    }

    /// Formats the canonical auto-generated default tab title (`"/{board}/ - {op.tab_title()}"`),
    /// matching the untruncated default title used when opening threads from Board Index or Catalog views.
    pub fn default_tab_title(&self, board_code: &str, fallback_thread_no: u64) -> String {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        match self.op() {
            Some(op) => format!("/{clean_board}/ - {}", op.tab_title()),
            None => format!("/{clean_board}/ - #{fallback_thread_no}"),
        }
    }

    /// Returns all reply posts (excluding OP).
    pub fn replies(&self) -> &[Post] {
        if self.posts.is_empty() {
            &[]
        } else {
            &self.posts[1..]
        }
    }

    /// Total number of replies.
    pub fn total_replies(&self) -> usize {
        self.posts.len().saturating_sub(1)
    }

    /// Total number of images in thread.
    pub fn total_images(&self) -> usize {
        self.posts.iter().filter(|p| p.has_file()).count()
    }

    /// Finds a specific post and its slice index by post number or synthetic `ArchiveSubpost` stream key in $O(1)$.
    pub fn find_post_with_index(&self, no: u64) -> Option<(usize, &Post)> {
        self.index_cache.find_post_with_index(&self.posts, no)
    }

    /// Finds a specific post by post number or synthetic `ArchiveSubpost` stream key in $O(1)$.
    pub fn find_post(&self, no: u64) -> Option<&Post> {
        self.find_post_with_index(no).map(|(_, p)| p)
    }

    /// Returns the stream keys of all posts in this thread that quote/reply to `post_no` in $O(1)$.
    pub fn replies_to(&self, post_no: u64) -> Vec<u64> {
        self.index_cache.replies_to_for_posts(&self.posts, post_no)
    }

    /// Merges this existing archived thread with an update from the remote API:
    /// - Detects posts that existed locally but are missing from remote (deleted on remote) and keeps them, marking `deleted: Some(1)`.
    /// - Updates posts that still exist on remote.
    /// - Appends new posts from remote.
    /// - Keeps posts strictly ordered chronologically by post number.
    pub fn merge_with_remote(&self, remote: &Thread) -> Thread {
        merge_thread_posts(self, remote)
    }

    /// Returns all posts that have been marked as deleted.
    pub fn deleted_posts(&self) -> Vec<&Post> {
        self.posts.iter().filter(|p| p.is_deleted()).collect()
    }
}

/// Merges an existing (locally archived) thread with an updated thread from the remote API:
/// 1. Identifies any posts present in `existing` that are absent from `remote` (deleted on remote).
/// 2. Retains these deleted posts without removing them, setting `deleted: Some(1)`.
/// 3. Updates existing posts that are still present on remote with the latest remote data.
/// 4. Adds any new posts from `remote`.
/// 5. Ensures all posts are ordered chronologically by `no`.
pub fn merge_thread_posts(existing: &Thread, remote: &Thread) -> Thread {
    use std::collections::{HashMap, HashSet};

    if existing.posts.is_empty() {
        return remote.clone();
    }
    if remote.posts.is_empty() {
        let mut cloned = existing.clone();
        for p in &mut cloned.posts {
            if p.subnum == 0 {
                p.deleted = Some(1);
            }
        }
        return cloned;
    }

    let remote_post_map: HashMap<(u64, u64), &Post> = remote
        .posts
        .iter()
        .map(|p| ((p.no, p.subnum), p))
        .collect();
    let mut merged_posts: Vec<Post> = Vec::new();
    let mut seen_ids: HashSet<(u64, u64)> = HashSet::new();

    // 1. Process all posts from existing thread
    for existing_post in &existing.posts {
        let id = (existing_post.no, existing_post.subnum);
        if seen_ids.insert(id) {
            if let Some(remote_post) = remote_post_map.get(&id) {
                let mut updated = (*remote_post).clone();
                // Strictly preserve local GhostPost status when merging with ExternalArchive!
                if existing_post.is_deleted() {
                    updated.deleted = Some(1);
                }
                if existing_post.filedeleted == Some(1) && updated.filedeleted.is_none() {
                    updated.filedeleted = Some(1);
                }
                if updated.attachments.is_empty() && !existing_post.attachments.is_empty() {
                    updated.attachments = existing_post.attachments.clone();
                }
                if updated.tim.is_none() && existing_post.tim.is_some() {
                    updated.tim = existing_post.tim;
                    updated.ext = existing_post.ext.clone();
                    updated.filename = existing_post.filename.clone();
                    updated.w = existing_post.w;
                    updated.h = existing_post.h;
                    updated.tn_w = existing_post.tn_w;
                    updated.tn_h = existing_post.tn_h;
                    updated.fsize = existing_post.fsize;
                    updated.md5 = existing_post.md5.clone();
                }
                if updated.archive_source_domain.is_none() {
                    updated.archive_source_domain = existing_post.archive_source_domain.clone();
                }
                if updated.extra_flag_regions.is_empty()
                    && !existing_post.extra_flag_regions.is_empty()
                {
                    updated.extra_flag_regions = existing_post.extra_flag_regions.clone();
                }
                merged_posts.push(updated);
            } else {
                // Post is in existing archive but missing from remote update: mark GhostPost (unless ArchiveSubpost)
                let mut deleted_post = existing_post.clone();
                if deleted_post.subnum == 0 {
                    deleted_post.deleted = Some(1);
                }
                merged_posts.push(deleted_post);
            }
        }
    }

    // 2. Add all new posts (including ArchiveSubposts) from remote that weren't in existing
    for remote_post in &remote.posts {
        if seen_ids.insert((remote_post.no, remote_post.subnum)) {
            merged_posts.push(remote_post.clone());
        }
    }

    // 3. Keep posts strictly ordered by (is_not_op, no, subnum) (OP always first at index 0)
    merged_posts.sort_by_key(|p| (u8::from(!p.is_op()), p.no, p.subnum));

    Thread {
        posts: merged_posts,
        external_archive_source: remote
            .external_archive_source
            .clone()
            .or_else(|| existing.external_archive_source.clone()),
        external_archive_synced: existing.external_archive_synced || remote.external_archive_synced,
        index_cache: ThreadIndexCache::default(),
    }
}

/// Context-resolved quote target inside `(current_board, current_thread_no)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedQuote {
    Local(u64),
    CrossThread {
        board_code: String,
        thread_no: Option<u64>,
        post_key: u64,
    },
    CrossBoard(String),
    Url(String),
}

pub(crate) enum HtmlAnchorStep<'a> {
    Complete {
        a_start: usize,
        after_anchor: usize,
        open_tag: &'a str,
        href: Option<&'a str>,
        inner_html: &'a str,
    },
    UnclosedOpenTag {
        a_start: usize,
        body_start: usize,
        open_tag: &'a str,
    },
}

pub(crate) fn extract_anchor_href(open_tag: &str) -> Option<&str> {
    let lower = open_tag.to_ascii_lowercase();
    let idx = lower.find("href=")?;
    let after = open_tag.get(idx + 5..)?.trim_start();
    if let Some(rest) = after.strip_prefix('"') {
        let end = rest.find('"')?;
        rest.get(..end)
    } else if let Some(rest) = after.strip_prefix('\'') {
        let end = rest.find('\'')?;
        rest.get(..end)
    } else {
        let end = after
            .find(|c: char| c.is_whitespace() || c == '>')
            .unwrap_or(after.len());
        after.get(..end)
    }
}

pub(crate) fn next_html_anchor(html: &str, from: usize) -> Option<HtmlAnchorStep<'_>> {
    let rem = html.get(from..)?;
    let rel_a = match (rem.find("<a "), rem.find("<A ")) {
        (Some(a), Some(b)) => a.min(b),
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => return None,
    };
    let a_start = from + rel_a;
    let after_a = html.get(a_start..)?;
    let open_end_rel = after_a.find('>')?;
    let open_tag = after_a.get(..=open_end_rel)?;
    let body_start = a_start + open_end_rel + 1;
    let after_open = html.get(body_start..)?;
    let close_rel = match (after_open.find("</a>"), after_open.find("</A>")) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    if let Some(close_rel_idx) = close_rel {
        let inner_html = after_open.get(..close_rel_idx).unwrap_or("");
        let after_anchor = body_start + close_rel_idx + 4;
        Some(HtmlAnchorStep::Complete {
            a_start,
            after_anchor,
            open_tag,
            href: extract_anchor_href(open_tag),
            inner_html,
        })
    } else {
        Some(HtmlAnchorStep::UnclosedOpenTag {
            a_start,
            body_start,
            open_tag,
        })
    }
}

/// Parses `<post_no>[,<subnum>]` from the start of `s`, returning `(encoded_post_key, consumed_bytes)`.
fn parse_post_key_prefix(s: &str) -> Option<(u64, usize)> {
    let d_len = s.as_bytes().iter().take_while(|b| b.is_ascii_digit()).count();
    if d_len == 0 {
        return None;
    }
    let no = s.get(..d_len)?.parse::<u64>().ok()?;
    let rest = s.get(d_len..)?;
    if let Some(after_comma) = rest.strip_prefix(',') {
        let s_len = after_comma
            .as_bytes()
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        if s_len > 0
            && s_len <= 5
            && let Some(sub_str) = after_comma.get(..s_len)
            && let Ok(sub) = sub_str.parse::<u64>()
            && sub > 0
        {
            return Some((encode_archive_subpost_key(no, sub), d_len + 1 + s_len));
        }
    }
    Some((no, d_len))
}

fn parse_quote_href_target(raw_href: &str) -> Option<QuoteLinkTarget> {
    let decoded = decode_html_entities(raw_href);
    let trimmed = decoded.trim().trim_matches(['"', '\'']);
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }

    let path_and_frag = if let Some(rest) = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .or_else(|| trimmed.strip_prefix("//"))
    {
        let slash_idx = rest.find('/')?;
        rest.get(slash_idx..)?
    } else if trimmed.starts_with('/') {
        trimmed
    } else {
        return None;
    };

    let (path_part, frag_opt) = match path_and_frag.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (path_and_frag, None),
    };
    let path_clean = path_part.split('?').next().unwrap_or(path_part);
    let segs: Vec<&str> = path_clean
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    let (board_raw, thread_str) = match segs.as_slice() {
        [explore, board_raw, thread_str, ..] if explore.eq_ignore_ascii_case("explore") => {
            (*board_raw, *thread_str)
        }
        [board_raw, kind_seg, thread_str, ..]
            if kind_seg.eq_ignore_ascii_case("thread")
                || kind_seg.eq_ignore_ascii_case("res")
                || kind_seg.eq_ignore_ascii_case("last") =>
        {
            (*board_raw, *thread_str)
        }
        _ => return None,
    };
    let board_code = super::endpoint::BoardCode::parse(board_raw)?
        .as_str()
        .to_string();
    let clean_thread_str = thread_str
        .strip_suffix(".html")
        .or_else(|| thread_str.strip_suffix(".json"))
        .unwrap_or(thread_str);
    let thread_no = clean_thread_str.parse::<u64>().ok().filter(|&n| n > 0)?;
    let post_no = frag_opt
        .and_then(|frag| {
            let stripped = frag
                .trim()
                .trim_start_matches('#')
                .trim_start_matches(['p', 'P', 'q', 'Q']);
            let d_len = stripped
                .as_bytes()
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            (d_len > 0)
                .then(|| stripped.get(..d_len))
                .flatten()
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|&n| n > 0)
        })
        .unwrap_or(thread_no);

    Some(QuoteLinkTarget {
        board_code,
        thread_no,
        post_no,
    })
}

/// Extracts `(board_code, thread_no, post_no)` targets from `<a href="…">` quote anchors in raw
/// 4chan or normalized FoolFuuka HTML before tags are stripped.
pub fn extract_html_quote_targets(raw_html: &str) -> Vec<QuoteLinkTarget> {
    if !raw_html.contains("<a") && !raw_html.contains("<A") {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(step) = next_html_anchor(raw_html, cursor) {
        match step {
            HtmlAnchorStep::Complete {
                after_anchor,
                href,
                inner_html,
                ..
            } => {
                if clean_html_comment(inner_html).trim().starts_with(">>")
                    && let Some(href) = href
                    && let Some(target) = parse_quote_href_target(href)
                    && !out.contains(&target)
                {
                    out.push(target);
                }
                cursor = after_anchor;
            }
            HtmlAnchorStep::UnclosedOpenTag { body_start, .. } => {
                cursor = body_start;
            }
        }
    }
    out
}

fn build_span_match_map(html: &str) -> std::collections::HashMap<usize, usize> {
    let mut matches = std::collections::HashMap::new();
    let mut stack: Vec<usize> = Vec::new();
    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let rem = html.get(i..).unwrap_or("");
            if rem.starts_with("<span ")
                || rem.starts_with("<span>")
                || rem.starts_with("<SPAN ")
                || rem.starts_with("<SPAN>")
            {
                stack.push(i);
                if let Some(gt) = rem.find('>') {
                    i += gt + 1;
                    continue;
                }
                break;
            } else if rem.starts_with("</span>") || rem.starts_with("</SPAN>") {
                let end = i + 7;
                if let Some(open_pos) = stack.pop() {
                    matches.insert(open_pos, end);
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    matches
}

fn unmangle_lynxchan_urls_in_html(html: &str) -> String {
    if !html.contains("&#8216;") && !html.contains('\u{2018}') {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len());
    let mut idx = 0usize;
    while idx < html.len() {
        let rem = match html.get(idx..) {
            Some(r) => r,
            None => break,
        };
        let next_http = match (rem.find("http://"), rem.find("https://")) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let Some(rel) = next_http else {
            out.push_str(rem);
            break;
        };
        out.push_str(&rem[..rel]);
        let url_rem = &rem[rel..];
        let url_len: usize = url_rem
            .chars()
            .take_while(|c| !c.is_whitespace() && *c != '"' && *c != '\'' && *c != '<' && *c != '>')
            .map(char::len_utf8)
            .sum();
        let raw_url = &url_rem[..url_len];
        let restored = raw_url.replace("&#8216;", "'").replace('\u{2018}', "'");
        out.push_str(&restored);
        idx += rel + url_len;
    }
    out
}

fn extract_span_attr<'a>(open_tag: &'a str, attr_name_lower: &str) -> Option<&'a str> {
    let lower = open_tag.to_ascii_lowercase();
    let pat = format!("{attr_name_lower}=");
    let idx = lower.find(&pat)?;
    let after = open_tag.get(idx + pat.len()..)?.trim_start();
    if let Some(rest) = after.strip_prefix('"') {
        let end = rest.find('"')?;
        rest.get(..end)
    } else if let Some(rest) = after.strip_prefix('\'') {
        let end = rest.find('\'')?;
        rest.get(..end)
    } else {
        let end = after
            .find(|c: char| c.is_whitespace() || c == '>')
            .unwrap_or(after.len());
        after.get(..end)
    }
}

fn rewrite_span_with_class(
    html: &str,
    class_token: &str,
    mut transform: impl FnMut(&str, &str) -> String,
) -> String {
    if !html.contains(class_token) || (!html.contains("</span>") && !html.contains("</SPAN>")) {
        return html.to_string();
    }
    let span_ends = build_span_match_map(html);
    if span_ends.is_empty() {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len() + 16);
    let mut cursor = 0usize;
    while let Some(rem) = html.get(cursor..) {
        let Some(rel_span) = rem.find("<span ") else {
            out.push_str(rem);
            break;
        };
        let span_start = cursor + rel_span;
        let Some(span_rem) = html.get(span_start..) else {
            out.push_str(rem);
            break;
        };
        let Some(gt_rel) = span_rem.find('>') else {
            out.push_str(rem);
            break;
        };
        let Some(open_tag) = span_rem.get(..=gt_rel) else {
            out.push_str(rem);
            break;
        };
        let class_attr = extract_span_attr(open_tag, "class").unwrap_or("");
        let has_class = class_attr.split_whitespace().any(|c| c == class_token);
        if has_class && let Some(&span_end) = span_ends.get(&span_start) {
            if let Some(prefix) = rem.get(..rel_span) {
                out.push_str(prefix);
            }
            let inner_start = span_start + gt_rel + 1;
            let inner_end = span_end.saturating_sub(7).max(inner_start);
            let inner = html.get(inner_start..inner_end).unwrap_or("");
            out.push_str(&transform(open_tag, inner));
            cursor = span_end;
            continue;
        }
        let advance = rel_span + gt_rel + 1;
        if let Some(prefix) = rem.get(..advance) {
            out.push_str(prefix);
        }
        cursor += advance;
    }
    out
}

fn wrap_non_empty_lines_with_tags(inner: &str, open: &str, close: &str) -> String {
    let normalized = inner
        .replace("<br />", "\n")
        .replace("<br/>", "\n")
        .replace("<br>", "\n")
        .replace("<BR />", "\n")
        .replace("<BR/>", "\n")
        .replace("<BR>", "\n")
        .replace("\r\n", "\n");
    normalized
        .split('\n')
        .map(|ln| {
            if ln.is_empty() {
                String::new()
            } else {
                format!("{open}{ln}{close}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn wrap_non_empty_lines_with_code_tags(inner: &str) -> String {
    wrap_non_empty_lines_with_tags(inner, "[code]", "[/code]")
}

/// Rewrites exact HTML tag pairs (`<tag ...>inner</tag>`, ASCII case-insensitive, ensuring `<tag`
/// is followed by `>` or ASCII whitespace so `<s` never matches `<span>`) using `transform(inner)`.
fn rewrite_html_tag_pair(
    html: &str,
    tag: &str,
    transform: impl Fn(&str) -> String,
) -> String {
    let close_needle = format!("</{tag}>");
    let tag_len = tag.len();
    let mut out = String::with_capacity(html.len() + 16);
    let mut cursor = 0usize;

    while let Some(rem) = html.get(cursor..) {
        let Some(rel_lt) = rem.find('<') else {
            out.push_str(rem);
            break;
        };
        if let Some(prefix) = rem.get(..rel_lt) {
            out.push_str(prefix);
        }
        let abs_start = cursor + rel_lt;
        let after_lt = html.get(abs_start + 1..).unwrap_or("");
        let matches_tag = after_lt
            .get(..tag_len)
            .is_some_and(|s| s.eq_ignore_ascii_case(tag))
            && after_lt
                .as_bytes()
                .get(tag_len)
                .is_some_and(|b| *b == b'>' || b.is_ascii_whitespace());

        if matches_tag {
            let Some(rel_gt) = after_lt.find('>') else {
                if let Some(tail) = html.get(abs_start..) {
                    out.push_str(tail);
                }
                break;
            };
            let inner_start = abs_start + 1 + rel_gt + 1;
            let Some(inner_rem) = html.get(inner_start..) else {
                if let Some(tail) = html.get(abs_start..) {
                    out.push_str(tail);
                }
                break;
            };
            let Some(rel_close) = find_ascii_ci(inner_rem, &close_needle) else {
                if let Some(tail) = html.get(abs_start..) {
                    out.push_str(tail);
                }
                break;
            };
            let inner = inner_rem.get(..rel_close).unwrap_or("");
            out.push_str(&transform(inner));
            cursor = inner_start + rel_close + close_needle.len();
            continue;
        }

        out.push('<');
        cursor = abs_start + 1;
    }
    out
}

/// Preserves 4chan `[spoiler]` (`<s>...</s>`) and `[code]` (`<pre class="prettyprint">...</pre>`)
/// HTML tags as `[spoiler]...[/spoiler]` and `[code]...[/code]` before tag stripping so both
/// frontends render hover-to-reveal spoiler bars and monospace code blocks.
fn rewrite_4chan_spoiler_and_code_tags(formatted: &str) -> String {
    let mut current = std::borrow::Cow::Borrowed(formatted);
    if current.contains("<pre") || current.contains("<PRE") {
        current = std::borrow::Cow::Owned(rewrite_html_tag_pair(
            &current,
            "pre",
            wrap_non_empty_lines_with_code_tags,
        ));
    }
    if current.contains("<s") || current.contains("<S") {
        current = std::borrow::Cow::Owned(rewrite_html_tag_pair(&current, "s", |inner| {
            wrap_non_empty_lines_with_tags(inner, "[spoiler]", "[/spoiler]")
        }));
    }
    current.into_owned()
}

/// Normalizes LynxChan `markdown` HTML before storage/rendering:
/// - Collapses KaTeX `<span class="katex">` MathML + `aria-hidden="true"` subtrees to a single
///   LaTeX `<annotation>` (or single visible formula) so formulas never triple-render.
/// - Strips any remaining `<span ... aria-hidden="true">...</span>` subtrees.
/// - Preserves `8chan.moe` rich comment spans (`redText` -> `==...==`, `spoiler` -> `[spoiler]...[/spoiler]`,
///   `inlineCode`/`blockCode` -> `[code]...[/code]`, `diceRoll` -> `🎲 [...]`) so `ChanIcedView` and
///   `ChanEguiView` style them cleanly alongside `>greentext`, `<pinktext`, and `>>quote` links.
/// - Restores LynxChan's `&#8216;` apostrophe mangling inside `http://`/`https://` URLs back to ASCII `'`.
pub fn sanitize_markup_for_lynxchan(raw_html: &str) -> String {
    let mut current = unmangle_lynxchan_urls_in_html(raw_html);

    if current.contains("katex") && (current.contains("</span>") || current.contains("</SPAN>")) {
        let span_ends = build_span_match_map(&current);
        let mut collapsed = String::with_capacity(current.len());
        let mut cursor = 0usize;
        while let Some(rem) = current.get(cursor..) {
            let Some(rel_katex) = rem.find("<span class=\"katex\"") else {
                collapsed.push_str(rem);
                break;
            };
            let span_start = cursor + rel_katex;
            if let Some(prefix) = rem.get(..rel_katex) {
                collapsed.push_str(prefix);
            }
            if let Some(&span_end) = span_ends.get(&span_start)
                && let Some(subtree) = current.get(span_start..span_end)
            {
                if let Some(ann_pos) = subtree.find("<annotation")
                    && let Some(after_ann_open) = subtree
                        .get(ann_pos..)
                        .and_then(|s| s.find('>').map(|g| ann_pos + g + 1))
                    && let Some(ann_close_rel) =
                        subtree.get(after_ann_open..).and_then(|s| s.find("</annotation>"))
                    && let Some(ann_inner) =
                        subtree.get(after_ann_open..after_ann_open + ann_close_rel)
                {
                    collapsed.push_str(ann_inner);
                } else {
                    collapsed.push_str(subtree);
                }
                cursor = span_end;
            } else {
                if let Some(tail) = current.get(span_start..) {
                    collapsed.push_str(tail);
                }
                break;
            }
        }
        current = collapsed;
    }

    if current.contains("aria-hidden=\"true\"")
        && (current.contains("</span>") || current.contains("</SPAN>"))
    {
        let span_ends = build_span_match_map(&current);
        let mut stripped = String::with_capacity(current.len());
        let mut cursor = 0usize;
        while let Some(rem) = current.get(cursor..) {
            let Some(rel_span) = rem.find("<span ") else {
                stripped.push_str(rem);
                break;
            };
            let span_start = cursor + rel_span;
            let span_rem = current.get(span_start..).unwrap_or("");
            let Some(open_tag_end) = span_rem.find('>') else {
                stripped.push_str(rem);
                break;
            };
            let open_tag = span_rem
                .get(..=open_tag_end.min(span_rem.len().saturating_sub(1)))
                .unwrap_or("");
            if open_tag.contains("aria-hidden=\"true\"")
                && let Some(&span_end) = span_ends.get(&span_start)
            {
                if let Some(prefix) = rem.get(..rel_span) {
                    stripped.push_str(prefix);
                }
                cursor = span_end;
                continue;
            }
            let advance = rel_span + open_tag_end + 1;
            if let Some(prefix) = rem.get(..advance) {
                stripped.push_str(prefix);
            }
            cursor += advance;
        }
        current = stripped;
    }

    current = rewrite_span_with_class(&current, "inlineCode", |_open_tag, inner| {
        wrap_non_empty_lines_with_code_tags(inner)
    });
    current = rewrite_span_with_class(&current, "blockCode", |_open_tag, inner| {
        wrap_non_empty_lines_with_code_tags(inner)
    });
    current = rewrite_span_with_class(&current, "redText", |_open_tag, inner| {
        if inner.starts_with("==") && inner.ends_with("==") && !inner.contains('\n') && !inner.contains("<br") && !inner.contains("<BR") {
            inner.to_string()
        } else {
            wrap_non_empty_lines_with_tags(inner, "==", "==")
        }
    });
    current = rewrite_span_with_class(&current, "spoiler", |_open_tag, inner| {
        if inner.starts_with("[spoiler]") && !inner.contains('\n') && !inner.contains("<br") && !inner.contains("<BR") {
            inner.to_string()
        } else {
            wrap_non_empty_lines_with_tags(inner, "[spoiler]", "[/spoiler]")
        }
    });
    current = rewrite_span_with_class(&current, "diceRoll", |open_tag, inner| {
        let title = extract_span_attr(open_tag, "title")
            .map(decode_html_entities)
            .unwrap_or_default();
        let trimmed_title = title.trim();
        if trimmed_title.is_empty() {
            format!("🎲 [{inner}]")
        } else {
            format!("🎲 [{inner} ({trimmed_title})]")
        }
    });

    current
}

fn is_known_html_tag_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "a" | "abbr"
            | "annotation"
            | "b"
            | "blockquote"
            | "br"
            | "cite"
            | "code"
            | "del"
            | "div"
            | "em"
            | "font"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "i"
            | "img"
            | "ins"
            | "kbd"
            | "li"
            | "mark"
            | "math"
            | "mi"
            | "mn"
            | "mo"
            | "mover"
            | "mpadded"
            | "mphantom"
            | "mroot"
            | "mrow"
            | "ms"
            | "mspace"
            | "msqrt"
            | "mstyle"
            | "msub"
            | "msubsup"
            | "msup"
            | "mtable"
            | "mtd"
            | "mtext"
            | "mtr"
            | "munder"
            | "munderover"
            | "ol"
            | "p"
            | "path"
            | "pre"
            | "q"
            | "rp"
            | "rt"
            | "ruby"
            | "s"
            | "samp"
            | "semantics"
            | "small"
            | "span"
            | "strike"
            | "strong"
            | "sub"
            | "sup"
            | "svg"
            | "table"
            | "tbody"
            | "td"
            | "th"
            | "thead"
            | "tr"
            | "tt"
            | "u"
            | "ul"
            | "var"
            | "wbr"
    )
}

fn html_tag_len_at(rem: &str, no_comment_close: &mut bool) -> Option<usize> {
    if !rem.starts_with('<') {
        return None;
    }
    if rem.starts_with("<!--") {
        if *no_comment_close {
            return None;
        }
        return match rem.find("-->") {
            Some(idx) => Some(idx + 3),
            None => {
                *no_comment_close = true;
                None
            }
        };
    }
    let after_lt = rem.get(1..)?;
    let (slash_len, name_src) = match after_lt.strip_prefix('/') {
        Some(r) => (1usize, r),
        None => (0usize, after_lt),
    };
    let first_byte = name_src.as_bytes().first().copied()?;
    if !first_byte.is_ascii_alphabetic() {
        return None;
    }
    let name_len = name_src
        .as_bytes()
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || **b == b'-')
        .count();
    let tag_name = name_src.get(..name_len)?;
    let after_name = name_src.get(name_len..)?;
    let known = is_known_html_tag_name(tag_name);

    if after_name.starts_with('>') {
        return known.then_some(1 + slash_len + name_len + 1);
    }
    if after_name.starts_with("/>") {
        return known.then_some(1 + slash_len + name_len + 2);
    }
    let next_ch = after_name.chars().next()?;
    if !next_ch.is_ascii_whitespace() {
        return None;
    }
    let stop_idx = after_name.find(['>', '<', '\n'])?;
    if after_name.as_bytes().get(stop_idx).copied() != Some(b'>') {
        return None;
    }
    let attr_slice = after_name.get(..stop_idx)?;
    if known || attr_slice.contains('=') {
        Some(1 + slash_len + name_len + stop_idx + 1)
    } else {
        None
    }
}

/// Cleans raw 4chan or LynxChan HTML comment into formatted text with newlines and all HTML entities decoded.
pub fn clean_html_comment(raw: &str) -> String {
    let needs_lynx_sanitize = raw.contains("katex")
        || raw.contains("aria-hidden=\"true\"")
        || raw.contains("&#8216;")
        || raw.contains("redText")
        || raw.contains("class=\"spoiler\"")
        || raw.contains("inlineCode")
        || raw.contains("blockCode")
        || raw.contains("diceRoll");
    let normalized = if needs_lynx_sanitize {
        std::borrow::Cow::Owned(sanitize_markup_for_lynxchan(raw))
    } else {
        std::borrow::Cow::Borrowed(raw)
    };
    let formatted = normalized
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<p>", "")
        .replace("</p>", "\n");
    let formatted = if formatted.contains("<s")
        || formatted.contains("<S")
        || formatted.contains("<pre")
        || formatted.contains("<PRE")
    {
        rewrite_4chan_spoiler_and_code_tags(&formatted)
    } else {
        formatted
    };

    let mut out = String::with_capacity(formatted.len());
    let mut cursor = 0usize;
    let mut no_comment_close = false;

    while let Some(rem) = formatted.get(cursor..) {
        if rem.is_empty() {
            break;
        }
        if rem.starts_with('<')
            && let Some(tag_len) = html_tag_len_at(rem, &mut no_comment_close)
        {
            cursor += tag_len;
            continue;
        }
        if let Some(ch) = rem.chars().next() {
            out.push(ch);
            cursor += ch.len_utf8();
        } else {
            break;
        }
    }

    decode_html_entities(&out)
}

/// Decodes all HTML entities (named, decimal `&#...;`, and hex `&#x...;`) into proper Unicode
/// characters via [`scry_core::decode_html_entities`].
pub fn decode_html_entities(input: &str) -> String {
    scry_core::decode_html_entities(input)
}

/// Target of a quote reply reference or web link in a comment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuoteTarget {
    /// Local post within the same thread: `>>123456`
    Local(u64),
    /// Cross-thread post reference: `>>>/board/thread_no` or `>>>/board/thread_no#p12345`
    CrossThread {
        board_code: String,
        thread_no: u64,
        post_no: Option<u64>,
    },
    /// Cross-board reference: `>>>/board/`
    CrossBoard(String),
    /// Web link URL: `http://...` or `https://...`
    Url(String),
}

/// Non-breaking space + `(OP)` suffix appended to local OP quote links (`>>12010084\u{00A0}(OP)`)
/// so word wrapping never splits `(OP)` onto a new line.
pub const QUOTE_OP_SUFFIX: &str = "\u{00A0}(OP)";

/// Non-breaking space + `(You)` suffix appended to local `(You)` quote links
/// (`>>12010084\u{00A0}(You)`) so word wrapping never splits `(You)` onto a new line.
pub const QUOTE_YOU_SUFFIX: &str = "\u{00A0}(You)";

/// Returns `true` if a tokenized quote link carries a `(You)` suffix (with either a non-breaking
/// space or an ordinary ASCII space).
pub fn is_you_quote_text(text: &str) -> bool {
    text.ends_with(QUOTE_YOU_SUFFIX) || text.ends_with(" (You)")
}

fn strip_quote_suffix<'a>(s: &'a str, tag: &str) -> Option<&'a str> {
    if let Some(after) = s.strip_prefix('\u{00A0}').and_then(|r| r.strip_prefix(tag)) {
        return Some(after);
    }
    if let Some(after) = s.strip_prefix(' ').and_then(|r| r.strip_prefix(tag)) {
        return Some(after);
    }
    None
}

/// Annotates local `>>123456` quote references in a cleaned comment string as:
/// - `>>123456\u{00A0}(OP)` when the referenced post is the thread OP (`op_no == Some(post_no)`)
/// - `>>123456\u{00A0}(You)` when the referenced post is present in `you_posts`
/// - `>>123456\u{00A0}(OP)\u{00A0}(You)` when both apply
///
/// Uses non-breaking spaces (`\u{00A0}`) so line wrapping never splits `(OP)` or `(You)` from the
/// quote number. Idempotent when called on already-annotated text. Cross-thread (`>>>/...`) quotes
/// are left untouched.
pub fn annotate_quote_references(
    clean: &str,
    you_posts: &std::collections::HashMap<u64, String>,
    op_no: Option<u64>,
) -> String {
    if (you_posts.is_empty() && op_no.is_none()) || !clean.contains(">>") {
        return clean.to_string();
    }

    let mut out = String::with_capacity(clean.len() + 16);
    let mut remainder = clean;

    while let Some(pos) = remainder.find(">>") {
        out.push_str(&remainder[..pos]);
        let after_match_str = &remainder[pos..];
        if after_match_str.starts_with(">>>") {
            let prefix_len: usize = after_match_str
                .chars()
                .take_while(|c| *c == '>')
                .map(|c| c.len_utf8())
                .sum();
            out.push_str(&after_match_str[..prefix_len]);
            remainder = &after_match_str[prefix_len..];
            continue;
        }

        let after_prefix = &after_match_str[2..];
        if let Some((post_key, consumed)) = parse_post_key_prefix(after_prefix) {
            let token_len = 2 + consumed;
            let token_str = &after_match_str[..token_len];
            let is_subpost = after_prefix[..consumed].contains(',');
            out.push_str(token_str);
            let mut rest = &after_match_str[token_len..];
            let want_op = !is_subpost && op_no == Some(post_key);
            let want_you = you_posts.contains_key(&post_key);
            if let Some(after_op) = strip_quote_suffix(rest, "(OP)") {
                out.push_str(QUOTE_OP_SUFFIX);
                rest = after_op;
            } else if want_op {
                out.push_str(QUOTE_OP_SUFFIX);
            }
            if let Some(after_you) = strip_quote_suffix(rest, "(You)") {
                out.push_str(QUOTE_YOU_SUFFIX);
                rest = after_you;
            } else if want_you {
                out.push_str(QUOTE_YOU_SUFFIX);
            }
            remainder = rest;
        } else {
            out.push_str(">>");
            remainder = after_prefix;
        }
    }

    out.push_str(remainder);
    out
}

/// A parsed token inside a single cleaned comment line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentToken<'a> {
    Text(&'a str),
    Quote {
        text: &'a str,
        target: QuoteTarget,
    },
    Url {
        text: &'a str,
        url: String,
    },
}

/// A parsed token inside a comment line paired with its byte range (`start..end`) in `line`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentSpan<'a> {
    pub range: std::ops::Range<usize>,
    pub token: CommentToken<'a>,
}

/// Tokenizes a single cleaned comment line into byte-indexed [`CommentSpan`]s for
/// plain text segments, quote targets (`>>123456`, `>>123456 (You)`, `>>>/board/thread`), and URLs.
pub fn tokenize_comment_spans<'a>(line: &'a str) -> Vec<CommentSpan<'a>> {
    let mut spans = Vec::new();
    let mut offset = 0usize;

    while offset < line.len() {
        let remainder = &line[offset..];
        let quote3_idx = remainder.find(">>>/");
        let quote2_idx = remainder.find(">>");
        let http_idx = remainder.find("http://");
        let https_idx = remainder.find("https://");

        let mut next_match: Option<(usize, &str)> = None;

        if let Some(idx) = quote3_idx {
            next_match = Some((idx, ">>>/"));
        }
        if let Some(idx) = quote2_idx
            && next_match.is_none_or(|(cur, _)| idx < cur)
        {
            next_match = Some((idx, ">>"));
        }
        if let Some(idx) = http_idx
            && next_match.is_none_or(|(cur, _)| idx < cur)
        {
            next_match = Some((idx, "http://"));
        }
        if let Some(idx) = https_idx
            && next_match.is_none_or(|(cur, _)| idx < cur)
        {
            next_match = Some((idx, "https://"));
        }

        let Some((rel_idx, kind)) = next_match else {
            spans.push(CommentSpan {
                range: offset..line.len(),
                token: CommentToken::Text(remainder),
            });
            break;
        };

        if rel_idx > 0 {
            spans.push(CommentSpan {
                range: offset..(offset + rel_idx),
                token: CommentToken::Text(&remainder[..rel_idx]),
            });
        }

        let token_start = offset + rel_idx;
        let match_str = &line[token_start..];

        if kind == ">>" && !match_str.starts_with(">>>") {
            let after_prefix = &match_str[2..];
            if let Some((target_key, consumed)) = parse_post_key_prefix(after_prefix) {
                let mut token_len = 2 + consumed;
                if let Some(after_op) = strip_quote_suffix(&match_str[token_len..], "(OP)") {
                    token_len = match_str.len() - after_op.len();
                }
                if let Some(after_you) = strip_quote_suffix(&match_str[token_len..], "(You)") {
                    token_len = match_str.len() - after_you.len();
                }
                let token_end = token_start + token_len;
                spans.push(CommentSpan {
                    range: token_start..token_end,
                    token: CommentToken::Quote {
                        text: &line[token_start..token_end],
                        target: QuoteTarget::Local(target_key),
                    },
                });
                offset = token_end;
                continue;
            }
        } else if kind == ">>>/" || match_str.starts_with(">>>/") {
            let end_len: usize = match_str
                .chars()
                .take_while(|c| {
                    !c.is_whitespace()
                        && *c != ')'
                        && *c != '['
                        && *c != ']'
                        && *c != '*'
                        && *c != '='
                        && *c != '"'
                        && *c != '\''
                })
                .map(|c| c.len_utf8())
                .sum();
            let token_text = &match_str[..end_len];
            if let Some(target) = parse_quote_target(token_text) {
                let token_end = token_start + end_len;
                spans.push(CommentSpan {
                    range: token_start..token_end,
                    token: CommentToken::Quote {
                        text: token_text,
                        target,
                    },
                });
                offset = token_end;
                continue;
            }
        } else if kind == "http://" || kind == "https://" {
            let end_len: usize = match_str
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '"' && *c != '\'')
                .map(|c| c.len_utf8())
                .sum();
            let mut raw_url = &match_str[..end_len];
            // Stop before inline closing BBCode/Markdown delimiters (`[/code]`, `[/spoiler]`,
            // trailing `**`, trailing `==`) while preserving IPv6 hosts (`http://[::1]/`) and
            // mid-URL `**`/`==` query strings (`https://example.com/a**b?x==y`).
            for close_tag in ["[/code]", "[/spoiler]"] {
                if let Some(pos) = find_ascii_ci(raw_url, close_tag) {
                    raw_url = &raw_url[..pos];
                }
            }
            while let Some(stripped) = raw_url
                .strip_suffix("**")
                .or_else(|| raw_url.strip_suffix("=="))
            {
                raw_url = stripped;
            }
            let clean_url = raw_url.trim_end_matches(['.', ',', ')', ']', ';', '"', '\'']);
            let clean_len = clean_url.len();
            if clean_len > 0 {
                let token_end = token_start + clean_len;
                spans.push(CommentSpan {
                    range: token_start..token_end,
                    token: CommentToken::Url {
                        text: &match_str[..clean_len],
                        url: clean_url.to_string(),
                    },
                });
                offset = token_end;
                continue;
            }
        }

        let advance = kind.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        let token_end = token_start + advance;
        spans.push(CommentSpan {
            range: token_start..token_end,
            token: CommentToken::Text(&match_str[..advance]),
        });
        offset = token_end;
    }

    spans
}

/// Tokenizes a single comment line into [`CommentToken`] segments.
pub fn tokenize_comment_line<'a>(line: &'a str) -> Vec<CommentToken<'a>> {
    tokenize_comment_spans(line)
        .into_iter()
        .map(|s| s.token)
        .collect()
}

/// Visual text style for `8chan.moe` (LynxChan + Aleph) and 4chan rich comment segments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RichCommentStyle {
    Normal,
    Greentext,
    Pinktext,
    Redtext,
    Spoiler,
    Code,
    DiceRoll,
}

/// A byte-indexed rich comment span combining interactive [`CommentToken`]s (`Quote`, `Url`)
/// with [`RichCommentStyle`] (`Greentext`, `Pinktext`, `Redtext`, `Spoiler`, `Code`, `DiceRoll`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichCommentSpan<'a> {
    pub range: std::ops::Range<usize>,
    pub style: RichCommentStyle,
    pub token: CommentToken<'a>,
}

fn find_ascii_ci(haystack: &str, needle_lower: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle_lower.as_bytes();
    if nb.is_empty() || hb.len() < nb.len() {
        return None;
    }
    for i in 0..=(hb.len() - nb.len()) {
        if haystack.is_char_boundary(i)
            && haystack.is_char_boundary(i + nb.len())
            && hb[i..i + nb.len()].eq_ignore_ascii_case(nb)
        {
            return Some(i);
        }
    }
    None
}

struct RichInterval {
    full: std::ops::Range<usize>,
    content: std::ops::Range<usize>,
    style: RichCommentStyle,
}

fn scan_inline_rich_intervals(
    line: &str,
    start_from: usize,
    url_ranges: &[std::ops::Range<usize>],
    in_multiline_code: &mut bool,
) -> Vec<RichInterval> {
    let mut intervals: Vec<RichInterval> = Vec::new();
    let mut i = start_from;
    let len = line.len();
    let dice_prefix = "🎲 [";

    'scan: while i < len {
        if !line.is_char_boundary(i) {
            i += 1;
            continue;
        }
        if let Some(u_range) = url_ranges.iter().find(|r| r.contains(&i)) {
            i = u_range.end.max(i + 1);
            continue;
        }
        let Some(rem) = line.get(i..) else {
            break;
        };

        // 1. `[code]...[/code]` (supports multi-line continuation across lines)
        if rem
            .get(..6)
            .is_some_and(|p| p.eq_ignore_ascii_case("[code]"))
            && let Some(body_rem) = rem.get(6..)
        {
            if let Some(rel_close) = find_ascii_ci(body_rem, "[/code]") {
                let content_start = i + 6;
                let content_end = content_start + rel_close;
                let end = content_end + 7;
                intervals.push(RichInterval {
                    full: i..end,
                    content: content_start..content_end,
                    style: RichCommentStyle::Code,
                });
                i = end;
                continue;
            }
            intervals.push(RichInterval {
                full: i..len,
                content: (i + 6)..len,
                style: RichCommentStyle::Code,
            });
            *in_multiline_code = true;
            break;
        }

        // 2. `[spoiler]...[/spoiler]`
        if rem
            .get(..9)
            .is_some_and(|p| p.eq_ignore_ascii_case("[spoiler]"))
            && let Some(body_rem) = rem.get(9..)
            && let Some(rel_close) = find_ascii_ci(body_rem, "[/spoiler]")
            && rel_close > 0
        {
            let content_start = i + 9;
            let content_end = content_start + rel_close;
            let end = content_end + 10;
            intervals.push(RichInterval {
                full: i..end,
                content: content_start..content_end,
                style: RichCommentStyle::Spoiler,
            });
            i = end;
            continue;
        }

        // 3. `**spoiler**` & 4. `==redtext==`
        for (delim, first_ch, style) in [
            ("**", '*', RichCommentStyle::Spoiler),
            ("==", '=', RichCommentStyle::Redtext),
        ] {
            if let Some(end) =
                find_symmetric_delimiter_end(rem, i, delim, first_ch, url_ranges)
            {
                let dlen = delim.len();
                intervals.push(RichInterval {
                    full: i..end,
                    content: (i + dlen)..(end - dlen),
                    style,
                });
                i = end;
                continue 'scan;
            }
        }

        // 5. Server-evaluated dice roll `🎲 [2d6+1 = 7 (2, 4)]`
        if let Some(after_dice) = rem.strip_prefix(dice_prefix)
            && let Some(close_rel) = after_dice.find(']')
            && close_rel > 0
        {
            let end = i + dice_prefix.len() + close_rel + 1;
            intervals.push(RichInterval {
                full: i..end,
                content: i..end,
                style: RichCommentStyle::DiceRoll,
            });
            i = end;
            continue;
        }

        // 6. Raw LynxChan dice syntax `/roll{2d6+1}`
        if rem
            .get(..6)
            .is_some_and(|p| p.eq_ignore_ascii_case("/roll{"))
            && let Some(close_rel) = rem.get(6..).and_then(|s| s.find('}'))
            && close_rel > 0
        {
            let end = i + 6 + close_rel + 1;
            intervals.push(RichInterval {
                full: i..end,
                content: i..end,
                style: RichCommentStyle::DiceRoll,
            });
            i = end;
            continue;
        }

        let step = rem.chars().next().map_or(1, char::len_utf8);
        i += step;
    }

    intervals
}

fn find_symmetric_delimiter_end(
    rem: &str,
    abs_start: usize,
    delim: &str,
    delim_ch: char,
    url_ranges: &[std::ops::Range<usize>],
) -> Option<usize> {
    let after_open = rem.strip_prefix(delim)?;
    if after_open.starts_with(delim_ch) {
        return None;
    }
    let dlen = delim.len();
    let mut search_rel = 0usize;
    while let Some(sub) = after_open.get(search_rel..) {
        let pos = sub.find(delim)?;
        let abs_close = abs_start + dlen + search_rel + pos;
        if url_ranges.iter().any(|r| r.contains(&abs_close)) {
            search_rel += pos + dlen;
            continue;
        }
        return (search_rel + pos > 0).then_some(abs_close + dlen);
    }
    None
}

/// Tokenizes a single cleaned comment line into byte-indexed [`RichCommentSpan`]s, tracking
/// multi-line `[code]...[/code]` blocks via `in_multiline_code` while preserving `>>quote` and
/// `http(s)://` URL hit-testing alongside `>greentext`, `<pinktext`, `==redtext==`,
/// `[spoiler]`/`**spoiler**`, `[code]`, and `/roll` dice results.
pub fn tokenize_rich_comment_line<'a>(
    line: &'a str,
    in_multiline_code: &mut bool,
) -> Vec<RichCommentSpan<'a>> {
    tokenize_rich_comment_line_inner(line, in_multiline_code, false)
}

/// Like [`tokenize_rich_comment_line`], but strips synthetic inline markup wrapper delimiters
/// (`[code]`/`[/code]`, `[spoiler]`/`[/spoiler]`, `**`, `==`) for display rendering.
pub fn tokenize_rich_comment_line_stripped<'a>(
    line: &'a str,
    in_multiline_code: &mut bool,
) -> Vec<RichCommentSpan<'a>> {
    tokenize_rich_comment_line_inner(line, in_multiline_code, true)
}

fn tokenize_rich_comment_line_inner<'a>(
    line: &'a str,
    in_multiline_code: &mut bool,
    strip_delimiters: bool,
) -> Vec<RichCommentSpan<'a>> {
    if line.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut scan_start = 0usize;

    if *in_multiline_code {
        if let Some(rel_close) = find_ascii_ci(line, "[/code]") {
            let close_end = rel_close + 7;
            let visible_end = if strip_delimiters { rel_close } else { close_end };
            if let Some(prefix) = line.get(..visible_end)
                && !prefix.is_empty()
            {
                out.push(RichCommentSpan {
                    range: 0..visible_end,
                    style: RichCommentStyle::Code,
                    token: CommentToken::Text(prefix),
                });
            }
            *in_multiline_code = false;
            scan_start = close_end;
            if scan_start >= line.len() {
                return out;
            }
        } else {
            out.push(RichCommentSpan {
                range: 0..line.len(),
                style: RichCommentStyle::Code,
                token: CommentToken::Text(line),
            });
            return out;
        }
    }

    let trimmed = line.get(scan_start..).unwrap_or("").trim();
    let base_style = if scan_start == 0 && trimmed.starts_with('>') && !trimmed.starts_with(">>") {
        RichCommentStyle::Greentext
    } else if scan_start == 0 && trimmed.starts_with('<') && !trimmed.starts_with("<<") {
        RichCommentStyle::Pinktext
    } else {
        RichCommentStyle::Normal
    };

    let tail = match line.get(scan_start..) {
        Some(t) if !t.is_empty() => t,
        _ => return out,
    };
    let base_spans: Vec<CommentSpan<'a>> = tokenize_comment_spans(tail)
        .into_iter()
        .map(|s| CommentSpan {
            range: (scan_start + s.range.start)..(scan_start + s.range.end),
            token: s.token,
        })
        .collect();

    let url_ranges: Vec<std::ops::Range<usize>> = base_spans
        .iter()
        .filter(|s| matches!(s.token, CommentToken::Url { .. }))
        .map(|s| s.range.clone())
        .collect();

    let rich_intervals =
        scan_inline_rich_intervals(line, scan_start, &url_ranges, in_multiline_code);

    for span in base_spans {
        match span.token {
            CommentToken::Quote { text, .. } | CommentToken::Url { text, .. }
                if strip_delimiters
                    && rich_intervals.iter().any(|iv| {
                        iv.style == RichCommentStyle::Spoiler
                            && iv.content.start <= span.range.start
                            && span.range.end <= iv.content.end
                    }) =>
            {
                if !text.is_empty() {
                    out.push(RichCommentSpan {
                        range: span.range,
                        style: RichCommentStyle::Spoiler,
                        token: CommentToken::Text(text),
                    });
                }
            }
            CommentToken::Quote { .. } | CommentToken::Url { .. } => {
                out.push(RichCommentSpan {
                    range: span.range,
                    style: base_style,
                    token: span.token,
                });
            }
            CommentToken::Text(_) => {
                let mut cur = span.range.start;
                let end = span.range.end;
                while cur < end {
                    if let Some(iv) = rich_intervals
                        .iter()
                        .find(|iv| iv.full.start <= cur && cur < iv.full.end)
                    {
                        let seg_end = iv.full.end.min(end);
                        let (vis_start, vis_end) = if strip_delimiters {
                            (cur.max(iv.content.start), seg_end.min(iv.content.end))
                        } else {
                            (cur, seg_end)
                        };
                        if vis_start < vis_end
                            && let Some(sub) = line.get(vis_start..vis_end)
                            && !sub.is_empty()
                        {
                            out.push(RichCommentSpan {
                                range: vis_start..vis_end,
                                style: iv.style,
                                token: CommentToken::Text(sub),
                            });
                        }
                        cur = seg_end;
                    } else {
                        let next_iv_start = rich_intervals
                            .iter()
                            .filter(|iv| iv.full.start > cur && iv.full.start < end)
                            .map(|iv| iv.full.start)
                            .min()
                            .unwrap_or(end);
                        if let Some(sub) = line.get(cur..next_iv_start)
                            && !sub.is_empty()
                        {
                            out.push(RichCommentSpan {
                                range: cur..next_iv_start,
                                style: base_style,
                                token: CommentToken::Text(sub),
                            });
                        }
                        cur = next_iv_start;
                    }
                }
            }
        }
    }

    out
}

/// Stateless single-line rich comment tokenizer (for per-line highlighters such as [`ChanLineHighlighter`]).
pub fn tokenize_rich_line<'a>(line: &'a str) -> Vec<RichCommentSpan<'a>> {
    let mut in_code = false;
    tokenize_rich_comment_line(line, &mut in_code)
}

/// Returns `true` when `board_code` has 4chan/LynxChan TeX `[math]`/`[eqn]` tags enabled
/// (`Board.math_tags == Some(1)`), falling back to `"sci"` when `boards` metadata is not yet cached.
pub fn board_has_math_tags(board_code: &str, boards: &[crate::model::api::Board]) -> bool {
    let trimmed = board_code.trim().trim_matches('/');
    if trimmed.is_empty() {
        return false;
    }
    let check_single = |code: &str| {
        if let Some(info) = boards
            .iter()
            .find(|b| b.board.trim_matches('/').eq_ignore_ascii_case(code))
        {
            return info.math_tags == Some(1);
        }
        code.eq_ignore_ascii_case("sci")
    };
    if trimmed.contains('+') {
        trimmed
            .split('+')
            .map(|s| s.trim().trim_matches('/'))
            .filter(|s| !s.is_empty())
            .any(check_single)
    } else {
        check_single(trimmed)
    }
}

/// Fast check for whether `text` contains a `[math]` or `[eqn]` opening tag (ASCII case-insensitive).
pub fn contains_math_or_eqn_tag(text: &str) -> bool {
    find_ascii_ci(text, "[math]").is_some() || find_ascii_ci(text, "[eqn]").is_some()
}

/// Fast check for whether a raw HTML or cleaned comment may contain rich inline markup whose
/// wrapper delimiters should be stripped/styled (`<s>`/`[spoiler]`/`**`, `<pre>`/`[code]`,
/// `==redtext==`, or LynxChan rich classes). Avoids false-matching `<span ...>` on `<s`.
pub fn contains_rich_inline_markup(raw_or_clean: &str) -> bool {
    if raw_or_clean.contains("**")
        || raw_or_clean.contains("==")
        || raw_or_clean.contains("redText")
        || raw_or_clean.contains("inlineCode")
        || raw_or_clean.contains("blockCode")
        || find_ascii_ci(raw_or_clean, "[code]").is_some()
        || find_ascii_ci(raw_or_clean, "[spoiler]").is_some()
        || find_ascii_ci(raw_or_clean, "<pre").is_some()
        || find_ascii_ci(raw_or_clean, "spoiler").is_some()
    {
        return true;
    }
    let bytes = raw_or_clean.as_bytes();
    for (idx, w) in bytes.windows(3).enumerate() {
        if w[0] == b'<'
            && w[1].eq_ignore_ascii_case(&b's')
            && (w[2] == b'>' || w[2].is_ascii_whitespace())
        {
            let _ = idx;
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum MathSplitSegment<'a> {
    Plain(&'a str),
    Math { raw: &'a str, is_display: bool },
}

/// Splits `text` into plain segments and closed `[math]...[/math]` / `[eqn]...[/eqn]` tags,
/// skipping any tags inside `[code]...[/code]` blocks and leaving unclosed tags literal.
fn split_math_segments(text: &str, respect_code_blocks: bool) -> Vec<MathSplitSegment<'_>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut plain_start = 0usize;
    let len = text.len();

    while i < len {
        if !text.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let Some(rem) = text.get(i..) else {
            break;
        };

        // Skip `[code]...[/code]` regions verbatim so TeX inside code blocks stays literal.
        if respect_code_blocks
            && rem
                .get(..6)
                .is_some_and(|p| p.eq_ignore_ascii_case("[code]"))
            && let Some(body_rem) = rem.get(6..)
        {
            if let Some(rel_close) = find_ascii_ci(body_rem, "[/code]") {
                i = i + 6 + rel_close + 7;
                continue;
            }
            // Unclosed `[code]` runs to end of text.
            break;
        }

        // `[math]...[/math]`
        if rem
            .get(..6)
            .is_some_and(|p| p.eq_ignore_ascii_case("[math]"))
            && let Some(body_rem) = rem.get(6..)
            && let Some(rel_close) = find_ascii_ci(body_rem, "[/math]")
        {
            if plain_start < i
                && let Some(p) = text.get(plain_start..i)
                && !p.is_empty()
            {
                out.push(MathSplitSegment::Plain(p));
            }
            if let Some(raw) = body_rem.get(..rel_close) {
                out.push(MathSplitSegment::Math {
                    raw,
                    is_display: false,
                });
            }
            i = i + 6 + rel_close + 7;
            plain_start = i;
            continue;
        }

        // `[eqn]...[/eqn]`
        if rem
            .get(..5)
            .is_some_and(|p| p.eq_ignore_ascii_case("[eqn]"))
            && let Some(body_rem) = rem.get(5..)
            && let Some(rel_close) = find_ascii_ci(body_rem, "[/eqn]")
        {
            if plain_start < i
                && let Some(p) = text.get(plain_start..i)
                && !p.is_empty()
            {
                out.push(MathSplitSegment::Plain(p));
            }
            if let Some(raw) = body_rem.get(..rel_close) {
                out.push(MathSplitSegment::Math {
                    raw,
                    is_display: true,
                });
            }
            i = i + 5 + rel_close + 6;
            plain_start = i;
            continue;
        }

        let step = rem.chars().next().map_or(1, char::len_utf8);
        i += step;
    }

    if plain_start < len
        && let Some(tail) = text.get(plain_start..len)
        && !tail.is_empty()
    {
        out.push(MathSplitSegment::Plain(tail));
    }
    out
}

/// Replaces closed `[math]...[/math]` and `[eqn]...[/eqn]` tags (outside `[code]...[/code]`)
/// with their Unicode-formatted representation for catalog tiles, board previews, and search.
pub fn format_math_tags_plain(clean: &str) -> String {
    if !contains_math_or_eqn_tag(clean) {
        return clean.to_string();
    }
    let mut out = String::with_capacity(clean.len());
    for seg in split_math_segments(clean, true) {
        match seg {
            MathSplitSegment::Plain(p) => out.push_str(p),
            MathSplitSegment::Math { raw, is_display } => {
                let fmt = scry_plugin_sdk::format_latex_to_unicode(raw, is_display);
                out.push_str(&fmt.text);
            }
        }
    }
    out
}

/// Converts an HTML-cleaned (and optionally `(You)`-annotated) imageboard comment into domain-neutral
/// [`scry_core::RichTextSpan<QuoteTarget>`]s, overlaying optional UTF-8 byte `match_ranges` cleanly
/// across syntax, quote, and URL boundaries.
pub fn build_comment_rich_spans(
    annotated_clean: &str,
    match_ranges: &[std::ops::Range<usize>],
) -> Vec<scry_core::RichTextSpan<QuoteTarget>> {
    build_comment_rich_spans_with_math(annotated_clean, match_ranges, false)
}

/// Like [`build_comment_rich_spans`], with optional `math_tags` (`[math]` / `[eqn]`) formatting
/// and an optional [`scry_plugin_sdk::CompiledTextMatcher`] evaluated against the **rendered** span text
/// so in-page search highlights align accurately even when LaTeX macros shorten into Unicode.
pub fn build_comment_rich_spans_with_matcher(
    annotated_clean: &str,
    matcher: Option<&scry_plugin_sdk::CompiledTextMatcher>,
    enable_math_tags: bool,
) -> Vec<scry_core::RichTextSpan<QuoteTarget>> {
    let spans = build_comment_rich_spans_with_math(annotated_clean, &[], enable_math_tags);
    let Some(m) = matcher else {
        return spans;
    };
    let rendered_full: String = spans.iter().map(|s| s.text.as_str()).collect();
    let ranges = m.find_ranges(&rendered_full);
    if ranges.is_empty() {
        spans
    } else {
        scry_core::split_spans_with_match_ranges(spans, &ranges)
    }
}

/// Converts an HTML-cleaned comment into [`scry_core::RichTextSpan<QuoteTarget>`]s, optionally
/// parsing `[math]...[/math]` (`MathInline`) and `[eqn]...[/eqn]` (`MathBlock`) when `enable_math_tags`
/// is `true`.
pub fn build_comment_rich_spans_with_math(
    annotated_clean: &str,
    match_ranges: &[std::ops::Range<usize>],
    enable_math_tags: bool,
) -> Vec<scry_core::RichTextSpan<QuoteTarget>> {
    use scry_core::{RichTextSpan, RichTextStyle, split_spans_with_match_ranges};

    let parse_math = enable_math_tags && contains_math_or_eqn_tag(annotated_clean);
    let mut spans: Vec<RichTextSpan<QuoteTarget>> = Vec::new();
    let mut in_multiline_code = false;

    let push_lines_into = |chunk: &str,
                           in_code: &mut bool,
                           spans: &mut Vec<RichTextSpan<QuoteTarget>>| {
        for (line_idx, line) in chunk.split('\n').enumerate() {
            if line_idx > 0 {
                spans.push(RichTextSpan::plain("\n"));
            }
            if line.is_empty() {
                continue;
            }
            for rspan in tokenize_rich_comment_line_inner(line, in_code, true) {
                match rspan.token {
                    CommentToken::Text(txt) => {
                        if txt.is_empty() {
                            continue;
                        }
                        if parse_math && rspan.style == RichCommentStyle::Spoiler {
                            let formatted = format_math_tags_plain(txt);
                            spans.push(RichTextSpan::styled(
                                formatted,
                                RichTextStyle::Spoiler { revealed: false },
                            ));
                        } else if parse_math
                            && rspan.style != RichCommentStyle::Code
                            && contains_math_or_eqn_tag(txt)
                        {
                            let base_style = match rspan.style {
                                RichCommentStyle::Normal => RichTextStyle::Plain,
                                RichCommentStyle::Greentext => RichTextStyle::Quote,
                                RichCommentStyle::Pinktext => RichTextStyle::PinkQuote,
                                RichCommentStyle::Redtext => RichTextStyle::Danger,
                                RichCommentStyle::Spoiler => {
                                    RichTextStyle::Spoiler { revealed: false }
                                }
                                RichCommentStyle::Code => RichTextStyle::InlineCode,
                                RichCommentStyle::DiceRoll => RichTextStyle::Callout,
                            };
                            for seg in split_math_segments(txt, false) {
                                match seg {
                                    MathSplitSegment::Plain(p) if !p.is_empty() => {
                                        spans.push(RichTextSpan::styled(p, base_style));
                                    }
                                    MathSplitSegment::Math { raw, is_display } => {
                                        let fmt =
                                            scry_plugin_sdk::format_latex_to_unicode(raw, is_display);
                                        if !fmt.text.is_empty() {
                                            spans.push(RichTextSpan::math(
                                                fmt.text,
                                                is_display,
                                                fmt.boxed,
                                            ));
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        } else {
                            let style = match rspan.style {
                                RichCommentStyle::Normal => RichTextStyle::Plain,
                                RichCommentStyle::Greentext => RichTextStyle::Quote,
                                RichCommentStyle::Pinktext => RichTextStyle::PinkQuote,
                                RichCommentStyle::Redtext => RichTextStyle::Danger,
                                RichCommentStyle::Spoiler => {
                                    RichTextStyle::Spoiler { revealed: false }
                                }
                                RichCommentStyle::Code => RichTextStyle::InlineCode,
                                RichCommentStyle::DiceRoll => RichTextStyle::Callout,
                            };
                            spans.push(RichTextSpan::styled(txt, style));
                        }
                    }
                    CommentToken::Quote { text, target } => {
                        if !text.is_empty() {
                            let style = if is_you_quote_text(text) {
                                RichTextStyle::AccentOrange
                            } else {
                                RichTextStyle::QuoteLink
                            };
                            spans.push(
                                RichTextSpan::link(text, target)
                                    .with_style(style)
                                    .with_underline(true),
                            );
                        }
                    }
                    CommentToken::Url { text, url } => {
                        if !text.is_empty() {
                            spans.push(
                                RichTextSpan::link(text, QuoteTarget::Url(url))
                                    .with_style(RichTextStyle::Accent)
                                    .with_underline(true),
                            );
                        }
                    }
                }
            }
        }
    };

    if parse_math && find_ascii_ci(annotated_clean, "[eqn]").is_some() {
        // Split top-level `[eqn]...[/eqn]` (including multi-line equations) outside `[code]`
        // and `[spoiler]` blocks; single-line `[math]` and `[eqn]` inside spoilers are handled
        // inside `push_lines_into`.
        let mut cursor = 0usize;
        let len = annotated_clean.len();
        let mut plain_start = 0usize;
        while cursor < len {
            if !annotated_clean.is_char_boundary(cursor) {
                cursor += 1;
                continue;
            }
            let Some(rem) = annotated_clean.get(cursor..) else {
                break;
            };
            if rem
                .get(..6)
                .is_some_and(|p| p.eq_ignore_ascii_case("[code]"))
                && let Some(body_rem) = rem.get(6..)
            {
                if let Some(rel_close) = find_ascii_ci(body_rem, "[/code]") {
                    cursor = cursor + 6 + rel_close + 7;
                    continue;
                }
                break;
            }
            if rem
                .get(..9)
                .is_some_and(|p| p.eq_ignore_ascii_case("[spoiler]"))
                && let Some(body_rem) = rem.get(9..)
                && let Some(rel_close) = find_ascii_ci(body_rem, "[/spoiler]")
            {
                cursor = cursor + 9 + rel_close + 10;
                continue;
            }
            if let Some(body_rem) = rem.strip_prefix("**")
                && let Some(rel_close) = body_rem.find("**")
                && !body_rem[..rel_close].contains('\n')
            {
                cursor = cursor + 2 + rel_close + 2;
                continue;
            }
            if rem
                .get(..5)
                .is_some_and(|p| p.eq_ignore_ascii_case("[eqn]"))
                && let Some(body_rem) = rem.get(5..)
                && let Some(rel_close) = find_ascii_ci(body_rem, "[/eqn]")
            {
                if plain_start < cursor
                    && let Some(chunk) = annotated_clean.get(plain_start..cursor)
                {
                    push_lines_into(chunk, &mut in_multiline_code, &mut spans);
                }
                if let Some(raw) = body_rem.get(..rel_close) {
                    let fmt = scry_plugin_sdk::format_latex_to_unicode(raw, true);
                    if !fmt.text.is_empty() {
                        spans.push(RichTextSpan::math(fmt.text, true, fmt.boxed));
                    }
                }
                cursor = cursor + 5 + rel_close + 6;
                plain_start = cursor;
                continue;
            }
            let step = rem.chars().next().map_or(1, char::len_utf8);
            cursor += step;
        }
        if plain_start < len
            && let Some(tail) = annotated_clean.get(plain_start..len)
        {
            push_lines_into(tail, &mut in_multiline_code, &mut spans);
        }
    } else {
        push_lines_into(annotated_clean, &mut in_multiline_code, &mut spans);
    }

    split_spans_with_match_ranges(spans, match_ranges)
}

/// Extracts the link or quote target at a given character column in a line of text.
pub fn quote_target_at_col(line: &str, col: usize) -> Option<QuoteTarget> {
    if line.is_empty() {
        return None;
    }

    // Check character boundary
    let mut char_indices = line.char_indices();
    let (byte_idx, target_char) = match char_indices.nth(col) {
        Some((b, ch)) => (b, ch),
        None => return None,
    };

    for span in tokenize_comment_spans(line) {
        if span.range.contains(&byte_idx) {
            match span.token {
                CommentToken::Quote { target, .. } => return Some(target),
                CommentToken::Url { url, .. } => return Some(QuoteTarget::Url(url)),
                CommentToken::Text(_) => break,
            }
        }
    }

    if target_char.is_whitespace() {
        return None;
    }

    // Fallback to word-boundary check (e.g. clicking outer punctuation around a quote token)
    let before = &line[..byte_idx];
    let start_byte = before
        .rfind(char::is_whitespace)
        .and_then(|idx| before[idx..].chars().next().map(|c| idx + c.len_utf8()))
        .unwrap_or(0);

    let after = &line[byte_idx..];
    let end_byte = after
        .find(char::is_whitespace)
        .map(|idx| byte_idx + idx)
        .unwrap_or(line.len());

    let word = &line[start_byte..end_byte];
    parse_quote_target(word)
}

/// Parses a potential quote token or URL link (e.g. `>>123456`, `>>>/g/110111460`, or `https://example.com`).
pub fn parse_quote_target(text: &str) -> Option<QuoteTarget> {
    let s = text.trim().trim_start_matches(['(', '[', '"', '\'']);
    if let Some(remainder) = s.strip_prefix(">>>/") {
        let clean_rem = remainder.trim_end_matches([')', ']', '.', ',', '!', '?', ';', ':', '"', '\'']);
        let trimmed_remainder = clean_rem.trim_end_matches('/');
        let parts: Vec<&str> = trimmed_remainder.split('/').collect();
        if parts.is_empty() || parts[0].is_empty() {
            return None;
        }
        let board = parts[0].to_string();
        if parts.len() > 1 && !parts[1].is_empty() {
            let thread_part = parts[1];
            if let Some((t_str, p_str)) = thread_part.split_once("#p") {
                if let Ok(t_no) = t_str.parse::<u64>() {
                    let p_no = p_str.parse::<u64>().ok();
                    return Some(QuoteTarget::CrossThread {
                        board_code: board,
                        thread_no: t_no,
                        post_no: p_no,
                    });
                }
            } else if let Ok(t_no) = thread_part.parse::<u64>() {
                return Some(QuoteTarget::CrossThread {
                    board_code: board,
                    thread_no: t_no,
                    post_no: None,
                });
            }
        }
        return Some(QuoteTarget::CrossBoard(board));
    } else if let Some(remainder) = s.strip_prefix(">>") {
        if let Some((key, _)) = parse_post_key_prefix(remainder) {
            return Some(QuoteTarget::Local(key));
        }
    } else if s.starts_with("http://") || s.starts_with("https://") {
        // Strip common trailing punctuation (e.g., periods, commas, closing parens/brackets)
        let clean_url = s.trim_end_matches(['.', ',', ')', ']', ';', '"', '\'']);
        if !clean_url.is_empty() {
            return Some(QuoteTarget::Url(clean_url.to_string()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_comment_preserves_br_newlines() {
        let post = Post {
            com: Some("Line 1<br>Line 2<br/>Line 3<br />Line 4 &gt;&gt;123456".to_string()),
            ..Default::default()
        };
        let cleaned = post.clean_comment();
        assert_eq!(cleaned, "Line 1\nLine 2\nLine 3\nLine 4 >>123456");
    }

    #[test]
    fn test_annotate_quote_references_op_and_you_and_tokenization() {
        let mut you = std::collections::HashMap::new();
        you.insert(12010099, "pw".to_string());

        let raw = ">>12010084\n>>12010099\n>>12010085\n>>>/g/12010084";
        let annotated = annotate_quote_references(raw, &you, Some(12010084));
        assert_eq!(
            annotated,
            ">>12010084\u{00A0}(OP)\n>>12010099\u{00A0}(You)\n>>12010085\n>>>/g/12010084"
        );
        // Idempotent when called a second time.
        assert_eq!(
            annotate_quote_references(&annotated, &you, Some(12010084)),
            annotated
        );

        // When OP is also (You), both suffixes appear in canonical `(OP) (You)` order with NBSP.
        you.insert(12010084, "pw".to_string());
        let both = annotate_quote_references(">>12010084", &you, Some(12010084));
        assert_eq!(both, ">>12010084\u{00A0}(OP)\u{00A0}(You)");
        assert_eq!(
            annotate_quote_references(&both, &you, Some(12010084)),
            ">>12010084\u{00A0}(OP)\u{00A0}(You)"
        );

        // Tokenizer captures both NBSP and ASCII-space `(OP)` / `(OP) (You)` as single Quote tokens.
        let op_spans = tokenize_comment_spans("See >>12010084\u{00A0}(OP) here");
        assert!(op_spans.iter().any(|s| {
            s.token
                == CommentToken::Quote {
                    text: ">>12010084\u{00A0}(OP)",
                    target: QuoteTarget::Local(12010084),
                }
        }));
        let both_spans = tokenize_comment_spans("See >>12010084\u{00A0}(OP)\u{00A0}(You) here");
        assert!(both_spans.iter().any(|s| {
            s.token
                == CommentToken::Quote {
                    text: ">>12010084\u{00A0}(OP)\u{00A0}(You)",
                    target: QuoteTarget::Local(12010084),
                }
        }));

        // Rich spans color `(OP)` as QuoteLink and `(OP) (You)` as AccentOrange, both underlined.
        let rich_op = build_comment_rich_spans(">>12010084\u{00A0}(OP)", &[]);
        assert!(rich_op.iter().any(|s| {
            s.text == ">>12010084\u{00A0}(OP)"
                && s.style == scry_core::RichTextStyle::QuoteLink
                && s.underline
                && s.link == Some(QuoteTarget::Local(12010084))
        }));
        let rich_both = build_comment_rich_spans(">>12010084\u{00A0}(OP)\u{00A0}(You)", &[]);
        assert!(rich_both.iter().any(|s| {
            s.text == ">>12010084\u{00A0}(OP)\u{00A0}(You)"
                && s.style == scry_core::RichTextStyle::AccentOrange
                && s.underline
                && s.link == Some(QuoteTarget::Local(12010084))
        }));

        // FoolFuuka ArchiveSubpost quotes (`>>12010084,1`) must NEVER be mangled into `>>12010084 (OP),1`.
        assert_eq!(
            annotate_quote_references("Reply to >>12010084,1 ghost", &you, Some(12010084)),
            "Reply to >>12010084,1 ghost"
        );

        // Clicking directly on the NBSP inside `>>12010084\u{00A0}(OP)` or `>>12010084\u{00A0}(OP)\u{00A0}(You)` resolves the quote target.
        let op_line = "See >>12010084\u{00A0}(OP) here";
        let op_space_col = op_line.chars().position(|c| c == '\u{00A0}').unwrap();
        assert_eq!(
            quote_target_at_col(op_line, op_space_col),
            Some(QuoteTarget::Local(12010084))
        );
        let both_line = "See >>12010084\u{00A0}(OP)\u{00A0}(You) here";
        let both_space_col = both_line
            .char_indices()
            .enumerate()
            .filter_map(|(ci, (_, ch))| (ch == '\u{00A0}').then_some(ci))
            .nth(1)
            .unwrap();
        assert_eq!(
            quote_target_at_col(both_line, both_space_col),
            Some(QuoteTarget::Local(12010084))
        );
    }

    #[test]
    fn test_tokenize_comment_spans_and_hit_test() {
        let line = "Check >>123456 (You) and >>>/g/999#p1000 or https://4chan.org/test!";
        let spans = tokenize_comment_spans(line);
        assert!(spans.iter().any(|s| {
            s.token
                == CommentToken::Quote {
                    text: ">>123456 (You)",
                    target: QuoteTarget::Local(123456),
                }
                && &line[s.range.clone()] == ">>123456 (You)"
        }));
        assert!(spans.iter().any(|s| {
            s.token
                == CommentToken::Quote {
                    text: ">>>/g/999#p1000",
                    target: QuoteTarget::CrossThread {
                        board_code: "g".to_string(),
                        thread_no: 999,
                        post_no: Some(1000),
                    },
                }
                && &line[s.range.clone()] == ">>>/g/999#p1000"
        }));
        assert!(spans.iter().any(|s| {
            s.token
                == CommentToken::Url {
                    text: "https://4chan.org/test!",
                    url: "https://4chan.org/test!".to_string(),
                }
                || (matches!(&s.token, CommentToken::Url { url, .. } if url == "https://4chan.org/test!")
                    && &line[s.range.clone()] == "https://4chan.org/test!")
        }));

        assert_eq!(quote_target_at_col(line, 8), Some(QuoteTarget::Local(123456)));
        assert_eq!(
            quote_target_at_col(line, 28),
            Some(QuoteTarget::CrossThread {
                board_code: "g".to_string(),
                thread_no: 999,
                post_no: Some(1000),
            })
        );
        assert_eq!(
            quote_target_at_col(line, 48),
            Some(QuoteTarget::Url("https://4chan.org/test!".to_string()))
        );
    }

    #[test]
    fn test_thread_prewarmed_index_find_post_subposts_replies_serde_and_merge_parity() {
        let sub1_key = encode_archive_subpost_key(101, 1);
        let orphan_sub_key = encode_archive_subpost_key(777, 1);

        let unwarmed = Thread::new(vec![
            Post {
                no: 100,
                subnum: 0,
                resto: 0,
                time: 1_700_000_000,
                com: Some("&gt;&gt;100 OP self-quote ignored".to_string()),
                ..Default::default()
            },
            Post {
                no: 101,
                subnum: 0,
                resto: 100,
                time: 1_700_000_010,
                com: Some("&gt;&gt;100 &gt;&gt;100 duplicate quote to OP".to_string()),
                ..Default::default()
            },
            Post {
                no: 101,
                subnum: 1,
                resto: 100,
                time: 1_700_000_015,
                com: Some(">>100 >>101 >>101,1 archive subpost".to_string()),
                ..Default::default()
            },
            Post {
                no: 102,
                subnum: 0,
                resto: 100,
                time: 1_700_000_020,
                com: Some("&gt;&gt;101,1 &gt;&gt;100 reply to subpost and OP".to_string()),
                ..Default::default()
            },
            Post {
                no: 777,
                subnum: 1,
                resto: 100,
                time: 1_700_000_025,
                com: Some(">>102 subpost without subnum=0 parent".to_string()),
                ..Default::default()
            },
        ]);

        assert!(!unwarmed.is_index_warmed());

        let thread = unwarmed.clone();
        thread.warm_index();
        assert!(thread.is_index_warmed());
        assert_eq!(thread, unwarmed, "warm_index must preserve PartialEq with unwarmed Thread");

        let cloned_warm = thread.clone();
        assert!(cloned_warm.is_index_warmed(), "Clone of warmed Thread must retain warmed index");

        // O(1) find_post parity for main posts and ArchiveSubposts
        assert_eq!(thread.find_post(100).map(|p| (p.no, p.subnum)), Some((100, 0)));
        assert_eq!(thread.find_post(101).map(|p| (p.no, p.subnum)), Some((101, 0)));
        assert_eq!(thread.find_post(sub1_key).map(|p| (p.no, p.subnum)), Some((101, 1)));
        assert_eq!(thread.find_post(777), None, "subnum > 0 post must not match bare parent no");
        assert_eq!(thread.find_post(orphan_sub_key).map(|p| (p.no, p.subnum)), Some((777, 1)));
        assert_eq!(thread.find_post(999_999), None);

        // O(1) replies_to parity (order preserved, deduplicated, self-replies excluded)
        assert_eq!(thread.replies_to(100), vec![101, sub1_key, 102]);
        assert_eq!(thread.replies_to(101), vec![sub1_key]);
        assert_eq!(thread.replies_to(sub1_key), vec![102]);
        assert_eq!(thread.replies_to(102), vec![orphan_sub_key]);
        assert!(thread.replies_to(999_999).is_empty());

        // Serde roundtrip omits index fields and preserves equality + lookup results
        let json = serde_json::to_string(&thread).expect("serialize thread");
        assert!(!json.contains("index"), "serialized Thread JSON must not leak transient index");
        let roundtripped: Thread = serde_json::from_str(&json).expect("deserialize thread");
        assert!(!roundtripped.is_index_warmed());
        assert_eq!(roundtripped, thread);
        assert_eq!(roundtripped.replies_to(100), vec![101, sub1_key, 102]);
        assert_eq!(roundtripped.find_post(sub1_key).map(|p| (p.no, p.subnum)), Some((101, 1)));

        // merge_with_remote rebuilds/updates index (102 becomes GhostPost, 103 added quoting 101)
        let remote = Thread::new(vec![
            unwarmed.posts[0].clone(),
            unwarmed.posts[1].clone(),
            Post {
                no: 103,
                subnum: 0,
                resto: 100,
                time: 1_700_000_030,
                com: Some("&gt;&gt;101 new remote reply".to_string()),
                ..Default::default()
            },
        ]);
        let mut merged = thread.merge_with_remote(&remote);
        assert!(merged.find_post(102).is_some_and(|p| p.is_deleted()));
        assert_eq!(merged.find_post(103).map(|p| p.no), Some(103));
        assert_eq!(merged.replies_to(101), vec![sub1_key, 103]);

        // Direct in-place post mutation invalidates stale index automatically
        merged.warm_index();
        merged.posts.push(Post {
            no: 104,
            subnum: 0,
            resto: 100,
            time: 1_700_000_040,
            com: Some("&gt;&gt;103 pushed directly".to_string()),
            ..Default::default()
        });
        assert_eq!(merged.find_post(104).map(|p| p.no), Some(104));
        assert_eq!(merged.replies_to(103), vec![104]);

        // O(1) throughput check on 1,500-post thread (would take seconds with O(N^2) HTML scanning)
        let mut large_posts = Vec::with_capacity(1500);
        for i in 0..1500_u64 {
            let no = 500_000 + i;
            let com = if i == 0 {
                "OP of large thread".to_string()
            } else {
                format!("&gt;&gt;500000 &gt;&gt;{} body line {}", 500_000 + (i / 2), i)
            };
            large_posts.push(Post {
                no,
                resto: if i == 0 { 0 } else { 500_000 },
                time: 1_700_000_000 + i,
                com: Some(com),
                ..Default::default()
            });
        }
        let large_thread = Thread::new(large_posts);
        large_thread.warm_index();
        let t0 = std::time::Instant::now();
        for i in 0..2000_u64 {
            let target = 500_000 + (i % 1500);
            assert!(large_thread.find_post(target).is_some());
            let _ = large_thread.replies_to(target);
        }
        let elapsed = t0.elapsed();
        assert!(
            elapsed.as_millis() < 500,
            "2,000 O(1) find_post + replies_to lookups took {:?} (expected < 500ms)",
            elapsed
        );
    }

    #[test]
    fn test_thread_index_invalidates_on_equal_length_middle_post_edit() {
        let mut thread = Thread::new(vec![
            Post {
                no: 100,
                resto: 0,
                time: 1_700_000_000,
                com: Some("OP".to_string()),
                ..Default::default()
            },
            Post {
                no: 200,
                resto: 100,
                time: 1_700_000_010,
                com: Some(">>101".to_string()),
                ..Default::default()
            },
            Post {
                no: 101,
                resto: 100,
                time: 1_700_000_020,
                com: Some("target A".to_string()),
                ..Default::default()
            },
            Post {
                no: 102,
                resto: 100,
                time: 1_700_000_030,
                com: Some("target B".to_string()),
                ..Default::default()
            },
            Post {
                no: 103,
                resto: 100,
                time: 1_700_000_040,
                com: Some("tail".to_string()),
                ..Default::default()
            },
        ]);

        thread.warm_index();
        assert!(thread.is_index_warmed());
        assert_eq!(thread.replies_to(101), vec![200]);
        assert!(thread.replies_to(102).is_empty());

        // Mutate non-sampled index 1 (`posts[1]`, neither 0, len/2=2, nor len-1=4) with equal byte length (`">>101"` -> `">>102"`).
        thread.posts[1].com = Some(">>102".to_string());
        assert!(
            !thread.is_index_warmed(),
            "Equal-length comment edit on non-boundary post must invalidate ThreadIndex"
        );
        assert!(
            thread.replies_to(101).is_empty(),
            "Old backlink target >>101 must be cleared immediately after in-place comment edit"
        );
        assert_eq!(
            thread.replies_to(102),
            vec![200],
            "New backlink target >>102 must resolve immediately after in-place comment edit"
        );

        // Mutate post number in place on non-boundary post and verify find_post updates immediately.
        thread.warm_index();
        thread.posts[1].no = 205;
        assert_eq!(thread.find_post(200), None);
        assert_eq!(thread.find_post(205).map(|p| p.no), Some(205));
        assert_eq!(thread.replies_to(102), vec![205]);
    }

    #[test]
    fn clean_html_comment_preserves_4chan_spoiler_s_and_prettyprint_pre_code_tags() {
        let raw = concat!(
            "<span class=\"quote\">&gt;greentext</span><br>",
            "Ending: <s>Darth Vader is Luke&#039;s father<br>second spoiler line</s><br>",
            "<pre class=\"prettyprint\"><span class=\"kwd\">fn</span> main() {<br>    println!(&quot;hi&quot;);<br>}</pre>"
        );
        let cleaned = clean_html_comment(raw);
        let lines: Vec<&str> = cleaned.lines().collect();
        assert_eq!(lines[0], ">greentext");
        assert_eq!(lines[1], "Ending: [spoiler]Darth Vader is Luke's father[/spoiler]");
        assert_eq!(lines[2], "[spoiler]second spoiler line[/spoiler]");
        assert_eq!(lines[3], "[code]fn main() {[/code]");
        assert_eq!(lines[4], "[code]    println!(\"hi\");[/code]");
        assert_eq!(lines[5], "[code]}[/code]");

        let mut in_code = false;
        let spans_l1 = tokenize_rich_comment_line(lines[1], &mut in_code);
        assert!(
            spans_l1.iter().any(|s| {
                s.style == RichCommentStyle::Spoiler
                    && lines[1][s.range.clone()].contains("Darth Vader")
            }),
            "4chan <s> tag must produce RichCommentStyle::Spoiler span: {spans_l1:?}"
        );
        let spans_l2 = tokenize_rich_comment_line(lines[2], &mut in_code);
        assert!(
            spans_l2.iter().any(|s| {
                s.style == RichCommentStyle::Spoiler
                    && lines[2][s.range.clone()].contains("second spoiler line")
            }),
            "multi-line 4chan <s> tag must produce Spoiler span on each line: {spans_l2:?}"
        );
        let spans_l3 = tokenize_rich_comment_line(lines[3], &mut in_code);
        assert!(
            spans_l3.iter().any(|s| {
                s.style == RichCommentStyle::Code
                    && lines[3][s.range.clone()].contains("fn main()")
            }),
            "4chan <pre class=\"prettyprint\"> tag must produce RichCommentStyle::Code span: {spans_l3:?}"
        );
    }

    #[test]
    fn sci_thread_17114716_post_17115146_renders_math_and_eqn_tags_while_preserving_raw_copy() {
        let raw_html = "Assume [math]I_0[/math] and let [math]x \\in \\mathbb{N}[/math] with [math]\\mathcal{U}_0 = U(\\emptyset)[/math], [math]\\mathrm{crit}(j) &gt; \\mathrm{rank}(x)[/math], and [math]M = B(10^{100}, 10^{100})[/math].<br>[eqn](\\mathcal{U}_x, \\in) \\models^x \\exists! v \\in \\omega,\\, \\phi(v) \\quad \\text{and} \\quad (\\mathcal{U}_x, \\in) \\models^x \\phi(\\overline{n}).[/eqn]<br>[eqn]F(x) = 1 + \\max\\bigl(0 \\cup D(x)\\bigr).[/eqn]<br>[eqn]\\boxed{\\mathfrak{N}_{\\Omega} = B(M, M).}[/eqn]";

        // Copy post text (`y`) reads `clean_html_comment` and must preserve raw LaTeX verbatim.
        let clean = clean_html_comment(raw_html);
        assert!(clean.contains("[math]I_0[/math]"));
        assert!(clean.contains("[eqn]\\boxed{\\mathfrak{N}_{\\Omega} = B(M, M).}[/eqn]"));
        assert!(clean.contains("\\mathrm{crit}(j) > \\mathrm{rank}(x)"));

        // On `/sci/` (`enable_math_tags = true`), tags render as `MathInline` and `MathBlock`.
        let spans = build_comment_rich_spans_with_math(&clean, &[], true);
        let inline_texts: Vec<&str> = spans
            .iter()
            .filter(|s| s.style == scry_core::RichTextStyle::MathInline)
            .map(|s| s.text.as_str())
            .collect();
        assert_eq!(inline_texts.len(), 5, "expected 5 MathInline spans: {inline_texts:?}");
        assert!(inline_texts[0].contains("I₀"), "got: {:?}", inline_texts[0]);
        assert!(inline_texts[1].contains("∈") && inline_texts[1].contains("ℕ"), "got: {:?}", inline_texts[1]);
        assert!(inline_texts[2].contains("𝒰") && inline_texts[2].contains("∅"), "got: {:?}", inline_texts[2]);
        assert!(inline_texts[3].contains("crit(j) > rank(x)"), "got: {:?}", inline_texts[3]);

        let unboxed_blocks: Vec<&str> = spans
            .iter()
            .filter(|s| s.style == scry_core::RichTextStyle::MathBlock { boxed: false })
            .map(|s| s.text.as_str())
            .collect();
        assert_eq!(unboxed_blocks.len(), 2, "expected 2 unboxed MathBlock spans: {unboxed_blocks:?}");
        assert!(
            unboxed_blocks[0].contains("⊨")
                && unboxed_blocks[0].contains("∃!")
                && unboxed_blocks[0].contains("ω")
                && unboxed_blocks[0].contains("and"),
            "got: {:?}",
            unboxed_blocks[0]
        );
        assert!(
            unboxed_blocks[1].contains("F(x) = 1 + max(0 ∪ D(x))."),
            "got: {:?}",
            unboxed_blocks[1]
        );

        let boxed_blocks: Vec<&str> = spans
            .iter()
            .filter(|s| s.style == scry_core::RichTextStyle::MathBlock { boxed: true })
            .map(|s| s.text.as_str())
            .collect();
        assert_eq!(boxed_blocks.len(), 1, "expected 1 boxed MathBlock span: {boxed_blocks:?}");
        assert!(
            boxed_blocks[0].contains("𝔑") && boxed_blocks[0].contains("B(M, M)."),
            "got: {:?}",
            boxed_blocks[0]
        );

        // No raw `[math]` / `[/math]` / `[eqn]` / `[/eqn]` markers remain in rendered spans.
        let combined: String = spans.iter().map(|s| s.text.as_str()).collect();
        assert!(!combined.contains("[math]") && !combined.contains("[/math]"));
        assert!(!combined.contains("[eqn]") && !combined.contains("[/eqn]"));

        // On non-math boards (`enable_math_tags = false`), tags stay literal.
        let literal_spans = build_comment_rich_spans_with_math(&clean, &[], false);
        assert!(literal_spans.iter().all(|s| !matches!(
            s.style,
            scry_core::RichTextStyle::MathInline | scry_core::RichTextStyle::MathBlock { .. }
        )));
        let literal_combined: String = literal_spans.iter().map(|s| s.text.as_str()).collect();
        assert!(literal_combined.contains("[math]I_0[/math]"));
        assert!(literal_combined.contains("[eqn]\\boxed{"));
    }

    #[test]
    fn math_tags_board_gating_code_spoiler_unclosed_multiline_and_search_highlight() {
        // Board gating: fallback to `sci`, honors `Board.math_tags`, handles multi-boards.
        assert!(board_has_math_tags("sci", &[]));
        assert!(board_has_math_tags("/SCI/", &[]));
        assert!(board_has_math_tags("g+sci", &[]));
        assert!(!board_has_math_tags("g", &[]));
        assert!(!board_has_math_tags("b", &[]));

        let custom_board = crate::model::api::Board {
            board: "mathboard".to_string(),
            title: "Math".to_string(),
            ws_board: 1,
            per_page: 15,
            pages: 10,
            max_filesize: 0,
            max_webm_filesize: None,
            max_comment_chars: 2000,
            max_webm_duration: None,
            bump_limit: 300,
            image_limit: 150,
            cooldowns: None,
            meta_description: None,
            spoilers: None,
            custom_spoilers: None,
            is_archived: None,
            board_flags: None,
            country_flags: None,
            user_ids: None,
            oekaki: None,
            sjis_tags: None,
            code_tags: None,
            math_tags: Some(1),
            text_only: None,
            forced_anon: None,
            webm_audio: None,
            require_subject: None,
            min_image_width: None,
            min_image_height: None,
        };
        assert!(board_has_math_tags("mathboard", std::slice::from_ref(&custom_board)));
        let mut disabled_sci = custom_board.clone();
        disabled_sci.board = "sci".to_string();
        disabled_sci.math_tags = Some(0);
        assert!(!board_has_math_tags("sci", &[disabled_sci]));

        // `[code]` leaves `[math]` literal.
        let code_spans = build_comment_rich_spans_with_math("[code][math]x^2[/math][/code]", &[], true);
        assert!(code_spans.iter().any(|s| {
            matches!(
                s.style,
                scry_core::RichTextStyle::InlineCode | scry_core::RichTextStyle::BlockCode
            ) && s.text.contains("[math]x^2[/math]")
        }));
        assert!(code_spans.iter().all(|s| s.style != scry_core::RichTextStyle::MathInline));

        // `[spoiler]` and `**...**` keep `Spoiler { revealed: false }` with formatted math text.
        let spoiler_spans =
            build_comment_rich_spans_with_math("[spoiler][math]x^2[/math][/spoiler]", &[], true);
        assert!(spoiler_spans.iter().any(|s| {
            s.style == scry_core::RichTextStyle::Spoiler { revealed: false }
                && s.text.contains("x²")
        }));
        let star_spoiler_eqn =
            build_comment_rich_spans_with_math("**[eqn]x^2[/eqn]**", &[], true);
        assert!(star_spoiler_eqn.iter().any(|s| {
            s.style == scry_core::RichTextStyle::Spoiler { revealed: false }
                && s.text.contains("x²")
        }));
        assert!(star_spoiler_eqn.iter().all(|s| {
            !matches!(s.style, scry_core::RichTextStyle::MathBlock { .. })
        }));

        // Unclosed `[math]` and `[eqn]` stay literal with zero panics.
        let unclosed_spans =
            build_comment_rich_spans_with_math("Unclosed [math]x^2 and [eqn]y^2", &[], true);
        let unclosed_text: String = unclosed_spans.iter().map(|s| s.text.as_str()).collect();
        assert!(unclosed_text.contains("[math]x^2") && unclosed_text.contains("[eqn]y^2"));

        // Multi-line `[eqn]` with `\\` produces newline-separated display output.
        let multi_spans = build_comment_rich_spans_with_math(
            "[eqn]\\begin{aligned}a &= b \\\\ c &= d\\end{aligned}[/eqn]",
            &[],
            true,
        );
        assert!(multi_spans.iter().any(|s| {
            s.style == scry_core::RichTextStyle::MathBlock { boxed: false }
                && s.text.contains('a')
                && s.text.contains("= b")
                && s.text.contains('\n')
                && s.text.contains('c')
                && s.text.contains("= d")
        }));

        // In-page search highlights rendered Unicode math text.
        let matcher = scry_plugin_sdk::CompiledTextMatcher::compile_search("∃!");
        let searched = build_comment_rich_spans_with_matcher(
            "Check [eqn]\\exists! v \\in \\omega[/eqn]",
            Some(&matcher),
            true,
        );
        assert!(
            searched.iter().any(|s| s.highlight && s.text == "∃!"),
            "expected rendered '∃!' to be highlighted: {searched:?}"
        );
    }

    #[test]
    fn build_comment_rich_spans_strips_code_spoiler_and_redtext_delimiters() {
        let raw_html = concat!(
            "here&#039;s one of the questions<br>",
            "<pre class=\"prettyprint\">{<br>",
            "  &quot;id&quot;: &quot;DJMB-0142&quot;,<br>",
            "  &quot;url&quot;: &quot;https://vgmdb.net/album/87273&quot;<br>",
            "}</pre><br>",
            "Spoiler: <s>hidden secret<br>line two secret</s><br>",
            "Lynx: **md secret** and ==red alert==<br>",
            "<span class=\"spoiler\">lynx sp1<br>lynx sp2</span><br>",
            "<span class=\"redText\">lynx red1<br>lynx red2</span>"
        );
        let clean = clean_html_comment(raw_html);
        let spans = build_comment_rich_spans(&clean, &[]);
        let rendered: String = spans.iter().map(|s| s.text.as_str()).collect();

        for tag in ["[code]", "[/code]", "[spoiler]", "[/spoiler]", "**", "=="] {
            assert!(
                !rendered.contains(tag),
                "Rendered rich comment must not display raw markup tag {tag:?}; got:\n{rendered}"
            );
        }
        assert!(
            spans.iter().any(|s| {
                s.style == scry_core::RichTextStyle::InlineCode && s.text.contains("\"DJMB-0142\"")
            }),
            "Code line must retain InlineCode style: {spans:?}"
        );
        assert!(
            spans.iter().any(|s| {
                s.style == scry_core::RichTextStyle::Spoiler { revealed: false }
                    && s.text == "hidden secret"
            }),
            "4chan <s> spoiler must retain Spoiler style without [spoiler] tags: {spans:?}"
        );
        assert!(
            spans.iter().any(|s| {
                s.style == scry_core::RichTextStyle::Spoiler { revealed: false }
                    && s.text == "lynx sp2"
            }),
            "Multi-line LynxChan spoiler must retain Spoiler style without tags: {spans:?}"
        );
        assert!(
            spans.iter().any(|s| {
                s.style == scry_core::RichTextStyle::Danger && s.text == "lynx red2"
            }),
            "Multi-line LynxChan redText must retain Danger style without == delimiters: {spans:?}"
        );
        assert!(
            spans.iter().any(|s| {
                s.style == scry_core::RichTextStyle::Spoiler { revealed: false }
                    && s.text == "md secret"
            }),
            "**spoiler** must retain Spoiler style without ** delimiters: {spans:?}"
        );
        assert!(
            spans.iter().any(|s| {
                s.style == scry_core::RichTextStyle::Danger && s.text == "red alert"
            }),
            "==redtext== must retain Danger style without == delimiters: {spans:?}"
        );

        // Edge cases: URLs & cross-thread quotes directly adjacent to closing tags + empty [code][/code]
        let edge_cases = concat!(
            "[code]https://example.com[/code]\n",
            "[spoiler]https://secret.example.com[/spoiler]\n",
            "**https://star.example.com** ==https://red.example.com==\n",
            "[code]>>>/g/12345[/code]\n",
            "[code][/code]"
        );
        let edge_spans = build_comment_rich_spans(edge_cases, &[]);
        let edge_rendered: String = edge_spans.iter().map(|s| s.text.as_str()).collect();
        for tag in ["[code]", "[/code]", "[spoiler]", "[/spoiler]", "**", "=="] {
            assert!(
                !edge_rendered.contains(tag),
                "Edge-case rendered text must not leak {tag:?}; got:\n{edge_rendered}"
            );
        }
        assert!(
            edge_spans.iter().any(|s| {
                s.text == "https://example.com"
                    && matches!(s.link, Some(QuoteTarget::Url(ref u)) if u == "https://example.com")
            }),
            "URL inside [code] must stay cleanly clickable without [/code]: {edge_spans:?}"
        );
        assert!(
            edge_spans.iter().any(|s| {
                s.text == "https://secret.example.com"
                    && s.style == scry_core::RichTextStyle::Spoiler { revealed: false }
                    && s.link.is_none()
            }),
            "URL inside [spoiler] must stay hidden as Spoiler: {edge_spans:?}"
        );
        assert!(
            edge_spans.iter().any(|s| {
                s.text == ">>>/g/12345"
                    && matches!(s.link, Some(QuoteTarget::CrossThread { ref board_code, thread_no: 12345, .. }) if board_code == "g")
            }),
            "Cross-thread quote before [/code] must parse cleanly: {edge_spans:?}"
        );

        // `contains_rich_inline_markup` must match <s> but NOT <span class="quote">
        assert!(!contains_rich_inline_markup("<span class=\"quote\">&gt;greentext</span>"));
        assert!(contains_rich_inline_markup("<s>spoiler</s>"));
        assert!(contains_rich_inline_markup("<pre class=\"prettyprint\">x</pre>"));
    }

    #[test]
    fn test_extract_html_quote_targets_supports_umi_galaxy_explore_hrefs() {
        let html = concat!(
            r#"<a href="/explore/technology/1560/guns-blades-armaments#p3498" class="lp-ql lp-ql-x" data-q="3498">&gt;&gt;3498 &#8594;</a>"#,
            "<br>",
            r#"<a href="/explore/anime-manga/133#p200" class="lp-ql lp-ql-x">&gt;&gt;200</a>"#,
            "<br>",
            r#"<a href="https://umigalaxy.com/explore/general/1442/global-thread#q1500" class="lp-ql">&gt;&gt;1500</a>"#,
            "<br>",
            r#"<a href="/explore/technology/1529" class="lp-ql">&gt;&gt;1529</a>"#,
            "<br>",
            r#"<a href="/explore/technology/codex#p10">codex</a>"#,
            r#"<a href="/explore/-bad/123#p456">&gt;&gt;456</a>"#,
            r#"<a href="/explore/bad-/123#p457">&gt;&gt;457</a>"#,
            r#"<a href="/profile/void#p10">profile</a>"#
        );
        let targets = extract_html_quote_targets(html);
        assert_eq!(
            targets,
            vec![
                QuoteLinkTarget {
                    board_code: "technology".to_string(),
                    thread_no: 1560,
                    post_no: 3498,
                },
                QuoteLinkTarget {
                    board_code: "anime-manga".to_string(),
                    thread_no: 133,
                    post_no: 200,
                },
                QuoteLinkTarget {
                    board_code: "general".to_string(),
                    thread_no: 1442,
                    post_no: 1500,
                },
                QuoteLinkTarget {
                    board_code: "technology".to_string(),
                    thread_no: 1529,
                    post_no: 1529,
                },
            ]
        );
    }

    #[test]
    fn html_parsers_handle_50kb_unclosed_delimiters_in_linear_time() {
        let unclosed_s = "<s>".repeat(17_000);
        let unclosed_span = "<span class=\"spoiler\">".repeat(2_400);
        let unclosed_comment = "<!--".repeat(13_000);
        let unclosed_open_then_spoiler = format!(
            "{}></span><span aria-hidden=\"true\">drop</span><span class=\"spoiler\">x</span>",
            "<span ".repeat(10_000)
        );

        let start = std::time::Instant::now();
        let _ = clean_html_comment(&unclosed_s);
        let _ = clean_html_comment(&unclosed_span);
        let _ = clean_html_comment(&unclosed_comment);
        let sanitized = sanitize_markup_for_lynxchan(&unclosed_open_then_spoiler);
        assert!(
            sanitized.contains("[spoiler]x[/spoiler]"),
            "spoiler span after repeated unclosed <span must still be rewritten"
        );
        assert!(
            !sanitized.contains("drop"),
            "aria-hidden span after repeated unclosed <span must still be stripped"
        );
        let elapsed = start.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(500),
            "HTML comment sanitization took too long ({elapsed:?}), possible O(n^2) regression"
        );
    }

    #[test]
    fn external_archive_cdn_urls_preserved_while_non_archive_and_ssrf_urls_rejected() {
        let site = ChanSite::four_chan();
        let archived_post = Post {
            no: 1001,
            time: 1_700_000_000,
            tim: Some(1_700_000_000_123),
            filename: Some("diagram".to_string()),
            ext: Some(".jpg".to_string()),
            archive_media_url: Some("https://i.4pcdn.org/g/1700000000123.jpg".to_string()),
            archive_thumb_url: Some("https://i.4pcdn.org/g/1700000000123s.jpg".to_string()),
            archive_source_domain: Some("archive.4plebs.org".to_string()),
            ..Default::default()
        };

        let atts = archived_post.effective_attachments();
        assert_eq!(atts.len(), 1);
        assert!(atts[0].is_archive_url);
        assert_eq!(
            atts[0].resolved_original_url(&site, "g"),
            "https://i.4pcdn.org/g/1700000000123.jpg"
        );
        assert_eq!(
            atts[0].resolved_thumb_url(&site, "g", None),
            "https://i.4pcdn.org/g/1700000000123s.jpg"
        );
        assert_eq!(
            archived_post.image_url(&site, "g").as_deref(),
            Some("https://i.4pcdn.org/g/1700000000123.jpg")
        );
        assert_eq!(
            archived_post.thumbnail_url(&site, "g").as_deref(),
            Some("https://i.4pcdn.org/g/1700000000123s.jpg")
        );

        // Archive post with loopback/SSRF URL on non-loopback site must be rejected and fall back.
        let ssrf_archive_post = Post {
            no: 1002,
            time: 1_700_000_000,
            tim: Some(1_700_000_000_124),
            ext: Some(".jpg".to_string()),
            archive_media_url: Some("http://127.0.0.1/ssrf.jpg".to_string()),
            archive_thumb_url: Some("https://user:pass@i.4pcdn.org/g/124s.jpg".to_string()),
            ..Default::default()
        };
        let ssrf_atts = ssrf_archive_post.effective_attachments();
        assert_eq!(
            ssrf_atts[0].resolved_original_url(&site, "g"),
            "https://i.4cdn.org/g/1700000000124.jpg"
        );
        assert_eq!(
            ssrf_atts[0].resolved_thumb_url(&site, "g", None),
            "https://i.4cdn.org/g/1700000000124s.jpg"
        );

        // Non-archive post with arbitrary third-party host or loopback URL must be rejected.
        let evil_non_archive_att = PostAttachment {
            index: 0,
            file_id: "1700000000125".to_string(),
            filename: "track".to_string(),
            ext: ".jpg".to_string(),
            mime: None,
            fsize: 123,
            w: None,
            h: None,
            tn_w: None,
            tn_h: None,
            md5: None,
            sha256: None,
            spoiler: false,
            remote_url: Some("https://evil.example/track.jpg".to_string()),
            remote_thumb_url: Some("http://127.0.0.1/ssrf".to_string()),
            is_archive_url: false,
            thumb: MediaRef::Empty,
            original: MediaRef::Empty,
        };
        assert_eq!(
            evil_non_archive_att.resolved_original_url(&site, "g"),
            "https://i.4cdn.org/g/1700000000125.jpg"
        );
        assert_eq!(
            evil_non_archive_att.resolved_thumb_url(&site, "g", None),
            "https://i.4cdn.org/g/1700000000125s.jpg"
        );
    }
}
