//! Canonical toolkit-free `PostCard`, `NestedReplyPath`, and `ArchiveView` spec projector
//! built on `scry_core::UniversalCardSpec`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use scry_core::{
    CardMediaSpec, CardPadding, HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, HeaderItemSpec,
    MediaExpansionMode, TextMeasurer, UniversalCardSpec, WrappedPillsSpec, clamp_stream_item_key,
    compute_universal_card_geometry,
};

use crate::model::api::post::{
    Post, PostAttachment, decode_html_entities, format_post_key_display, is_cross_thread_child_key,
};
use crate::model::db::ArchivedThreadRecord;
use crate::model::filter::FilterRule;
use crate::model::session::{
    CrossQuoteState, NestedReplyPath, PostStream, StreamIndexData, StreamPostRef, TabSession,
};
use crate::model::settings::PostCardWidthMode;
use crate::model::tab::TabKind;

/// Canonical compact single-row badge font size (`10.0`pt at `1.0x` `font_scale`).
pub const POST_BADGE_BASE_FONT_PT: f32 = 10.0;
/// Canonical compact single-row badge horizontal padding (`8.0`px total = `4.0`px per side at `1.0x` `font_scale`).
pub const POST_BADGE_BASE_H_PADDING_PX: f32 = 8.0;

/// Returns `(font_size, total_horizontal_padding)` for a compact single-row `PostCard` header badge
/// scaled by `font_scale`.
pub fn post_badge_metrics(font_scale: f32) -> (f32, f32) {
    let scale = font_scale.clamp(0.5, 3.0);
    (
        (POST_BADGE_BASE_FONT_PT * scale).round(),
        (POST_BADGE_BASE_H_PADDING_PX * scale).round(),
    )
}

/// Semantic category for a `PostCard` header status or source-thread pill badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostBadgeKind {
    SourceThread,
    You,
    QuotesYou,
    Op,
    Sticky,
    Archive,
    Deleted,
}

/// Canonical toolkit-free header badge descriptor shared by `ChanCore`, `ChanIcedView`, `ChanEguiView`,
/// and both `PostScreenshot` renderers.
#[derive(Debug, Clone, PartialEq)]
pub struct PostHeaderBadge<'a> {
    pub kind: PostBadgeKind,
    pub label: Cow<'a, str>,
    pub font_size: f32,
    pub horizontal_padding: f32,
}

impl<'a> PostHeaderBadge<'a> {
    pub fn to_header_item_spec(&self) -> HeaderItemSpec<'a> {
        HeaderItemSpec {
            label: self.label.clone(),
            font_size: self.font_size,
            horizontal_padding: self.horizontal_padding,
        }
    }
}

/// Builds a `/{board}/#{thread}` source-thread header badge using compact single-row badge metrics.
pub fn source_thread_badge(
    board_code: &str,
    thread_no: u64,
    font_scale: f32,
) -> PostHeaderBadge<'static> {
    let (font_size, horizontal_padding) = post_badge_metrics(font_scale);
    PostHeaderBadge {
        kind: PostBadgeKind::SourceThread,
        label: Cow::Owned(format!("/{board_code}/#{thread_no}")),
        font_size,
        horizontal_padding,
    }
}

/// Builds a site-aware bracketed source-thread header badge (`"[{site}:/{board}/#{thread}]"` when
/// `site_id` differs from `default_site`, or `"[/{board}/#{thread}]"` when matching `default_site`).
pub fn source_thread_badge_for_site(
    site_id: Option<&crate::model::api::SiteId>,
    default_site: &crate::model::api::SiteId,
    board_code: &str,
    thread_no: u64,
    font_scale: f32,
) -> PostHeaderBadge<'static> {
    let clean_board = board_code.trim().trim_matches('/');
    let (font_size, horizontal_padding) = post_badge_metrics(font_scale);
    let label = match site_id {
        Some(sid) if sid != default_site => {
            format!("[{}:/{clean_board}/#{thread_no}]", sid.as_str())
        }
        _ => format!("[/{clean_board}/#{thread_no}]"),
    };
    PostHeaderBadge {
        kind: PostBadgeKind::SourceThread,
        label: Cow::Owned(label),
        font_size,
        horizontal_padding,
    }
}

/// Builds a `/{board}/` origin-board header badge for `MultiBoard` cards using compact single-row badge metrics.
pub fn origin_board_badge(board_code: &str, font_scale: f32) -> PostHeaderBadge<'static> {
    let clean = board_code.trim().trim_matches('/').to_ascii_lowercase();
    let (font_size, horizontal_padding) = post_badge_metrics(font_scale);
    PostHeaderBadge {
        kind: PostBadgeKind::SourceThread,
        label: Cow::Owned(format!("/{clean}/")),
        font_size,
        horizontal_padding,
    }
}

/// Projects the ordered list of status badges (`(You)`, `↩ (You)`, `OP`, `📌 Sticky`, `Archive`,
/// `🗑 Deleted`) for `post` using canonical single-row badge metrics.
pub fn project_post_status_badges(
    post: &Post,
    font_scale: f32,
    is_you: bool,
    quotes_you: bool,
    show_op_badge: bool,
    show_sticky_badge: bool,
    show_deleted_badge: bool,
) -> Vec<PostHeaderBadge<'static>> {
    let (font_size, horizontal_padding) = post_badge_metrics(font_scale);
    let mut badges = Vec::with_capacity(5);
    if is_you {
        badges.push(PostHeaderBadge {
            kind: PostBadgeKind::You,
            label: Cow::Borrowed("(You)"),
            font_size,
            horizontal_padding,
        });
    } else if quotes_you {
        badges.push(PostHeaderBadge {
            kind: PostBadgeKind::QuotesYou,
            label: Cow::Borrowed("↩ (You)"),
            font_size,
            horizontal_padding,
        });
    }
    if show_op_badge && post.is_op() {
        badges.push(PostHeaderBadge {
            kind: PostBadgeKind::Op,
            label: Cow::Borrowed("OP"),
            font_size,
            horizontal_padding,
        });
    }
    if show_sticky_badge && post.is_sticky() {
        badges.push(PostHeaderBadge {
            kind: PostBadgeKind::Sticky,
            label: Cow::Borrowed("📌 Sticky"),
            font_size,
            horizontal_padding,
        });
    }
    if post.is_archive_subpost() {
        badges.push(PostHeaderBadge {
            kind: PostBadgeKind::Archive,
            label: Cow::Borrowed("Archive"),
            font_size,
            horizontal_padding,
        });
    }
    if show_deleted_badge && post.is_deleted() {
        badges.push(PostHeaderBadge {
            kind: PostBadgeKind::Deleted,
            label: Cow::Borrowed("🗑 Deleted"),
            font_size,
            horizontal_padding,
        });
    }
    badges
}

/// Converts a 2-letter ISO country code into its Unicode flag emoji representation (e.g. `"US"` -> `"🇺🇸"`).
pub fn country_code_to_emoji(code: &str) -> String {
    let clean = code.trim().to_uppercase();
    if clean.len() == 2 {
        let chars: Vec<char> = clean.chars().collect();
        if chars[0].is_ascii_alphabetic() && chars[1].is_ascii_alphabetic() {
            let b0 = chars[0] as u32 - 'A' as u32 + 0x1F1E6;
            let b1 = chars[1] as u32 - 'A' as u32 + 0x1F1E6;
            if let (Some(c0), Some(c1)) = (char::from_u32(b0), char::from_u32(b1)) {
                return format!("{c0}{c1}");
            }
        }
    }
    format!("[{code}]")
}

/// Formats a byte count into human-readable `B` / `KB` / `MB` units across all `ChanPlugin` views.
pub fn format_filesize(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.2} MB", (bytes as f64) / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} B")
    }
}

/// Formats a single [`PostAttachment`] as `filename.ext (WxH, size, Spoiler)`.
pub fn format_attachment_file_info(
    att: &PostAttachment,
    archive_media_unavailable: bool,
) -> String {
    let clean_fname = {
        let decoded = decode_html_entities(&att.filename);
        let trimmed = decoded.trim();
        if trimmed.is_empty() {
            "file".to_string()
        } else {
            trimmed.to_string()
        }
    };
    let ext = if att.ext.starts_with('.') || att.ext.is_empty() {
        Cow::Borrowed(att.ext.as_str())
    } else {
        Cow::Owned(format!(".{}", att.ext))
    };
    let mut meta = format!("{}x{}", att.w.unwrap_or(0), att.h.unwrap_or(0));
    if att.fsize > 0 {
        meta.push_str(", ");
        meta.push_str(&format_filesize(att.fsize));
    }
    if att.spoiler {
        meta.push_str(", Spoiler");
    }
    let unavail = if archive_media_unavailable {
        " [File unavailable on archive]"
    } else {
        ""
    };
    format!("{clean_fname}{ext} ({meta}){unavail}")
}

/// Formats all `0..N` sub-header file-info lines for `post`.
pub fn format_post_file_infos(post: &Post) -> Vec<String> {
    let atts = post.effective_attachments();
    if atts.is_empty() {
        return post
            .archive_media_unavailable
            .then(|| "[File unavailable on archive]".to_string())
            .into_iter()
            .collect();
    }
    if atts.len() == 1 {
        return format_post_file_info(post).into_iter().collect();
    }
    let total = atts.len();
    atts.iter()
        .enumerate()
        .map(|(i, att)| {
            let base = format_attachment_file_info(att, post.archive_media_unavailable && i == 0);
            format!("[{}/{}] {base}", i + 1, total)
        })
        .collect()
}

/// Formats the canonical `filename.ext (WxH, size, Spoiler) [File unavailable on archive]`
/// sub-header metadata line for `post`.
pub fn format_post_file_info(post: &Post) -> Option<String> {
    if !post.has_file() {
        return post
            .archive_media_unavailable
            .then(|| "[File unavailable on archive]".to_string());
    }
    let fname = post.clean_filename().unwrap_or_else(|| "file".to_string());
    let ext = post.ext.as_deref().unwrap_or("");
    let mut meta = format!("{}x{}", post.w.unwrap_or(0), post.h.unwrap_or(0));
    if let Some(fsize) = post.fsize {
        meta.push_str(", ");
        meta.push_str(&format_filesize(fsize));
    }
    if post.is_spoiler() {
        meta.push_str(", Spoiler");
    }
    let unavail = if post.archive_media_unavailable {
        " [File unavailable on archive]"
    } else {
        ""
    };
    Some(format!("{fname}{ext} ({meta}){unavail}"))
}

/// Formats `0..N` `filename.ext (...)` sub-header metadata lines across all attachments on `post`
/// (preserving bit-identical output for `0` and `1` attachments, and numbering `[i/N]` when `N >= 2`).
pub fn format_post_all_file_infos(post: &Post) -> Vec<String> {
    format_post_file_infos(post)
}

/// Deterministic collision-free item cache key (`< VIRTUAL_STREAM_SENTINEL_START`) for a post card
/// in a Thread (`post_no`) or Merged Container (`(board_code, post_no)`).
pub fn stream_item_cache_key(is_container: bool, board_code: &str, post_no: u64) -> u64 {
    if !is_container {
        return clamp_stream_item_key(post_no);
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    board_code.hash(&mut hasher);
    post_no.hash(&mut hasher);
    clamp_stream_item_key(hasher.finish())
}

/// Deterministic collision-free item cache key for an archived thread card.
pub fn archive_card_cache_key(board: &str, thread_no: u64) -> u64 {
    archive_card_cache_key_for_site("4chan", board, thread_no)
}

/// Site-qualified deterministic collision-free item cache key for an archived thread card.
pub fn archive_card_cache_key_for_site(site: &str, board: &str, thread_no: u64) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    "archive".hash(&mut hasher);
    if !site.is_empty() && site != "4chan" {
        site.hash(&mut hasher);
    }
    board.hash(&mut hasher);
    thread_no.hash(&mut hasher);
    clamp_stream_item_key(hasher.finish())
}

