//! Pure toolkit-free `PostCard` and `ArchiveView` geometry helpers built on `bough_core::UniversalCardSpec`.

use std::borrow::Cow;
use std::hash::{Hash, Hasher};

use bough_core::{
    CardMediaSpec, HeaderItemSpec, HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, MediaExpansionMode,
    UniversalCardSpec, WrappedPillsSpec, clamp_stream_item_key, compute_universal_card_geometry,
};

use crate::model::api::post::Post;
use crate::model::db::ArchivedThreadRecord;
use crate::model::filter::FilterRule;
use crate::model::session::{StreamIndexData, StreamPostRef, TabSession};
use crate::model::settings::PostCardWidthMode;
use crate::model::tab::TabKind;

/// Converts a 2-letter ISO country code into its Unicode flag emoji representation (e.g. "US" -> "🇺🇸").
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

/// Deterministic collision-free item cache key for an archived thread card.
pub fn archive_card_cache_key(board: &str, thread_no: u64) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    "archive".hash(&mut hasher);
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
            extra_height: 24.0,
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

/// Estimates `PostCard` height using `bough_core::compute_universal_card_geometry` with deterministic
/// character-width math (`None` measurer) for toolkit-free `ChanCore` focus clamping.
pub fn estimate_stream_post_height_headless(
    session: &TabSession,
    item: &StreamPostRef<'_>,
    is_container: bool,
    stream_index: &StreamIndexData,
    font_scale: f32,
    width_mode: PostCardWidthMode,
    max_card_width: f32,
) -> f32 {
    let vw = if session.viewport_width > 120.0 {
        session.viewport_width
    } else {
        900.0
    };
    let vh = if session.viewport_height > 120.0 {
        session.viewport_height
    } else {
        700.0
    };
    let post = item.post;
    let post_key = post.stream_key();
    let media_mode = if post.has_file() && !session.is_media_expansion_empty() {
        session.media_expansion_mode_at_path(&[post_key])
    } else {
        MediaExpansionMode::Thumbnail
    };
    let max_thumb_box = if is_container { 175.0 } else { 200.0 };
    let max_exp_h = (vh - 140.0).max(200.0);
    let hdr = vec![HeaderItemSpec {
        label: Cow::Borrowed("☐"),
        font_size: 11.0,
        horizontal_padding: 4.0,
    }];
    let subs = if post.has_file() {
        vec![Cow::Borrowed("file")]
    } else {
        Vec::new()
    };
    let extra_header_height = if session
        .delete_confirm
        .as_ref()
        .is_some_and(|dc| dc.post_no == post.no)
    {
        44.0
    } else {
        0.0
    };
    let media = post_media_spec_from_metadata(post, max_thumb_box, max_exp_h, media_mode);
    let heading_text = post.sub.as_deref().filter(|s| !s.is_empty()).map(Cow::Borrowed);
    let wrapped_pills = stream_index
        .replies_map
        .get(&post_key)
        .filter(|r| !r.is_empty())
        .map(|replies| WrappedPillsSpec {
            prefix_label: Some(Cow::Borrowed("Replies:")),
            sample_label: Cow::Borrowed(">>100000"),
            pill_count: replies.len(),
            font_size: 11.0,
            pill_horizontal_padding: 8.0,
        });
    let body_text = if post.com.is_some() {
        match stream_index.clean_comments.get(&post_key) {
            Some(c) if !c.is_empty() => Some(Cow::Borrowed(c.as_str())),
            Some(_) => Some(Cow::Borrowed(" ")),
            None => post
                .clean_com()
                .filter(|c| !c.is_empty())
                .map(Cow::Owned),
        }
    } else {
        None
    };
    let nested_children_count = if session.nested_quotes.is_empty() {
        0
    } else {
        session
            .nested_quotes
            .iter()
            .filter(|(path, _)| path.first().copied() == Some(post_key))
            .count()
    };
    let extra_children_height = if nested_children_count > 0 {
        (nested_children_count as f32) * 165.0
    } else {
        0.0
    };

    let spec = UniversalCardSpec {
        font_scale,
        is_compact: false,
        padding: 8.0.into(),
        header_items: hdr,
        right_header_items: Vec::new(),
        is_matched: false,
        sub_header_texts: subs,
        extra_header_height,
        media,
        heading_text,
        wrapped_pills,
        body_text,
        body_max_collapsed_height: None,
        is_body_expanded: false,
        footer_min_width: 0.0,
        footer_height: 0.0,
        extra_children_height,
        min_inner_width: 0.0,
    };

    let (_, _, outer_h) = compute_universal_card_geometry(
        &spec,
        width_mode,
        max_card_width,
        vw,
        vh,
        24.0,
        false,
        None,
    );
    outer_h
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
    session.clamp_focus_to_viewport_with_estimator(
        tab_kind,
        filters,
        |model_session, item, item_is_container, stream_index| {
            estimate_stream_post_height_headless(
                model_session,
                item,
                item_is_container,
                stream_index,
                font_scale,
                width_mode,
                max_card_width,
            )
        },
    )
}