/// Fast deterministic height estimate for an archive explorer card.
pub fn fast_archive_card_height_estimate(record: &ArchivedThreadRecord, font_scale: f32) -> f32 {
    let scale = font_scale.clamp(0.5, 3.0);
    let approx_lines = record
        .comment
        .as_deref()
        .map_or(2, |c| (c.len() / 68).clamp(1, 8)) as f32;
    let body_h = (approx_lines * 18.0 * scale).max(110.0);
    (64.0 * scale + body_h).round()
}

/// Projects all `0..N` [`CardMediaSpec`]s for `post` at `path` using per-attachment expansion state in `session`.
pub fn post_all_media_specs_from_session(
    session: &TabSession,
    post: &Post,
    path: &[u64],
    max_thumb_box: f32,
    max_expanded_height: f32,
) -> Vec<CardMediaSpec> {
    let atts = post.effective_attachments();
    if atts.is_empty() {
        return Vec::new();
    }
    let all_empty = session.is_media_expansion_empty();
    atts.iter()
        .enumerate()
        .map(|(idx, att)| {
            let mode = if all_empty {
                MediaExpansionMode::Thumbnail
            } else {
                session.attachment_expansion_mode_at_path(path, idx)
            };
            attachment_media_spec_from_metadata(att, max_thumb_box, max_expanded_height, mode)
        })
        .collect()
}

/// Resolves a [`CardMediaSpec`] purely from `post` metadata and `expansion_mode`.
pub fn post_media_spec_from_metadata(
    post: &Post,
    max_thumb_box: f32,
    max_expanded_height: f32,
    expansion_mode: MediaExpansionMode,
) -> CardMediaSpec {
    if !post.has_file() {
        return CardMediaSpec::None;
    }
    let resolve_orig = || match (post.w, post.h, post.tn_w, post.tn_h) {
        (Some(w), Some(h), _, _) if w > 0 && h > 0 => (w, h),
        (_, _, Some(tw), Some(th)) if tw > 0 && th > 0 => (tw, th),
        _ => (
            max_thumb_box.round().max(1.0) as u32,
            (max_thumb_box * 0.75).round().max(1.0) as u32,
        ),
    };
    let is_gif = post
        .ext
        .as_deref()
        .is_some_and(|e| e.eq_ignore_ascii_case(".gif"));
    if post.is_video() {
        CardMediaSpec::Thumbnail {
            tn_w: post.tn_w,
            tn_h: post.tn_h,
            orig_w: post.w,
            orig_h: post.h,
            max_box: max_thumb_box,
            extra_height: 0.0,
        }
    } else if expansion_mode.is_full_resolution() && !is_gif {
        let (ow, oh) = resolve_orig();
        CardMediaSpec::FullResImage {
            orig_w: ow,
            orig_h: oh,
            scrollbar_allowance: HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
        }
    } else if expansion_mode.is_expanded() {
        let (ow, oh) = resolve_orig();
        let max_exp_h = if max_expanded_height > 0.0 {
            max_expanded_height.max(200.0)
        } else {
            800.0
        };
        CardMediaSpec::ExpandedImage {
            orig_w: ow,
            orig_h: oh,
            max_expanded_height: max_exp_h,
        }
    } else {
        CardMediaSpec::Thumbnail {
            tn_w: post.tn_w,
            tn_h: post.tn_h,
            orig_w: post.w,
            orig_h: post.h,
            max_box: max_thumb_box,
            extra_height: 0.0,
        }
    }
}

/// Resolves a [`CardMediaSpec`] from a single [`PostAttachment`] and `expansion_mode`.
pub fn attachment_media_spec_from_metadata(
    att: &PostAttachment,
    max_thumb_box: f32,
    max_expanded_height: f32,
    expansion_mode: MediaExpansionMode,
) -> CardMediaSpec {
    let resolve_orig = || match (att.w, att.h, att.tn_w, att.tn_h) {
        (Some(w), Some(h), _, _) if w > 0 && h > 0 => (w, h),
        (_, _, Some(tw), Some(th)) if tw > 0 && th > 0 => (tw, th),
        _ => (
            max_thumb_box.round().max(1.0) as u32,
            (max_thumb_box * 0.75).round().max(1.0) as u32,
        ),
    };
    let is_gif = att.ext.eq_ignore_ascii_case(".gif") || att.ext.eq_ignore_ascii_case("gif");
    if att.is_video() {
        CardMediaSpec::Thumbnail {
            tn_w: att.tn_w,
            tn_h: att.tn_h,
            orig_w: att.w,
            orig_h: att.h,
            max_box: max_thumb_box,
            extra_height: 0.0,
        }
    } else if expansion_mode.is_full_resolution() && !is_gif {
        let (ow, oh) = resolve_orig();
        CardMediaSpec::FullResImage {
            orig_w: ow,
            orig_h: oh,
            scrollbar_allowance: HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
        }
    } else if expansion_mode.is_expanded() {
        let (ow, oh) = resolve_orig();
        let max_exp_h = if max_expanded_height > 0.0 {
            max_expanded_height.max(200.0)
        } else {
            800.0
        };
        CardMediaSpec::ExpandedImage {
            orig_w: ow,
            orig_h: oh,
            max_expanded_height: max_exp_h,
        }
    } else {
        CardMediaSpec::Thumbnail {
            tn_w: att.tn_w,
            tn_h: att.tn_h,
            orig_w: att.w,
            orig_h: att.h,
            max_box: max_thumb_box,
            extra_height: 0.0,
        }
    }
}

/// Resolves `0..N` [`CardMediaSpec`] items across all attachments on `post` at `path`.
pub fn post_media_items_spec_from_metadata(
    session: &TabSession,
    path: &[u64],
    post: &Post,
    max_thumb_box: f32,
    max_expanded_height: f32,
) -> Vec<CardMediaSpec> {
    let count = post.attachment_count();
    if count == 0 {
        return Vec::new();
    }
    let has_expansion = !session.is_media_expansion_empty();
    (0..count)
        .filter_map(|idx| {
            post.attachment_at(idx).map(|att| {
                let mode = if has_expansion {
                    session.attachment_expansion_mode_at_path(path, idx)
                } else {
                    MediaExpansionMode::Thumbnail
                };
                attachment_media_spec_from_metadata(&att, max_thumb_box, max_expanded_height, mode)
            })
        })
        .collect()
}

/// Formats a chan [`Post`] timestamp in the user's system local time zone (or relative time)
/// according to `mode`, falling back to `post.now` when `post.time == 0`.
pub fn format_chan_post_timestamp(
    post: &Post,
    mode: scry_core::TimestampDisplayMode,
) -> Option<String> {
    let unix_secs = i64::try_from(post.time).unwrap_or(0);
    let formatted = scry_plugin_sdk::format_post_timestamp(unix_secs, mode, post.now.as_deref());
    (!formatted.is_empty()).then_some(formatted)
}

/// Parameters for [`build_post_header_specs`].
#[derive(Debug, Clone)]
pub struct PostHeaderSpecParams<'a, 's> {
    pub post: &'a Post,
    pub font_scale: f32,
    pub is_compact: bool,
    pub number_prefix: &'s str,
    pub has_number_button: bool,
    pub has_select_button: bool,
    pub has_delete_button: bool,
    pub is_you: bool,
    pub quotes_you: bool,
    pub show_op_badge: bool,
    pub show_sticky_badge: bool,
    pub show_deleted_badge: bool,
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub leading_items: &'s [HeaderItemSpec<'a>],
    pub trailing_items: &'s [HeaderItemSpec<'a>],
    pub right_items: &'s [HeaderItemSpec<'a>],
}

/// Builds `(left_header_items, right_header_items)` for a `PostCard`, standardized on compact
/// single-row badge metrics (`10.0pt` / `8.0px` horizontal padding scaled by `font_scale`).
pub fn build_post_header_specs<'a>(
    params: PostHeaderSpecParams<'a, '_>,
) -> (Vec<HeaderItemSpec<'a>>, Vec<HeaderItemSpec<'a>>) {
    let scale = params.font_scale.clamp(0.5, 3.0);
    let s_body = ((if params.is_compact { 11.0 } else { 13.0 }) * scale).round();
    let s_meta = ((if params.is_compact { 10.0 } else { 12.0 }) * scale).round();

    let mut header =
        Vec::with_capacity(params.leading_items.len() + params.trailing_items.len() + 10);

    if params.has_select_button {
        header.push(HeaderItemSpec {
            label: Cow::Borrowed("☐"),
            font_size: (11.0 * scale).round(),
            horizontal_padding: (8.0 * scale).round(),
        });
    }

    for item in params.leading_items {
        header.push(item.clone());
    }

    header.push(HeaderItemSpec {
        label: Cow::Owned(format!("{}{}", params.number_prefix, params.post.display_no())),
        font_size: s_body,
        horizontal_padding: if params.has_number_button { 4.0 } else { 0.0 },
    });

    for badge in project_post_status_badges(
        params.post,
        scale,
        params.is_you,
        params.quotes_you,
        params.show_op_badge,
        params.show_sticky_badge,
        params.show_deleted_badge,
    ) {
        header.push(badge.to_header_item_spec());
    }

    if let Some(ref code) = params.post.country {
        header.push(HeaderItemSpec {
            label: Cow::Owned(country_code_to_emoji(code)),
            font_size: (13.0 * scale).round(),
            horizontal_padding: (4.0 * scale).round(),
        });
    }

    header.push(HeaderItemSpec {
        label: Cow::Owned(params.post.clean_name()),
        font_size: s_body,
        horizontal_padding: 0.0,
    });

    if let Some(ref trip) = params.post.trip {
        header.push(HeaderItemSpec {
            label: Cow::Borrowed(trip.as_str()),
            font_size: s_body,
            horizontal_padding: 0.0,
        });
    }

    if let Some(cap) = params
        .post
        .capcode
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        header.push(HeaderItemSpec {
            label: Cow::Owned(crate::model::api::post::format_capcode_label(cap)),
            font_size: s_body,
            horizontal_padding: 0.0,
        });
    }

    if let Some(pid) = params.post.normalized_poster_id() {
        let (badge_font, badge_h_pad) = post_badge_metrics(scale);
        header.push(HeaderItemSpec {
            label: Cow::Owned(format!("ID: {pid} (99)")),
            font_size: badge_font,
            horizontal_padding: badge_h_pad,
        });
    }

    if let Some(ts) = format_chan_post_timestamp(params.post, params.timestamp_display_mode) {
        header.push(HeaderItemSpec {
            label: Cow::Owned(ts),
            font_size: s_meta,
            horizontal_padding: 0.0,
        });
    }

    for item in params.trailing_items {
        header.push(item.clone());
    }

    let mut right = Vec::with_capacity(params.right_items.len() + 1);
    for item in params.right_items {
        right.push(item.clone());
    }
    if params.has_delete_button && params.is_you && !params.post.is_deleted() {
        right.push(HeaderItemSpec {
            label: Cow::Borrowed("🗑"),
            font_size: (11.0 * scale).round(),
            horizontal_padding: (8.0 * scale).round(),
        });
    }

    (header, right)
}

/// Declarative input parameters for [`build_post_universal_card_spec`].
#[derive(Debug, Clone)]
pub struct PostCardSpecParams<'a, 's> {
    pub post: &'a Post,
    pub font_scale: f32,
    pub is_compact: bool,
    pub padding: CardPadding,
    pub number_prefix: &'s str,
    pub has_number_button: bool,
    pub has_select_button: bool,
    pub has_delete_button: bool,
    pub is_you: bool,
    pub quotes_you: bool,
    pub is_matched: bool,
    pub show_op_badge: bool,
    pub show_sticky_badge: bool,
    pub show_deleted_badge: bool,
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub leading_header_items: &'s [HeaderItemSpec<'a>],
    pub trailing_header_items: &'s [HeaderItemSpec<'a>],
    pub right_header_items: &'s [HeaderItemSpec<'a>],
    pub show_file_info: bool,
    pub file_info_override: Option<Option<Cow<'a, str>>>,
    pub has_delete_bar: bool,
    pub media: CardMediaSpec,
    pub show_subject_when_compact: bool,
    pub replies_count: usize,
    pub sample_reply_label: Option<Cow<'a, str>>,
    pub clean_comment: Option<&'a str>,
    pub you_posts: Option<&'s HashMap<u64, String>>,
    pub body_max_collapsed_height: Option<f32>,
    pub is_body_expanded: bool,
    pub footer_min_width: f32,
    pub extra_children_height: f32,
    pub min_inner_width: f32,
}

/// Builds a canonical [`UniversalCardSpec`] for any root, board-index, or inline-nested `PostCard`.
pub fn build_post_universal_card_spec<'a>(params: PostCardSpecParams<'a, '_>) -> UniversalCardSpec<'a> {
    let post = params.post;
    let scale = params.font_scale.clamp(0.5, 3.0);
    let (header_items, right_header_items) = build_post_header_specs(PostHeaderSpecParams {
        post,
        font_scale: scale,
        is_compact: params.is_compact,
        number_prefix: params.number_prefix,
        has_number_button: params.has_number_button,
        has_select_button: params.has_select_button,
        has_delete_button: params.has_delete_button,
        is_you: params.is_you,
        quotes_you: params.quotes_you,
        show_op_badge: params.show_op_badge,
        show_sticky_badge: params.show_sticky_badge,
        show_deleted_badge: params.show_deleted_badge,
        timestamp_display_mode: params.timestamp_display_mode,
        leading_items: params.leading_header_items,
        trailing_items: params.trailing_header_items,
        right_items: params.right_header_items,
    });

    let has_file_info_override = params.file_info_override.is_some();
    let mut sub_header_texts = Vec::new();
    match params.file_info_override {
        Some(Some(fi)) if !fi.is_empty() => sub_header_texts.push(fi),
        Some(_) => {}
        None => {
            if params.show_file_info {
                for fi in format_post_all_file_infos(post) {
                    sub_header_texts.push(Cow::Owned(fi));
                }
            }
        }
    }

    let heading_text = if !params.is_compact || params.show_subject_when_compact {
        post.clean_sub()
            .filter(|s| !s.is_empty())
            .map(Cow::Owned)
    } else {
        None
    };

    let wrapped_pills = (params.replies_count > 0).then(|| WrappedPillsSpec {
        prefix_label: Some(Cow::Borrowed("Replies:")),
        sample_label: params
            .sample_reply_label
            .unwrap_or_else(|| Cow::Owned(format!(">>{}", post.display_no()))),
        pill_count: params.replies_count,
        font_size: ((if params.is_compact { 10.0 } else { 11.0 }) * scale).round(),
        pill_horizontal_padding: (8.0 * scale).round(),
    });

    let body_text = if post.com.is_some() {
        let raw_clean = match params.clean_comment {
            Some(c) if !c.is_empty() => Some(Cow::Borrowed(c)),
            Some(_) => Some(Cow::Borrowed(" ")),
            None => post
                .clean_com()
                .filter(|c| !c.is_empty())
                .map(Cow::Owned),
        };
        raw_clean.map(|c| {
            if c.contains(">>") {
                let empty = HashMap::new();
                let you_map = params.you_posts.unwrap_or(&empty);
                Cow::Owned(crate::model::api::annotate_quote_references(
                    &c,
                    you_map,
                    Some(post.op_no()),
                ))
            } else {
                c
            }
        })
    } else {
        None
    };

    UniversalCardSpec {
        font_scale: scale,
        is_compact: params.is_compact,
        padding: params.padding,
        header_items,
        right_header_items,
        is_matched: params.is_matched,
        sub_header_texts,
        // Interactive (non-screenshot, non-compact) root PostCards append a trailing `💾` save
        // button (and a `🔊` Soundpost button when `[sound=...]` is present) to each file-info row.
        sub_header_trailing_width: if params.show_file_info
            && !has_file_info_override
            && !params.is_compact
            && params.has_number_button
        {
            let has_soundpost = (0..post.attachment_count())
                .any(|att_idx| post.attachment_has_soundpost_tag(att_idx));
            let base_px = if has_soundpost { 56.0 } else { 32.0 };
            (base_px * scale).ceil()
        } else {
            0.0
        },
        extra_header_height: if params.has_delete_bar { 44.0 } else { 0.0 },
        media_items: UniversalCardSpec::media_items_from_single(params.media),
        heading_text,
        wrapped_pills,
        body_text,
        body_max_collapsed_height: params.body_max_collapsed_height,
        is_body_expanded: params.is_body_expanded,
        footer_min_width: params.footer_min_width,
        footer_height: 0.0,
        extra_children_height: params.extra_children_height,
        min_inner_width: params.min_inner_width,
    }
}

/// Resolved local post descriptor returned by `find_local_post` during recursive `NestedReplyPath` projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalNestedPost<'a> {
    pub post: &'a Post,
    pub board_code: &'a str,
    pub thread_no: u64,
    pub show_board_code: bool,
}

/// Non-challenge cross-thread status card kind (`Loading` vs. `NotFound`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NestedStatusKind {
    Loading,
    NotFound,
}

/// Canonical resolved inline reply card model projected at a `NestedReplyPath` node.
#[derive(Debug, Clone)]
pub struct ProjectedNestedPost<'a> {
    pub post: &'a Post,
    pub board_code: &'a str,
    pub thread_no: u64,
    pub is_cross: bool,
    pub quoted_no: u64,
    pub post_key: u64,
    pub comment_cache_key: u64,
    pub external_media_no: u64,
    pub number_prefix: String,
    pub source_pill_label: Option<String>,
    pub you_posts: Option<&'a HashMap<u64, String>>,
    pub is_you: bool,
    pub quotes_you: bool,
    pub replies: Vec<u64>,
    pub clean_comment: Option<&'a str>,
    pub media_mode: MediaExpansionMode,
    pub media_modes: Vec<MediaExpansionMode>,
    pub active_attachment_idx: usize,
    pub unavailable_file_info: Option<String>,
    pub children: Vec<ProjectedNestedReply<'a>>,
}

/// Variant payload for a [`ProjectedNestedReply`] node.
#[derive(Debug, Clone)]
pub enum ProjectedNestedKind<'a> {
    Post(Box<ProjectedNestedPost<'a>>),
    Status {
        kind: NestedStatusKind,
        board_code: &'a str,
        post_key: u64,
        quote_header: String,
        status_label: String,
    },
    CloudflareChallenge {
        board_code: &'a str,
        post_key: u64,
        domain: &'a str,
        url: &'a str,
        quote_header: String,
    },
}

/// Canonical toolkit-free node in a recursive `NestedReplyPath` expansion tree (`depth <= 12`).
#[derive(Debug, Clone)]
pub struct ProjectedNestedReply<'a> {
    pub child_idx: usize,
    pub quoted_no: u64,
    pub path: NestedReplyPath,
    pub is_cross: bool,
    pub is_focused: bool,
    pub kind: ProjectedNestedKind<'a>,
}

/// Recursively projects the inline `NestedReplyPath` tree beneath `parent_path`, enforcing
/// `depth <= 12` (`parent_path.len() <= 12`), immediate self-cycle guards, deterministic sorting,
/// cross-board `(You)` isolation, and `CrossQuoteState` (`Resolved`, `Loading`, `NotFound`,
/// `CloudflareChallenge`) card descriptors.
pub fn project_nested_replies<'a>(
    session: &'a TabSession,
    host_board: &str,
    parent_path: &[u64],
    replies_map: &HashMap<u64, Vec<u64>>,
    clean_comments: Option<&'a HashMap<u64, String>>,
    for_screenshot: bool,
    find_local_post: &impl Fn(u64) -> Option<LocalNestedPost<'a>>,
) -> Vec<ProjectedNestedReply<'a>> {
    let child_posts = session.stream().reply_tree.children_at(parent_path);
    if child_posts.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(child_posts.len());
    for (child_idx, quoted_no) in child_posts.into_iter().enumerate() {
        let is_cross = is_cross_thread_child_key(quoted_no);
        let mut child_path = Vec::with_capacity(parent_path.len() + 1);
        child_path.extend_from_slice(parent_path);
        child_path.push(quoted_no);
        let is_focused =
            !for_screenshot && session.focused_nested_path() == Some(child_path.as_slice());

        if is_cross {
            match session.cross_quote_states().get(&quoted_no) {
                Some(CrossQuoteState::CloudflareChallenge {
                    board_code,
                    post_key,
                    domain,
                    url,
                    ..
                }) => {
                    let disp = format_post_key_display(*post_key);
                    out.push(ProjectedNestedReply {
                        child_idx,
                        quoted_no,
                        path: child_path,
                        is_cross: true,
                        is_focused,
                        kind: ProjectedNestedKind::CloudflareChallenge {
                            board_code,
                            post_key: *post_key,
                            domain,
                            url,
                            quote_header: format!("↳ /{board_code}/#{disp}"),
                        },
                    });
                    continue;
                }
                Some(CrossQuoteState::Loading {
                    board_code,
                    post_key,
                    ..
                }) => {
                    let disp = format_post_key_display(*post_key);
                    let quote_header = format!("↳ /{board_code}/#{disp}");
                    let status_label = format!("{quote_header} — Fetching thread…");
                    out.push(ProjectedNestedReply {
                        child_idx,
                        quoted_no,
                        path: child_path,
                        is_cross: true,
                        is_focused,
                        kind: ProjectedNestedKind::Status {
                            kind: NestedStatusKind::Loading,
                            board_code,
                            post_key: *post_key,
                            quote_header,
                            status_label,
                        },
                    });
                    continue;
                }
                Some(CrossQuoteState::NotFound {
                    board_code,
                    post_key,
                }) => {
                    let disp = format_post_key_display(*post_key);
                    let quote_header = format!("↳ /{board_code}/#{disp}");
                    let status_label =
                        format!("{quote_header} — Not found on remote site or external archives");
                    out.push(ProjectedNestedReply {
                        child_idx,
                        quoted_no,
                        path: child_path,
                        is_cross: true,
                        is_focused,
                        kind: ProjectedNestedKind::Status {
                            kind: NestedStatusKind::NotFound,
                            board_code,
                            post_key: *post_key,
                            quote_header,
                            status_label,
                        },
                    });
                    continue;
                }
                Some(CrossQuoteState::Resolved { .. }) => {}
                None => continue,
            }
        }

        let resolved = if is_cross {
            session
                .cross_post_by_child_key(quoted_no)
                .map(|(post, thread_no, board_code)| LocalNestedPost {
                    post,
                    board_code,
                    thread_no,
                    show_board_code: true,
                })
        } else {
            find_local_post(quoted_no)
        };
        let Some(info) = resolved else {
            continue;
        };

        let quoted_post = info.post;
        let post_key = quoted_post.stream_key();
        let comment_cache_key = if is_cross { quoted_no } else { post_key };
        let external_media_no = if is_cross { quoted_no } else { quoted_post.no };
        let number_prefix = if info.show_board_code {
            format!("↳ /{}/#", info.board_code)
        } else {
            "↳ #".to_string()
        };
        let source_pill_label =
            is_cross.then(|| format!("/{}/#{}", info.board_code, info.thread_no));
        let you_posts = session.you_posts_for_board(host_board, info.board_code);
        let is_you = you_posts.is_some_and(|m| m.contains_key(&quoted_post.no));
        let quotes_you =
            session.quotes_you_post_on_board(host_board, info.board_code, quoted_post);

        let replies: Vec<u64> = if is_cross {
            session
                .cross_threads_replies()
                .get(&(info.board_code.to_string(), info.thread_no))
                .and_then(|m| m.get(&post_key))
                .cloned()
                .unwrap_or_default()
        } else {
            replies_map.get(&post_key).cloned().unwrap_or_default()
        };

        let clean_comment = if is_cross {
            None
        } else {
            clean_comments
                .and_then(|m| m.get(&post_key))
                .map(String::as_str)
        };
        let media_mode = session.media_expansion_mode_at_path(&child_path);
        let att_count = quoted_post.attachment_count();
        let media_modes: Vec<MediaExpansionMode> = (0..att_count)
            .map(|idx| session.attachment_expansion_mode_at_path(&child_path, idx))
            .collect();
        let active_attachment_idx = session.active_attachment_at_path(&child_path, att_count);
        let unavailable_file_info = quoted_post.archive_media_unavailable.then(|| {
            format_post_file_info(quoted_post)
                .unwrap_or_else(|| "[File unavailable on archive]".to_string())
        });

        let children = project_nested_replies(
            session,
            host_board,
            &child_path,
            replies_map,
            clean_comments,
            for_screenshot,
            find_local_post,
        );

        out.push(ProjectedNestedReply {
            child_idx,
            quoted_no,
            path: child_path,
            is_cross,
            is_focused,
            kind: ProjectedNestedKind::Post(Box::new(ProjectedNestedPost {
                post: quoted_post,
                board_code: info.board_code,
                thread_no: info.thread_no,
                is_cross,
                quoted_no,
                post_key,
                comment_cache_key,
                external_media_no,
                number_prefix,
                source_pill_label,
                you_posts,
                is_you,
                quotes_you,
                replies,
                clean_comment,
                media_mode,
                media_modes,
                active_attachment_idx,
                unavailable_file_info,
                children,
            })),
        });
    }

    out
}

/// Convenience wrapper projecting the recursive `NestedReplyPath` tree over a [`PostStream`] and
/// [`StreamIndexData`].
pub fn project_stream_nested_replies<'a>(
    session: &'a TabSession,
    stream: &'a PostStream<'a>,
    stream_index: &'a StreamIndexData,
    is_container: bool,
    parent_path: &[u64],
    for_screenshot: bool,
) -> Vec<ProjectedNestedReply<'a>> {
    let host_board = if is_container {
        ""
    } else {
        stream.get(0).map(|i| i.board_code).unwrap_or("")
    };
    project_nested_replies(
        session,
        host_board,
        parent_path,
        &stream_index.replies_map,
        Some(&stream_index.clean_comments),
        for_screenshot,
        &|no| {
            stream_index
                .post_index_by_no
                .get(&no)
                .and_then(|&idx| stream.get(idx))
                .or_else(|| stream.find_by_no(no))
                .map(|found| LocalNestedPost {
                    post: found.post,
                    board_code: found.board_code,
                    thread_no: found.thread_no,
                    show_board_code: is_container,
                })
        },
    )
}

/// Builds the canonical [`UniversalCardSpec`] for a resolved [`ProjectedNestedPost`].
#[allow(clippy::too_many_arguments)]
pub fn build_projected_nested_post_spec<'a>(
    node: &'a ProjectedNestedPost<'a>,
    font_scale: f32,
    padding: CardPadding,
    for_screenshot: bool,
    media_override: Option<CardMediaSpec>,
    max_expanded_height: f32,
    deeper_min_inner_width: f32,
    extra_children_height: f32,
    timestamp_display_mode: scry_core::TimestampDisplayMode,
) -> UniversalCardSpec<'a> {
    let scale = font_scale.clamp(0.5, 3.0);
    let (badge_font, badge_h_pad) = post_badge_metrics(scale);

    let mut leading_items = Vec::new();
    if let Some(ref lbl) = node.source_pill_label {
        leading_items.push(HeaderItemSpec {
            label: Cow::Borrowed(lbl.as_str()),
            font_size: badge_font,
            horizontal_padding: badge_h_pad,
        });
    }

    let mut right_items = Vec::new();
    if !for_screenshot {
        right_items.push(HeaderItemSpec {
            label: Cow::Borrowed("✕"),
            font_size: badge_font,
            horizontal_padding: badge_h_pad,
        });
    }

    let has_override = media_override.is_some();
    let media = media_override.unwrap_or_else(|| {
        post_media_spec_from_metadata(node.post, 110.0, max_expanded_height, node.media_mode)
    });

    let sample_reply_label = node.replies.first().map(|&first_no| {
        let has_you = node
            .you_posts
            .is_some_and(|ym| node.replies.iter().any(|r| ym.contains_key(r)));
        let disp = format_post_key_display(first_no);
        if has_you {
            Cow::Owned(format!(">>{disp} (You)"))
        } else {
            Cow::Owned(format!(">>{disp}"))
        }
    });

    let spec = build_post_universal_card_spec(PostCardSpecParams {
        post: node.post,
        font_scale: scale,
        is_compact: false,
        padding,
        number_prefix: &node.number_prefix,
        has_number_button: !for_screenshot,
        has_select_button: false,
        has_delete_button: false,
        is_you: node.is_you,
        quotes_you: node.quotes_you,
        is_matched: false,
        show_op_badge: false,
        show_sticky_badge: false,
        show_deleted_badge: false,
        timestamp_display_mode,
        leading_header_items: &leading_items,
        trailing_header_items: &[],
        right_header_items: &right_items,
        show_file_info: node.post.archive_media_unavailable,
        file_info_override: Some(
            node.unavailable_file_info
                .as_deref()
                .map(Cow::Borrowed),
        ),
        has_delete_bar: false,
        media,
        show_subject_when_compact: false,
        replies_count: node.replies.len(),
        sample_reply_label,
        clean_comment: node.clean_comment,
        you_posts: node.you_posts,
        body_max_collapsed_height: None,
        is_body_expanded: false,
        footer_min_width: 0.0,
        extra_children_height,
        min_inner_width: deeper_min_inner_width,
    });
    if !has_override && node.media_modes.len() >= 2 {
        let items: Vec<CardMediaSpec> = node
            .media_modes
            .iter()
            .enumerate()
            .filter_map(|(idx, &mode)| {
                node.post.attachment_at(idx).map(|att| {
                    attachment_media_spec_from_metadata(&att, 110.0, max_expanded_height, mode)
                })
            })
            .collect();
        spec.with_media_items(items)
    } else {
        spec
    }
}

/// Recursively computes the combined vertical height (including `8.0`px inter-card spacing) of
/// projected inline `NestedReplyPath` cards using toolkit-free `UniversalCardSpec` math.
pub fn estimate_nested_replies_height_headless(
    nodes: &[ProjectedNestedReply<'_>],
    font_scale: f32,
    width_mode: PostCardWidthMode,
    max_card_width: f32,
    viewport_width: f32,
    viewport_height: f32,
) -> (f32, f32) {
    if nodes.is_empty() {
        return (0.0, 0.0);
    }
    let scale = font_scale.clamp(0.5, 3.0);
    let nested_vp_w = (viewport_width - 38.0).max(200.0);
    let nested_max_exp_h = (viewport_height - 110.0).max(200.0);
    let mut total_h = 0.0_f32;
    let mut max_child_w = 0.0_f32;

    for (idx, node) in nodes.iter().enumerate() {
        if idx > 0 {
            total_h += 8.0;
        }
        let (card_w, card_h) = match &node.kind {
            ProjectedNestedKind::Status { .. } => (0.0, (36.0 * scale).max(32.0)),
            ProjectedNestedKind::CloudflareChallenge { .. } => (0.0, (132.0 * scale).max(110.0)),
            ProjectedNestedKind::Post(p) => {
                let (deeper_h, deeper_min_w) = estimate_nested_replies_height_headless(
                    &p.children,
                    scale,
                    width_mode,
                    max_card_width,
                    nested_vp_w,
                    viewport_height,
                );
                let spec = build_projected_nested_post_spec(
                    p,
                    scale,
                    8.0.into(),
                    false,
                    None,
                    nested_max_exp_h,
                    deeper_min_w,
                    deeper_h,
                    scry_core::TimestampDisplayMode::SystemTime,
                );
                let (_, outer_w, h) = compute_universal_card_geometry(
                    &spec,
                    width_mode,
                    max_card_width,
                    nested_vp_w,
                    viewport_height,
                    24.0,
                    width_mode == PostCardWidthMode::Tight,
                    None,
                );
                (outer_w + scry_core::NESTED_CARD_RAIL_INDENT, h)
            }
        };
        total_h += card_h;
        max_child_w = max_child_w.max(card_w);
    }
    (total_h, max_child_w)
}

/// Scalar viewport and width-mode parameters for stream `PostCard` geometry estimation.
#[derive(Debug, Clone, Copy)]
pub struct StreamPostGeometryParams {
    pub is_container: bool,
    pub font_scale: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub width_mode: PostCardWidthMode,
    pub max_card_width: f32,
    pub timestamp_display_mode: scry_core::TimestampDisplayMode,
    pub for_screenshot: bool,
}

/// Computes `(extra_height, min_inner_width)` contributed by inline `LinkEmbed` cards in a
/// post's cleaned comment body.
pub fn estimate_post_link_embeds_geometry(
    clean_comment: Option<&str>,
    session: &TabSession,
    effective_mode: scry_core::LinkEmbedMode,
    font_scale: f32,
    for_screenshot: bool,
) -> (f32, f32) {
    if effective_mode == scry_core::LinkEmbedMode::Off {
        return (0.0, 0.0);
    }
    let Some(text) = clean_comment.filter(|s| !s.is_empty()) else {
        return (0.0, 0.0);
    };
    let embeds = scry_core::extract_embed_keys_from_text(text);
    if embeds.is_empty() {
        return (0.0, 0.0);
    }
    let mut total_h = 0.0f32;
    let mut any_visible = false;
    for (key, _raw_url) in &embeds {
        let state = session
            .link_embed_state(key)
            .cloned()
            .unwrap_or(scry_core::LinkEmbedState::Unloaded);
        let h = scry_core::estimate_link_embed_height(&state, font_scale, for_screenshot);
        if h > 0.0 {
            total_h += h + scry_core::LINK_EMBED_VERTICAL_GAP_PX;
            any_visible = true;
        }
    }
    let min_w = if any_visible {
        (scry_core::LINK_EMBED_MIN_CARD_WIDTH_PX * font_scale.clamp(0.5, 3.0)).round()
    } else {
        0.0
    };
    (total_h, min_w)
}

/// Builds the canonical [`UniversalCardSpec`] for a root stream `PostCard` (`Thread` or
/// `PluginMerged` `Container`), including real compact header badges, formatted file info,
/// `CardMediaSpec`, and recursive `NestedReplyPath` children height.
pub fn build_stream_post_universal_card_spec<'a>(
    session: &'a TabSession,
    stream: Option<&'a PostStream<'a>>,
    item: &'a StreamPostRef<'a>,
    stream_index: &'a StreamIndexData,
    params: StreamPostGeometryParams,
    is_matched: bool,
) -> UniversalCardSpec<'a> {
    let scale = params.font_scale.clamp(0.5, 3.0);
    let vw = if params.viewport_width > 120.0 {
        params.viewport_width
    } else if session.viewport_width() > 120.0 {
        session.viewport_width()
    } else {
        900.0
    };
    let vh = if params.viewport_height > 120.0 {
        params.viewport_height
    } else if session.viewport_height() > 120.0 {
        session.viewport_height()
    } else {
        700.0
    };

    let post = item.post;
    let post_key = post.stream_key();
    if !session.is_filter_stub_expanded(post_key) {
        let vis = session.cached_or_default_stream_visibility();
        if let Some(reason) = vis.collapsed_stub_reasons.get(&post_key) {
            return UniversalCardSpec::from_collapsed_stub(
                &scry_core::CollapsedCardStubSpec::new(
                    crate::model::filter::format_post_stub_subject(post),
                    Some(Cow::Owned(reason.clone())),
                ),
                scale,
                8.0.into(),
                is_matched,
            );
        }
    }
    let media_mode = if post.has_file() && !session.is_media_expansion_empty() {
        session.media_expansion_mode_at_path(&[post_key])
    } else {
        MediaExpansionMode::Thumbnail
    };
    let max_thumb_box = if params.is_container { 175.0 } else { 200.0 };
    let max_exp_h = (vh - 140.0).max(120.0);

    let is_you = session.is_post_you(item.board_code, post);
    let quotes_you = session.post_quotes_you(item.board_code, post);
    let mut leading_items = Vec::new();
    if params.is_container {
        leading_items.push(
            source_thread_badge_for_site(
                item.site_id,
                session.active_site_id(),
                item.board_code,
                item.thread_no,
                scale,
            )
            .to_header_item_spec(),
        );
    }

    let media = post_media_spec_from_metadata(post, max_thumb_box, max_exp_h, media_mode);
    let replies = stream_index
        .replies_map
        .get(&post_key)
        .map_or(&[][..], Vec::as_slice);
    let sample_reply_label = replies.first().map(|&first_no| {
        let has_you = replies.iter().any(|r_no| session.you_posts().contains_key(r_no));
        let disp = format_post_key_display(first_no);
        if has_you {
            Cow::Owned(format!(">>{disp} (You)"))
        } else {
            Cow::Owned(format!(">>{disp}"))
        }
    });

    let clean_comment = stream_index
        .clean_comments
        .get(&post_key)
        .map(String::as_str);

    let (extra_children_height, nested_min_inner_width) = if session.nested_quotes().is_empty()
        || !session
            .nested_quotes()
            .iter()
            .any(|(p, _)| p.first().copied() == Some(post_key))
    {
        (0.0, 0.0)
    } else if let Some(s_ref) = stream {
        let projected = project_stream_nested_replies(
            session,
            s_ref,
            stream_index,
            params.is_container,
            &[post_key],
            false,
        );
        estimate_nested_replies_height_headless(
            &projected,
            scale,
            params.width_mode,
            params.max_card_width,
            vw,
            vh,
        )
    } else {
        let fallback_stream = session.post_stream_with_board(if params.is_container {
            ""
        } else {
            item.board_code
        });
        if let Some(ref fb_stream) = fallback_stream {
            let projected = project_stream_nested_replies(
                session,
                fb_stream,
                stream_index,
                params.is_container,
                &[post_key],
                false,
            );
            estimate_nested_replies_height_headless(
                &projected,
                scale,
                params.width_mode,
                params.max_card_width,
                vw,
                vh,
            )
        } else {
            (0.0, 0.0)
        }
    };

    let has_delete_bar = session
        .delete_confirm()
        .is_some_and(|dc| dc.post_no == post.no);

    let (embed_extra_h, embed_min_w) = estimate_post_link_embeds_geometry(
        clean_comment,
        session,
        session.effective_link_embed_mode(),
        scale,
        params.for_screenshot,
    );

    let spec = build_post_universal_card_spec(PostCardSpecParams {
        post,
        font_scale: scale,
        is_compact: false,
        padding: 8.0.into(),
        number_prefix: "#",
        has_number_button: true,
        has_select_button: true,
        has_delete_button: true,
        is_you,
        quotes_you,
        is_matched,
        show_op_badge: true,
        show_sticky_badge: true,
        show_deleted_badge: true,
        timestamp_display_mode: params.timestamp_display_mode,
        leading_header_items: &leading_items,
        trailing_header_items: &[],
        right_header_items: &[],
        show_file_info: true,
        file_info_override: None,
        has_delete_bar,
        media,
        show_subject_when_compact: false,
        replies_count: replies.len(),
        sample_reply_label,
        clean_comment,
        you_posts: Some(session.you_posts()),
        body_max_collapsed_height: None,
        is_body_expanded: false,
        footer_min_width: 0.0,
        extra_children_height: extra_children_height + embed_extra_h,
        min_inner_width: nested_min_inner_width.max(embed_min_w),
    });
    if post.attachment_count() >= 2 {
        spec.with_media_items(post_media_items_spec_from_metadata(
            session,
            &[post_key],
            post,
            max_thumb_box,
            max_exp_h,
        ))
    } else {
        spec
    }
}

/// Computes `(outer_width, outer_height)` for a stream `PostCard` with an optional toolkit
/// [`TextMeasurer`] (`None` for deterministic headless estimation).
#[allow(clippy::too_many_arguments)]
pub fn compute_stream_post_card_geometry_with_measurer(
    session: &TabSession,
    stream: Option<&PostStream<'_>>,
    item: &StreamPostRef<'_>,
    stream_index: &StreamIndexData,
    params: StreamPostGeometryParams,
    is_matched: bool,
    exact_shaping: bool,
    measurer: Option<&dyn TextMeasurer>,
) -> (f32, f32) {
    let vw = if params.viewport_width > 120.0 {
        params.viewport_width
    } else if session.viewport_width() > 120.0 {
        session.viewport_width()
    } else {
        900.0
    };
    let vh = if params.viewport_height > 120.0 {
        params.viewport_height
    } else if session.viewport_height() > 120.0 {
        session.viewport_height()
    } else {
        700.0
    };
    let normalized = StreamPostGeometryParams {
        viewport_width: vw,
        viewport_height: vh,
        ..params
    };
    let spec = build_stream_post_universal_card_spec(
        session,
        stream,
        item,
        stream_index,
        normalized,
        is_matched,
    );
    let (_, outer_w, outer_h) = compute_universal_card_geometry(
        &spec,
        normalized.width_mode,
        normalized.max_card_width,
        vw,
        vh,
        24.0,
        exact_shaping,
        measurer,
    );
    (outer_w, outer_h)
}

/// Estimates `PostCard` height using canonical `UniversalCardSpec` header/media/nested specs and
/// deterministic character-width math (`None` measurer) for toolkit-free `ChanCore` focus clamping.
pub fn estimate_stream_post_height_headless(
    session: &TabSession,
    item: &StreamPostRef<'_>,
    is_container: bool,
    stream_index: &StreamIndexData,
    font_scale: f32,
    width_mode: PostCardWidthMode,
    max_card_width: f32,
) -> f32 {
    compute_stream_post_card_geometry_with_measurer(
        session,
        None,
        item,
        stream_index,
        StreamPostGeometryParams {
            is_container,
            font_scale,
            viewport_width: session.viewport_width(),
            viewport_height: session.viewport_height(),
            width_mode,
            max_card_width,
            timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
            for_screenshot: false,
        },
        false,
        false,
        None,
    )
    .1
}

/// Card-layout parameters shared by Chan viewport synchronization and minimap scrubbing.
#[derive(Debug, Clone, Copy)]
pub struct PostCardLayoutParams {
    pub font_scale: f32,
    pub width_mode: PostCardWidthMode,
    pub max_card_width: f32,
}

impl PostCardLayoutParams {
    /// Builds [`PostCardLayoutParams`] directly from [`crate::model::settings::AppSettings`].
    pub fn from_settings(settings: &crate::model::settings::AppSettings) -> Self {
        Self::with_font_scale(settings, settings.effective_post_font_scale())
    }

    /// Builds [`PostCardLayoutParams`] from [`crate::model::settings::AppSettings`] with an
    /// explicit view `font_scale` override.
    pub fn with_font_scale(
        settings: &crate::model::settings::AppSettings,
        font_scale: f32,
    ) -> Self {
        Self {
            font_scale,
            width_mode: settings.post_card_width_mode,
            max_card_width: settings.effective_post_card_max_width(),
        }
    }

    /// Builds a [`crate::model::session::HeadlessBoundsLayoutKey`] for per-tab bounds caching.
    pub fn cache_key(self) -> crate::model::session::HeadlessBoundsLayoutKey {
        crate::model::session::HeadlessBoundsLayoutKey {
            font_scale_bits: self.font_scale.to_bits(),
            width_mode: self.width_mode,
            max_card_width_bits: self.max_card_width.to_bits(),
        }
    }
}

/// Clamps `session.focused_idx` into the visible scroll viewport using toolkit-free `UniversalCardSpec` math.
pub fn clamp_focus_to_viewport_headless(
    session: &mut TabSession,
    tab_kind: &TabKind,
    filters: &[FilterRule],
    font_scale: f32,
    width_mode: PostCardWidthMode,
    max_card_width: f32,
) -> bool {
    sync_viewport_headless(
        session,
        tab_kind,
        filters,
        PostCardLayoutParams {
            font_scale,
            width_mode,
            max_card_width,
        },
        true,
    )
}

/// Updates `session.stream().viewport_index_band` (and optionally clamps `focused_idx` when
/// `clamp_focus` is `true`) using toolkit-free `UniversalCardSpec` height estimation.
pub fn sync_viewport_headless(
    session: &mut TabSession,
    tab_kind: &TabKind,
    filters: &[FilterRule],
    layout: PostCardLayoutParams,
    clamp_focus: bool,
) -> bool {
    session.sync_viewport_with_estimator_cached(
        tab_kind,
        filters,
        Some(layout.cache_key()),
        |model_session, item, item_is_container, stream_index| {
            estimate_stream_post_height_headless(
                model_session,
                item,
                item_is_container,
                stream_index,
                layout.font_scale,
                layout.width_mode,
                layout.max_card_width,
            )
        },
        clamp_focus,
    )
}

/// Scrubs a Chan post stream to minimap `ratio` (`0.0..=1.0`), estimating the exact pixel scroll
/// offset for the target visible item on variable-height streams and seeding `viewport_index_band`
/// immediately so the minimap viewport band aligns on the very first frame.
pub fn scrub_minimap_ratio_headless(
    session: &mut TabSession,
    tab_kind: &TabKind,
    filters: &[FilterRule],
    ratio: f32,
    vis_total: usize,
    layout: PostCardLayoutParams,
) -> (usize, f32) {
    let (vis_idx, linear_y) = session.scrub_minimap_ratio(ratio, vis_total, 140.0);
    if let Some(target) = session.estimate_scroll_y_for_visible_index(
        tab_kind,
        filters,
        vis_idx,
        layout.cache_key(),
        |model_session, item, item_is_container, stream_index| {
            estimate_stream_post_height_headless(
                model_session,
                item,
                item_is_container,
                stream_index,
                layout.font_scale,
                layout.width_mode,
                layout.max_card_width,
            )
        },
    ) {
        session.set_scroll_y(target.target_y);
        session.update_viewport_index_band(&target.raw_bounds, target.raw_total_h);
        (vis_idx, target.target_y)
    } else {
        (vis_idx, linear_y)
    }
}

/// Canonical outer pixel width (`190.0`px) for a `Gallery` grid card across Iced and `egui`.
pub const GALLERY_CARD_OUTER_WIDTH: f32 = 190.0;
/// Canonical thumbnail bounding box (`150.0`px) inside a `Gallery` grid card.
pub const GALLERY_CARD_THUMB_BOX: f32 = 150.0;
pub use scry_core::{
    CATALOG_CARD_INNER_WIDTH, CATALOG_CARD_OUTER_WIDTH, CATALOG_CARD_THUMB_BOX,
    CATALOG_MAX_SUBJECT_ROWS, CATALOG_MAX_TEASER_ROWS, CATALOG_NO_FILE_TIGHT_SLOT_H,
    GRID_CARD_GAP, GRID_VIEWPORT_PADDING,
};

/// Media type badge overlaid on the bottom-left corner of a `Gallery` card thumbnail slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryMediaKindPill {
    Mp4,
    Webm,
    Gif,
}

impl GalleryMediaKindPill {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "▶ MP4",
            Self::Webm => "▶ WEBM",
            Self::Gif => "▶ GIF",
        }
    }
}

/// Canonical overlaid corner pills for a `Gallery` thumbnail slot (`SPOILER` top-left,
/// `MP4`/`WEBM`/`GIF` bottom-left), rendered inside the thumbnail overlay so outer card
/// dimensions never change when pills are present.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GalleryOverlayPills {
    pub spoiler_top_left: Option<&'static str>,
    pub media_kind_bottom_left: Option<GalleryMediaKindPill>,
}

impl GalleryOverlayPills {
    pub const fn has_any(self) -> bool {
        self.spoiler_top_left.is_some() || self.media_kind_bottom_left.is_some()
    }
}

/// Projects [`GalleryOverlayPills`] from raw attachment flags (`is_video`, `ext`, `is_spoiler`).
pub fn project_attachment_overlay_pills(
    is_video: bool,
    ext: Option<&str>,
    is_spoiler: bool,
) -> GalleryOverlayPills {
    let media_kind_bottom_left = if is_video {
        if ext.is_some_and(|e| e.eq_ignore_ascii_case(".mp4")) {
            Some(GalleryMediaKindPill::Mp4)
        } else {
            Some(GalleryMediaKindPill::Webm)
        }
    } else if ext.is_some_and(|e| e.eq_ignore_ascii_case(".gif")) {
        Some(GalleryMediaKindPill::Gif)
    } else {
        None
    };

    GalleryOverlayPills {
        spoiler_top_left: is_spoiler.then_some("SPOILER"),
        media_kind_bottom_left,
    }
}

/// Projects [`GalleryOverlayPills`] for `attachment_idx` on `post`.
pub fn project_post_attachment_overlay_pills(
    post: &Post,
    attachment_idx: usize,
) -> GalleryOverlayPills {
    if let Some(att) = post.attachment_at(attachment_idx) {
        return project_attachment_overlay_pills(
            att.is_video(),
            Some(att.ext.as_str()),
            att.spoiler,
        );
    }
    project_gallery_overlay_pills(post)
}

/// Projects [`GalleryOverlayPills`] for `post`.
pub fn project_gallery_overlay_pills(post: &Post) -> GalleryOverlayPills {
    project_attachment_overlay_pills(post.is_video(), post.ext.as_deref(), post.is_spoiler())
}

/// Canonical toolkit-free dimensions for a `Gallery` grid card under `GalleryLayoutMode`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GalleryCardMetrics {
    pub outer_width: f32,
    pub header_h: f32,
    pub thumb_w: f32,
    pub thumb_h: f32,
    pub slot_h: f32,
    pub fname_h: f32,
    pub meta_h: f32,
    pub iced_outer_height: f32,
    pub egui_outer_height: f32,
}

/// Computes exact `Gallery` card metrics from attachment dimensions and `GalleryLayoutMode`.
pub fn compute_gallery_card_metrics(
    tn_w: Option<u32>,
    tn_h: Option<u32>,
    orig_w: Option<u32>,
    orig_h: Option<u32>,
    font_scale: f32,
    layout_mode: crate::model::settings::GalleryLayoutMode,
) -> GalleryCardMetrics {
    let scale = font_scale.clamp(0.5, 3.0);
    let header_h = (16.0 * scale).round().max(14.0);
    let fname_h = (15.0 * scale).round().max(13.0);
    let meta_h = (14.0 * scale).round().max(12.0);
    let (thumb_w, thumb_h) = scry_core::compute_thumbnail_pixel_dims(
        tn_w,
        tn_h,
        orig_w,
        orig_h,
        GALLERY_CARD_THUMB_BOX,
    );
    let slot_h = match layout_mode {
        crate::model::settings::GalleryLayoutMode::Tight => thumb_h.max(28.0),
        crate::model::settings::GalleryLayoutMode::Fixed => GALLERY_CARD_THUMB_BOX,
    };
    let content_sum = header_h + slot_h + fname_h + meta_h;
    GalleryCardMetrics {
        outer_width: GALLERY_CARD_OUTER_WIDTH,
        header_h,
        thumb_w,
        thumb_h,
        slot_h,
        fname_h,
        meta_h,
        iced_outer_height: content_sum + 28.0,
        egui_outer_height: content_sum + 30.0,
    }
}

/// Computes exact `Gallery` card metrics for `attachment_idx` on `post`.
pub fn compute_post_attachment_gallery_card_metrics(
    post: &Post,
    attachment_idx: usize,
    font_scale: f32,
    layout_mode: crate::model::settings::GalleryLayoutMode,
) -> GalleryCardMetrics {
    if let Some(att) = post.attachment_at(attachment_idx) {
        return compute_gallery_card_metrics(
            att.tn_w,
            att.tn_h,
            att.w,
            att.h,
            font_scale,
            layout_mode,
        );
    }
    compute_post_gallery_card_metrics(post, font_scale, layout_mode)
}

/// Computes exact `Gallery` card metrics for `post`.
pub fn compute_post_gallery_card_metrics(
    post: &Post,
    font_scale: f32,
    layout_mode: crate::model::settings::GalleryLayoutMode,
) -> GalleryCardMetrics {
    compute_gallery_card_metrics(
        post.tn_w,
        post.tn_h,
        post.w,
        post.h,
        font_scale,
        layout_mode,
    )
}

/// Computes exact `Gallery` card metrics for a specific [`PostAttachment`].
pub fn compute_attachment_gallery_card_metrics(
    att: &PostAttachment,
    font_scale: f32,
    layout_mode: crate::model::settings::GalleryLayoutMode,
) -> GalleryCardMetrics {
    compute_gallery_card_metrics(att.tn_w, att.tn_h, att.w, att.h, font_scale, layout_mode)
}

/// Canonical per-attachment tile descriptor projected for `Gallery` mode (`0..N` tiles per post).
#[derive(Debug, Clone)]
pub struct GalleryTileRef<'a> {
    pub item: StreamPostRef<'a>,
    pub attachment_idx: usize,
    pub attachment_count: usize,
    pub attachment: Cow<'a, PostAttachment>,
    pub tile_key: u64,
}

/// Projects visible stream posts into `0..N` [`GalleryTileRef`] tiles (one tile per [`PostAttachment`]).
pub fn project_gallery_tiles<'a>(
    stream: &PostStream<'a>,
    visible_indices: &[usize],
) -> Vec<GalleryTileRef<'a>> {
    let mut tiles = Vec::with_capacity(visible_indices.len());
    for &idx in visible_indices {
        let Some(item) = stream.get(idx) else {
            continue;
        };
        let count = item.post.attachment_count();
        if count == 0 {
            continue;
        };
        let pk = item.post.stream_key();
        for att_idx in 0..count {
            if let Some(att) = item.post.attachment_at(att_idx) {
                tiles.push(GalleryTileRef {
                    item,
                    attachment_idx: att_idx,
                    attachment_count: count,
                    attachment: att,
                    tile_key: TabSession::gallery_tile_item_key(pk, att_idx),
                });
            }
        }
    }
    tiles
}

/// Projects `Gallery` tiles across `stream` restricted to `post_nos` (for `PostScreenshot` in `Gallery` mode).
pub fn project_stream_gallery_tiles_for_posts<'a>(
    stream: &PostStream<'a>,
    post_nos: &[u64],
) -> Vec<GalleryTileRef<'a>> {
    let mut tiles = Vec::new();
    for item in stream.iter() {
        let pk = item.post.stream_key();
        if !post_nos.contains(&pk) && !post_nos.contains(&item.post.no) {
            continue;
        }
        let count = item.post.attachment_count();
        for att_idx in 0..count {
            if let Some(att) = item.post.attachment_at(att_idx) {
                tiles.push(GalleryTileRef {
                    item,
                    attachment_idx: att_idx,
                    attachment_count: count,
                    attachment: att,
                    tile_key: TabSession::gallery_tile_item_key(pk, att_idx),
                });
            }
        }
    }
    tiles
}

/// Canonical toolkit-free dimensions for a `Catalog` grid card under `GalleryLayoutMode`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CatalogCardMetrics {
    pub outer_width: f32,
    pub inner_width: f32,
    pub s_title: f32,
    pub s_com: f32,
    pub s_stats: f32,
    pub stats_h: f32,
    pub teaser_row_h: f32,
    pub max_text_h: f32,
    pub thumb_w: f32,
    pub thumb_h: f32,
    pub slot_h: f32,
    pub estimated_teaser_h: f32,
    pub iced_outer_height: f32,
    pub egui_outer_height: f32,
}

fn estimate_wrapped_teaser_rows(text_str: &str, font_size: f32, wrap_width: f32, max_rows: usize) -> usize {
    if max_rows == 0 {
        return 0;
    }
    let trimmed = text_str.trim();
    if trimmed.is_empty() {
        return 0;
    }
    let chars_per_row = (wrap_width / (font_size * 0.54).max(1.0)).floor().max(10.0) as usize;
    if trimmed.len() >= chars_per_row.saturating_mul(max_rows + 2) {
        return max_rows;
    }
    let mut rows = 0usize;
    for line in trimmed.split('\n') {
        let count = line.chars().count();
        rows += if count == 0 {
            1
        } else {
            count.div_ceil(chars_per_row)
        };
        if rows >= max_rows {
            return max_rows;
        }
    }
    rows.clamp(1, max_rows)
}

/// Computes canonical `Catalog` card metrics (`Tight` vs `Fixed`) from thread metadata and optional
/// `measurer`.
#[allow(clippy::too_many_arguments)]
pub fn compute_catalog_card_metrics(
    has_file: bool,
    tn_w: Option<u32>,
    tn_h: Option<u32>,
    orig_w: Option<u32>,
    orig_h: Option<u32>,
    clean_sub: &str,
    clean_com: &str,
    font_scale: f32,
    layout_mode: crate::model::settings::GalleryLayoutMode,
    measurer: Option<&dyn TextMeasurer>,
) -> CatalogCardMetrics {
    let scale = font_scale.clamp(0.5, 3.0);
    let s_title = (12.0 * scale).round();
    let s_com = (11.0 * scale).round();
    let s_stats = (10.0 * scale).round();
    let stats_h = (16.0 * scale).round().max(14.0);
    let teaser_row_h = (16.0 * scale).round().max(11.0);
    let max_text_h = (CATALOG_MAX_TEASER_ROWS as f32) * teaser_row_h;
    let wrap_w = (CATALOG_CARD_INNER_WIDTH - 4.0).max(140.0);

    let (thumb_w, thumb_h) = if has_file {
        scry_core::compute_thumbnail_pixel_dims(
            tn_w,
            tn_h,
            orig_w,
            orig_h,
            CATALOG_CARD_THUMB_BOX,
        )
    } else {
        match layout_mode {
            crate::model::settings::GalleryLayoutMode::Tight => {
                (CATALOG_CARD_THUMB_BOX, CATALOG_NO_FILE_TIGHT_SLOT_H)
            }
            crate::model::settings::GalleryLayoutMode::Fixed => {
                (CATALOG_CARD_THUMB_BOX, CATALOG_CARD_THUMB_BOX)
            }
        }
    };
    let slot_h = match layout_mode {
        crate::model::settings::GalleryLayoutMode::Tight => {
            if has_file {
                thumb_h.max(28.0)
            } else {
                CATALOG_NO_FILE_TIGHT_SLOT_H
            }
        }
        crate::model::settings::GalleryLayoutMode::Fixed => CATALOG_CARD_THUMB_BOX,
    };

    let estimated_teaser_h = match layout_mode {
        crate::model::settings::GalleryLayoutMode::Fixed => max_text_h,
        crate::model::settings::GalleryLayoutMode::Tight => {
            let sub_rows = if clean_sub.trim().is_empty() {
                0
            } else if let Some(m) = measurer {
                let sz = m.measure_text(clean_sub.trim(), s_title, wrap_w);
                ((sz.height / (s_title * 1.25).max(1.0)).ceil() as usize)
                    .clamp(1, CATALOG_MAX_SUBJECT_ROWS)
            } else {
                estimate_wrapped_teaser_rows(clean_sub, s_title, wrap_w, CATALOG_MAX_SUBJECT_ROWS)
            };
            let rem_com = CATALOG_MAX_TEASER_ROWS.saturating_sub(sub_rows);
            let com_rows = if clean_com.trim().is_empty() || rem_com == 0 {
                0
            } else if let Some(m) = measurer
                && clean_com.len() < 240
            {
                let sz = m.measure_text(clean_com.trim(), s_com, wrap_w);
                ((sz.height / (s_com * 1.25).max(1.0)).ceil() as usize).clamp(1, rem_com)
            } else {
                estimate_wrapped_teaser_rows(clean_com, s_com, wrap_w, rem_com)
            };
            (((sub_rows + com_rows).min(CATALOG_MAX_TEASER_ROWS)) as f32) * teaser_row_h
        }
    };

    let inner_children_h = if estimated_teaser_h > 0.0 {
        slot_h + 4.0 + stats_h + 4.0 + estimated_teaser_h
    } else {
        slot_h + 4.0 + stats_h
    };

    CatalogCardMetrics {
        outer_width: CATALOG_CARD_OUTER_WIDTH,
        inner_width: CATALOG_CARD_INNER_WIDTH,
        s_title,
        s_com,
        s_stats,
        stats_h,
        teaser_row_h,
        max_text_h,
        thumb_w,
        thumb_h,
        slot_h,
        estimated_teaser_h,
        iced_outer_height: inner_children_h + 16.0,
        egui_outer_height: inner_children_h + 18.0,
    }
}

/// Computes canonical `Catalog` card metrics for a [`crate::model::api::catalog::CatalogThread`].
pub fn compute_catalog_thread_card_metrics(
    thread: &crate::model::api::catalog::CatalogThread,
    font_scale: f32,
    layout_mode: crate::model::settings::GalleryLayoutMode,
    measurer: Option<&dyn TextMeasurer>,
) -> CatalogCardMetrics {
    compute_catalog_card_metrics(
        thread.has_file(),
        thread.tn_w,
        thread.tn_h,
        thread.w,
        thread.h,
        thread.clean_sub(),
        thread.clean_com(),
        font_scale,
        layout_mode,
        measurer,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use crate::model::api::Thread;
    use crate::model::api::post::{encode_archive_subpost_key, encode_cross_thread_child_key};
    use crate::model::tab::ChanTabKindExt;

    #[test]
    fn test_canonical_post_card_badges_file_info_and_recursive_nested_projection() {
        // 1. Compact single-row badge metrics (10pt / 8px horizontal padding scaled by font_scale)
        assert_eq!(post_badge_metrics(1.0), (10.0, 8.0));
        assert_eq!(post_badge_metrics(1.5), (15.0, 12.0));

        let op_post = Post {
            no: 5000,
            subnum: 0,
            resto: 0,
            sticky: Some(1),
            deleted: Some(1),
            tim: Some(1700000000123),
            filename: Some("diagram".to_string()),
            ext: Some(".png".to_string()),
            fsize: Some(65_536),
            w: Some(1920),
            h: Some(1080),
            spoiler: Some(1),
            archive_media_unavailable: true,
            ..Default::default()
        };
        let badges = project_post_status_badges(&op_post, 1.25, true, true, true, true, true);
        let kinds: Vec<PostBadgeKind> = badges.iter().map(|b| b.kind).collect();
        assert_eq!(
            kinds,
            vec![
                PostBadgeKind::You,
                PostBadgeKind::Op,
                PostBadgeKind::Sticky,
                PostBadgeKind::Deleted,
            ],
            "is_you takes precedence over quotes_you and emits all enabled OP status pills in canonical order"
        );
        for b in &badges {
            assert_eq!(b.font_size, 13.0);
            assert_eq!(b.horizontal_padding, 10.0);
        }
        let ghost_reply = Post {
            no: 5000,
            subnum: 1,
            resto: 5000,
            ..Default::default()
        };
        let ghost_badges =
            project_post_status_badges(&ghost_reply, 1.0, false, true, true, true, true);
        let ghost_kinds: Vec<PostBadgeKind> = ghost_badges.iter().map(|b| b.kind).collect();
        assert_eq!(
            ghost_kinds,
            vec![PostBadgeKind::QuotesYou, PostBadgeKind::Archive]
        );

        // 2. Canonical file-info metadata formatting (dimensions, filesize, spoiler, archive unavailable)
        assert_eq!(
            format_post_file_info(&op_post).as_deref(),
            Some("diagram.png (1920x1080, 64 KB, Spoiler) [File unavailable on archive]")
        );
        let unavail_no_tim = Post {
            no: 5001,
            resto: 5000,
            archive_media_unavailable: true,
            ..Default::default()
        };
        assert_eq!(
            format_post_file_info(&unavail_no_tim).as_deref(),
            Some("[File unavailable on archive]")
        );

        // 3. Recursive NestedReplyPath tree projection: depth <= 12, self-cycle guard,
        //    cross-board (You) isolation, and Resolved / Loading / NotFound / CloudflareChallenge nodes
        let host_thread = Thread::new(vec![
            Post {
                no: 100,
                resto: 0,
                com: Some("Host OP".to_string()),
                ..Default::default()
            },
            Post {
                no: 101,
                resto: 100,
                com: Some(">>100 >>102".to_string()),
                ..Default::default()
            },
            Post {
                no: 102,
                resto: 100,
                com: Some("Nested reply with tall expanded image".to_string()),
                tim: Some(1700000000999),
                filename: Some("tall".to_string()),
                ext: Some(".png".to_string()),
                w: Some(1200),
                h: Some(900),
                tn_w: Some(200),
                tn_h: Some(150),
                ..Default::default()
            },
        ]);
        let mut session = TabSession::with_thread(host_thread);
        session.set_viewport_size(1100.0, 900.0);
        // Host board /g/ marks #999 as (You); cross-board /v/ marks #2002 as (You)
        session.record_live_you_post(Some("g"), 999, "pw");
        let mut v_you = HashMap::new();
        v_you.insert(2002, "pw".to_string());
        session.sync_cross_board_you_map("v", v_you);

        let v_thread = Arc::new(Thread::new(vec![
            Post {
                no: 999,
                resto: 0,
                com: Some("Cross /v/ OP with same post no as /g/ You, quoting >>2002".to_string()),
                ..Default::default()
            },
            Post {
                no: 2002,
                resto: 999,
                com: Some("True /v/ (You) reply".to_string()),
                archive_media_unavailable: true,
                ..Default::default()
            },
        ]));
        session.insert_cross_thread("v", 999, v_thread);

        let ck_resolved_999 = encode_cross_thread_child_key("v", 999);
        let ck_resolved_2002 = encode_cross_thread_child_key("v", 2002);
        let ck_loading = encode_cross_thread_child_key("a", encode_archive_subpost_key(300, 2));
        let ck_not_found = encode_cross_thread_child_key("ck", 404);
        let ck_cf = encode_cross_thread_child_key("jp", 503);

        session.set_cross_quote_state(
            ck_resolved_999,
            CrossQuoteState::Resolved {
                board_code: "v".to_string(),
                thread_no: 999,
                post_key: 999,
            },
        );
        session.set_cross_quote_state(
            ck_resolved_2002,
            CrossQuoteState::Resolved {
                board_code: "v".to_string(),
                thread_no: 999,
                post_key: 2002,
            },
        );
        session.set_cross_quote_state(
            ck_loading,
            CrossQuoteState::Loading {
                board_code: "a".to_string(),
                thread_no: None,
                post_key: encode_archive_subpost_key(300, 2),
            },
        );
        session.set_cross_quote_state(
            ck_not_found,
            CrossQuoteState::NotFound {
                board_code: "ck".to_string(),
                post_key: 404,
            },
        );
        session.set_cross_quote_state(
            ck_cf,
            CrossQuoteState::CloudflareChallenge {
                board_code: "jp".to_string(),
                thread_no: Some(500),
                post_key: 503,
                domain: "arch.b4k.dev".to_string(),
                url: "https://arch.b4k.dev/jp/post/503/".to_string(),
            },
        );

        let _ = session.toggle_quote_at_path(vec![101], 102);
        let _ = session.toggle_quote_at_path(vec![101], 101); // Immediate self-cycle must be ignored
        let _ = session.toggle_quote_at_path(vec![101], ck_resolved_999);
        let _ = session.toggle_quote_at_path(vec![101, ck_resolved_999], ck_resolved_2002);
        let _ = session.toggle_quote_at_path(vec![101], ck_loading);
        let _ = session.toggle_quote_at_path(vec![101], ck_not_found);
        let _ = session.toggle_quote_at_path(vec![101], ck_cf);

        // Build a 15-deep mutual chain [100, 101, 100, 101, ...] to verify depth <= 12 cap
        let mut chain = vec![100_u64];
        for step in 0..15 {
            let next_no = if step % 2 == 0 { 101 } else { 100 };
            let _ = session.toggle_quote_at_path(chain.clone(), next_no);
            chain.push(next_no);
        }

        let tab_kind = TabKind::thread("g", 100, "Host", "4chan");
        let stream_index = session.stream_index();
        {
            let stream = session.post_stream(&tab_kind).expect("stream");
            let projected_101 = project_stream_nested_replies(
                &session,
                &stream,
                &stream_index,
                false,
                &[101],
                false,
            );
            assert_eq!(
                projected_101.len(),
                5,
                "self-cycle 101->101 must be filtered out"
            );

            // Verify cross-board (You) isolation on /v/#999 and child /v/#2002
            let res_node = projected_101
                .iter()
                .find(|n| n.quoted_no == ck_resolved_999)
                .expect("resolved /v/#999");
            let ProjectedNestedKind::Post(ref p999) = res_node.kind else {
                panic!("expected Resolved Post node");
            };
            assert!(
                !p999.is_you,
                "Host /g/ (You) #999 must not mark cross-board /v/#999 as is_you"
            );
            assert!(
                p999.quotes_you,
                "Cross-board /v/#999 quoting /v/#2002 (You) must set quotes_you = true"
            );
            assert_eq!(p999.source_pill_label.as_deref(), Some("/v/#999"));
            assert_eq!(p999.children.len(), 1);
            let ProjectedNestedKind::Post(ref p2002) = p999.children[0].kind else {
                panic!("expected nested child /v/#2002");
            };
            assert!(p2002.is_you);
            assert_eq!(
                p2002.unavailable_file_info.as_deref(),
                Some("[File unavailable on archive]")
            );

            // Verify Loading, NotFound, and CloudflareChallenge projections
            assert!(projected_101.iter().any(|n| matches!(
                &n.kind,
                ProjectedNestedKind::Status {
                    kind: NestedStatusKind::Loading,
                    status_label,
                    ..
                } if status_label == "↳ /a/#300,2 — Fetching thread…"
            )));
            assert!(projected_101.iter().any(|n| matches!(
                &n.kind,
                ProjectedNestedKind::Status {
                    kind: NestedStatusKind::NotFound,
                    status_label,
                    ..
                } if status_label == "↳ /ck/#404 — Not found on remote site or external archives"
            )));
            assert!(projected_101.iter().any(|n| matches!(
                &n.kind,
                ProjectedNestedKind::CloudflareChallenge {
                    domain: "arch.b4k.dev",
                    quote_header,
                    ..
                } if quote_header == "↳ /jp/#503"
            )));

            // Verify depth <= 12 cap on [100, 101, 100, ...]
            let projected_100 = project_stream_nested_replies(
                &session,
                &stream,
                &stream_index,
                false,
                &[100],
                false,
            );
            fn max_path_len(nodes: &[ProjectedNestedReply<'_>]) -> usize {
                nodes
                    .iter()
                    .map(|n| match &n.kind {
                        ProjectedNestedKind::Post(p) if !p.children.is_empty() => {
                            max_path_len(&p.children)
                        }
                        _ => n.path.len(),
                    })
                    .max()
                    .unwrap_or(0)
            }
            assert_eq!(
                max_path_len(&projected_100),
                13,
                "Recursion stops when parent_path.len() > 12 (max child path len == 13, i.e. depth 12)"
            );
        }

        // 4. Headless height estimator uses real nested media geometry rather than flat 165px stub
        let h_thumb = {
            let stream = session.post_stream(&tab_kind).expect("stream");
            let item_101 = stream.get(1).expect("post 101");
            estimate_stream_post_height_headless(
                &session,
                &item_101,
                false,
                &stream_index,
                1.0,
                PostCardWidthMode::Expand,
                0.0,
            )
        };
        let _ = session.toggle_media_at_path(&tab_kind, vec![101, 102], &[], false);
        let h_expanded_nested = {
            let stream = session.post_stream(&tab_kind).expect("stream");
            let item_101 = stream.get(1).expect("post 101");
            estimate_stream_post_height_headless(
                &session,
                &item_101,
                false,
                &stream_index,
                1.0,
                PostCardWidthMode::Expand,
                0.0,
            )
        };
        assert!(
            h_expanded_nested > h_thumb + 250.0,
            "Expanding 1200x900 image inside nested reply [101, 102] must increase headless root height (thumb={h_thumb}, expanded={h_expanded_nested})"
        );
    }

    #[test]
    fn test_format_chan_post_timestamp_modes_and_fallback() {
        let mut fallback_post = Post {
            no: 1,
            time: 0,
            now: Some("01/01/25(Wed)00:00:00".to_string()),
            ..Post::default()
        };
        assert_eq!(
            format_chan_post_timestamp(&fallback_post, scry_core::TimestampDisplayMode::SystemTime)
                .as_deref(),
            Some("01/01/25(Wed)00:00:00")
        );
        fallback_post.now = Some(String::new());
        assert_eq!(
            format_chan_post_timestamp(&fallback_post, scry_core::TimestampDisplayMode::SystemTime),
            None
        );

        let timed_post = Post {
            no: 2,
            time: 1_700_000_000,
            now: Some("11/14/23(Tue)17:13:20".to_string()),
            ..Post::default()
        };
        let expected_sys = scry_plugin_sdk::format_post_timestamp(
            1_700_000_000,
            scry_core::TimestampDisplayMode::SystemTime,
            timed_post.now.as_deref(),
        );
        assert_eq!(
            format_chan_post_timestamp(&timed_post, scry_core::TimestampDisplayMode::SystemTime),
            Some(expected_sys)
        );
        let rel = format_chan_post_timestamp(&timed_post, scry_core::TimestampDisplayMode::Relative);
        assert!(
            rel.as_deref().is_some_and(|s| s.ends_with("ago") || s == "just now"),
            "expected relative timestamp, got {rel:?}"
        );
    }

    #[test]
    fn test_chan_minimap_variable_height_scrub_and_gallery_mode_band_safety() {
        use crate::model::api::Thread;
        use crate::model::session::ThreadViewMode;
        use crate::model::tab::ChanRoute;

        // Build a thread where posts 0..10 have huge long comments (tall cards) and posts 10..40
        // have short 1-line comments so pixel space and item-index space diverge significantly.
        let mut posts = Vec::with_capacity(40);
        let long_com = "This is a very long paragraph repeated many times. ".repeat(35);
        for i in 0..40u64 {
            posts.push(Post {
                no: 1000 + i,
                resto: if i == 0 { 0 } else { 1000 },
                com: Some(if i < 10 {
                    long_com.clone()
                } else {
                    format!("short reply #{i}")
                }),
                tim: if i % 2 == 0 { Some(1_700_000_000 + i) } else { None },
                ext: if i % 2 == 0 { Some(".jpg".to_string()) } else { None },
                w: if i % 2 == 0 { Some(800) } else { None },
                h: if i % 2 == 0 { Some(600) } else { None },
                ..Post::default()
            });
        }
        let mut session = TabSession::default();
        session.set_thread_data(Some(Thread {
            posts,
            ..Thread::default()
        }));
        session.record_scrolled_viewport(0.0, 48.0, 900.0, 600.0, 0.0, false);

        let tab_kind = TabKind::View(ChanRoute::Thread {
            site: "4chan".to_string(),
            board_code: "g".to_string(),
            thread_no: 1000,
            title: String::new(),
        });
        let layout = PostCardLayoutParams {
            font_scale: 1.0,
            width_mode: PostCardWidthMode::Expand,
            max_card_width: 0.0,
        };

        // 1. Scrubbing to ratio = 0.25 (post #10/40) must jump past the 10 tall posts and
        // immediately seed viewport_index_band starting at ~0.25 (not linear pixel ratio).
        let (vis_idx, target_y) =
            scrub_minimap_ratio_headless(&mut session, &tab_kind, &[], 0.25, 40, layout);
        assert_eq!(vis_idx, 10);
        assert!(
            target_y > 1500.0,
            "scrubbing to post #10 past 10 tall cards must jump past their height, got target_y={target_y}"
        );
        let (start_r, end_r) = session
            .stream()
            .effective_viewport_index_ratios()
            .expect("scrub_minimap_ratio_headless must seed viewport_index_band immediately");
        assert!(
            (start_r - 0.25).abs() < 0.03 && end_r > start_r,
            "seeded viewport_index_band must frame post #10 (~0.25), got ({start_r}, {end_r})"
        );

        // 2. Switching to Gallery mode must never populate viewport_index_band from tile bounds.
        session.set_view_mode_raw(ThreadViewMode::Gallery);
        assert_eq!(session.stream().effective_viewport_index_ratios(), None);
        sync_viewport_headless(&mut session, &tab_kind, &[], layout, false);
        assert_eq!(
            session.stream().effective_viewport_index_ratios(),
            None,
            "Gallery mode BandOnly sync must leave viewport_index_band None"
        );
        sync_viewport_headless(&mut session, &tab_kind, &[], layout, true);
        assert_eq!(
            session.stream().effective_viewport_index_ratios(),
            None,
            "Gallery mode clamp sync must leave viewport_index_band None"
        );
    }

    #[test]
    fn test_chan_minimap_drag_1000_posts_uses_bounds_and_item_caches_and_invalidates() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use crate::model::api::Thread;
        use crate::model::tab::ChanRoute;

        let mut posts = Vec::with_capacity(1000);
        for i in 0..1000u64 {
            posts.push(Post {
                no: 5000 + i,
                resto: if i == 0 { 0 } else { 5000 },
                com: Some(format!(
                    "<span class=\"quote\">&gt;post #{i}</span> with some realistic comment text for cache benchmarking."
                )),
                tim: if i % 4 == 0 { Some(1_700_000_000 + i) } else { None },
                ext: if i % 4 == 0 { Some(".jpg".to_string()) } else { None },
                w: if i % 4 == 0 { Some(800) } else { None },
                h: if i % 4 == 0 { Some(600) } else { None },
                ..Post::default()
            });
        }
        let mut session = TabSession::default();
        session.set_thread_data(Some(Thread {
            posts,
            ..Thread::default()
        }));
        session.record_scrolled_viewport(0.0, 48.0, 900.0, 700.0, 0.0, false);

        let tab_kind = TabKind::View(ChanRoute::Thread {
            site: "4chan".to_string(),
            board_code: "g".to_string(),
            thread_no: 5000,
            title: String::new(),
        });
        let layout = PostCardLayoutParams {
            font_scale: 1.0,
            width_mode: PostCardWidthMode::Expand,
            max_card_width: 0.0,
        };

        // Warm headless bounds cache once, then measure 100 consecutive scrub steps.
        let _ = scrub_minimap_ratio_headless(&mut session, &tab_kind, &[], 0.0, 1000, layout);
        let t0 = std::time::Instant::now();
        for step in 1..=100usize {
            let ratio = step as f32 / 100.0;
            let (idx, y) =
                scrub_minimap_ratio_headless(&mut session, &tab_kind, &[], ratio, 1000, layout);
            assert!(idx < 1000 && y.is_finite());
        }
        let elapsed = t0.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(200),
            "100 cached minimap drags on 1,000 posts must be fast, took {elapsed:?}"
        );

        // Verify headless_bounds_cache invalidates when layout_epoch bumps (e.g. post height change).
        let estimate_calls = AtomicUsize::new(0);
        let _ = session.estimate_scroll_y_for_visible_index(
            &tab_kind,
            &[],
            500,
            layout.cache_key(),
            |_, _, _, _| {
                estimate_calls.fetch_add(1, Ordering::Relaxed);
                150.0
            },
        );
        assert_eq!(
            estimate_calls.load(Ordering::Relaxed),
            0,
            "cache hit must skip per-post height estimation"
        );
        session.invalidate_post_layout(5000);
        let _ = session.estimate_scroll_y_for_visible_index(
            &tab_kind,
            &[],
            500,
            layout.cache_key(),
            |_, _, _, _| {
                estimate_calls.fetch_add(1, Ordering::Relaxed);
                150.0
            },
        );
        assert_eq!(
            estimate_calls.load(Ordering::Relaxed),
            1000,
            "layout_epoch bump must invalidate headless_bounds_cache"
        );

        // Verify minimap_items_cache returns the exact same Arc across repeated frames and
        // invalidates when in-page search query changes.
        let vis = session.stream_visibility("g", &[]);
        let build_calls = AtomicUsize::new(0);
        let first = session.cached_or_build_minimap_items(&vis, false, || {
            build_calls.fetch_add(1, Ordering::Relaxed);
            vec![scry_core::MinimapItem {
                item_key: 5000,
                has_media: true,
                is_search_match: false,
                is_highlight: true,
                density: 0.0,
                tooltip: "#1/1000".to_string(),
            }]
        });
        for _ in 0..50 {
            let again = session.cached_or_build_minimap_items(&vis, false, || {
                build_calls.fetch_add(1, Ordering::Relaxed);
                Vec::new()
            });
            assert!(Arc::ptr_eq(&first, &again));
        }
        assert_eq!(build_calls.load(Ordering::Relaxed), 1);

        session.set_in_page_search_query("benchmark".to_string());
        let searched = session.cached_or_build_minimap_items(&vis, true, || {
            build_calls.fetch_add(1, Ordering::Relaxed);
            vec![scry_core::MinimapItem {
                item_key: 5000,
                has_media: true,
                is_search_match: true,
                is_highlight: true,
                density: 0.0,
                tooltip: "#1/1000".to_string(),
            }]
        });
        assert_eq!(build_calls.load(Ordering::Relaxed), 2);
        assert!(!Arc::ptr_eq(&first, &searched));

        // Changing query while search_active remains true must also invalidate minimap_items_cache.
        session.set_in_page_search_query("other".to_string());
        let searched2 = session.cached_or_build_minimap_items(&vis, true, || {
            build_calls.fetch_add(1, Ordering::Relaxed);
            vec![scry_core::MinimapItem {
                item_key: 5000,
                has_media: true,
                is_search_match: false,
                is_highlight: true,
                density: 0.0,
                tooltip: "#1/1000".to_string(),
            }]
        });
        assert_eq!(build_calls.load(Ordering::Relaxed), 3);
        assert!(!Arc::ptr_eq(&searched, &searched2));

        // Toggling poster-ID [Only] filter must invalidate minimap_items_cache too.
        session.toggle_poster_id_highlight("abc123");
        session.toggle_poster_id_filter_only(None);
        let vis_filtered = session.stream_visibility("g", &[]);
        let filtered_items = session.cached_or_build_minimap_items(&vis_filtered, true, || {
            build_calls.fetch_add(1, Ordering::Relaxed);
            Vec::new()
        });
        assert_eq!(build_calls.load(Ordering::Relaxed), 4);
        assert!(!Arc::ptr_eq(&searched2, &filtered_items));
    }
}
