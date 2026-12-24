use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use scry_core::{
    CARD_MEDIA_GRID_GAP, CardMediaGridSpec, CardMediaSpec, CardMediaTileKind, CardMediaTileSpec,
    CardPadding, DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT, HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
    HeaderItemSpec, MediaExpansionMode, TimestampDisplayMode, UniversalCardSpec, WrappedPillsSpec,
};

use crate::core::nested_replies::{
    ProjectedXNestedNode, XReplyBacklink, project_x_nested_replies,
};
use crate::core::XTabSession;
use crate::model::post::{XMediaKind, XNestedPath, XPost, XStreamItem, XSubKey};
use crate::model::settings::XSettings;

pub fn format_x_post_timestamp(post: &XPost, mode: TimestampDisplayMode) -> String {
    scry_plugin_sdk::format_post_timestamp(
        post.created_at_unix,
        mode,
        Some(&post.created_at_display),
    )
}

pub fn format_compact_count(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", (count as f64) / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}K", (count as f64) / 1_000.0)
    } else {
        count.to_string()
    }
}

/// Projects an [`XPost`] into a toolkit-agnostic [`scry_core::CatalogTileSpec`] for the shared
/// `CatalogGrid` renderer.
#[allow(clippy::too_many_arguments)]
pub fn build_x_catalog_tile_spec(
    post: &XPost,
    tab: &XTabSession,
    settings: &XSettings,
    timestamp_display_mode: TimestampDisplayMode,
    is_focused: bool,
    is_matched: bool,
    is_selected: bool,
) -> scry_core::CatalogTileSpec {
    let ts = format_x_post_timestamp(post, timestamp_display_mode);
    let eyebrow = if ts.is_empty() {
        format!("@{}", post.author.handle)
    } else {
        format!("@{} · {}", post.author.handle, ts)
    };
    let title = if post.author.name.trim().is_empty() {
        Some(format!("@{}", post.author.handle))
    } else {
        Some(post.author.name.clone())
    };
    let flair = if post.deleted {
        Some("Deleted".to_string())
    } else if post.is_note_tweet {
        Some("Long-Form".to_string())
    } else if post.reposted_by.is_some() {
        Some("Repost".to_string())
    } else {
        None
    };

    let (thumbnail, thumbnail_dims, media_badge, sensitive_blurred) =
        if let Some(first_att) = post.media.first() {
            let key = tab.media_thumbs.get(&first_att.media_id).cloned();
            let dims = match (first_att.width, first_att.height) {
                (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
                _ => None,
            };
            let kind = attachment_tile_kind(first_att);
            let badge = if post.media.len() > 1 {
                Some(format!("1/{}", post.media.len()))
            } else {
                match kind {
                    CardMediaTileKind::Gif => Some("GIF".to_string()),
                    CardMediaTileKind::Video => Some("Video".to_string()),
                    CardMediaTileKind::Image => None,
                }
            };
            let revealed = tab
                .stream
                .is_sensitive_revealed(post.status_id, Some(&XSubKey::MediaTile(0)));
            let blurred = settings.blur_sensitive_media && post.possibly_sensitive && !revealed;
            (key, dims, badge, blurred)
        } else {
            (None, None, None, false)
        };

    let stats_line = format!(
        "R:{} · RP:{} · ♥:{}",
        format_compact_count(post.reply_count),
        format_compact_count(post.repost_count),
        format_compact_count(post.like_count),
    );

    scry_core::CatalogTileSpec {
        item_key: scry_core::clamp_stream_item_key(post.status_id),
        thumbnail,
        thumbnail_dims,
        media_badge,
        sensitive_blurred,
        header_eyebrow: Some(eyebrow),
        title,
        title_normal_weight: false,
        flair,
        teaser: post.text.clone(),
        teaser_is_link: false,
        stats_line,
        is_focused,
        is_matched,
        is_selected,
        is_sticky: false,
        hint_id: Some(format!("cat:{}", scry_core::clamp_stream_item_key(post.status_id))),
        ..Default::default()
    }
}

pub fn format_poll_option_line(label: &str, votes: u64, total_votes: u64) -> String {
    let pct = if total_votes > 0 {
        ((votes as f64) * 100.0 / (total_votes as f64)).round() as u64
    } else {
        0
    };
    format!("{label} — {pct}% ({votes})")
}

pub fn card_padding_for_depth(_depth: u8) -> CardPadding {
    CardPadding {
        top: 10.0,
        right: 14.0,
        bottom: 10.0,
        left: 14.0,
    }
}

/// Computes `(extra_unloaded_replies_count, matching_reply_cursor)` for `post` so both root and
/// nested cards can display a clickable `💬 Show N replies` / `⬇ Load N more` pill whenever more
/// replies exist on X beyond what is currently in memory.
pub fn unloaded_reply_count_for_post(
    post: &XPost,
    backlinks: &[XReplyBacklink],
    tab: &XTabSession,
) -> (u64, Option<String>) {
    let direct_reply_backlinks = backlinks.iter().filter(|b| !b.is_quote).count() as u64;
    if let Some(th) = tab.thread() {
        if let Some(cur) = th
            .reply_cursors
            .iter()
            .find(|c| c.parent_status_id == Some(post.status_id))
        {
            let rem = post.reply_count.saturating_sub(direct_reply_backlinks).max(1);
            return (rem, Some(cur.cursor.clone()));
        }
        if post.status_id == th.focal_status_id {
            if let Some(ref bc) = th.bottom_cursor
                && !bc.trim().is_empty()
            {
                let rem = post.reply_count.saturating_sub(direct_reply_backlinks).max(1);
                return (rem, Some(bc.clone()));
            }
            return (0, None);
        }
    }
    let rem = post.reply_count.saturating_sub(direct_reply_backlinks);
    (rem, None)
}

pub fn to_core_tile_kind(kind: XMediaKind) -> CardMediaTileKind {
    match kind {
        XMediaKind::Image => CardMediaTileKind::Image,
        XMediaKind::Gif => CardMediaTileKind::Gif,
        XMediaKind::Video => CardMediaTileKind::Video,
    }
}

/// Returns the [`CardMediaTileKind`] for an X attachment, promoting `XMediaKind::Image` items
/// whose URL points to a `.gif` / `format=gif` asset into [`CardMediaTileKind::Gif`].
pub fn attachment_tile_kind(att: &crate::model::post::XMediaAttachment) -> CardMediaTileKind {
    match att.kind {
        XMediaKind::Gif => CardMediaTileKind::Gif,
        XMediaKind::Video => CardMediaTileKind::Video,
        XMediaKind::Image => {
            let is_gif_url = att
                .full_urls
                .iter()
                .chain(std::iter::once(&att.thumb_url))
                .any(|u| {
                    let lower = u.to_ascii_lowercase();
                    lower.contains("format=gif") || lower.ends_with(".gif")
                });
            if is_gif_url {
                CardMediaTileKind::Gif
            } else {
                CardMediaTileKind::Image
            }
        }
    }
}

/// Returns whether `att` can be expanded inline inside the stream card.
///
/// Images always expand inline. X `animated_gif` attachments (served as looping MP4s) expand
/// inline via `ffmpeg` MP4-to-GIF transcoding when `ffmpeg` is available on `PATH`, falling back
/// to external player playback otherwise.
pub fn attachment_is_inline_expandable(att: &crate::model::post::XMediaAttachment) -> bool {
    match att.kind {
        XMediaKind::Image => true,
        XMediaKind::Gif => {
            !att.full_urls.is_empty()
                || (att.video_mp4_url.is_some() && scry_plugin_sdk::media::is_ffmpeg_available())
        }
        XMediaKind::Video => false,
    }
}

/// Returns whether a cached `media_origs` [`MediaKey`] is directly decodable by `MediaStore`
/// for inline image/GIF rendering (excludes archived `.mp4` video files).
pub fn is_renderable_inline_orig_key(key: &scry_core::MediaKey) -> bool {
    !key.as_disk_path()
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
}

pub fn post_has_playable_video_or_gif(post: &XPost) -> bool {
    post.media
        .iter()
        .any(|m| matches!(m.kind, XMediaKind::Video | XMediaKind::Gif))
}

fn estimate_chip_width(label: &str, font_size: f32, h_pad: f32) -> f32 {
    let char_count = label.chars().count() as f32;
    let emoji_bonus = label
        .chars()
        .filter(|c| (*c as u32) >= 0x2190)
        .count() as f32
        * (font_size * 0.45);
    (char_count * font_size * 0.58 + emoji_bonus).ceil() + h_pad
}

/// Computes the exact single-row natural width required to fit all footer action pills on `post`
/// without wrapping when viewport width permits (`CardWidthMode::Tight`).
pub fn compute_post_footer_natural_width(
    post: &XPost,
    is_own: bool,
    is_private: bool,
    is_pinned: bool,
    scale: f32,
) -> f32 {
    let fs = (11.5 * scale).round().max(9.0);
    let chip_pad = 18.0;
    let gap = 8.0;
    let mut labels: Vec<String> = vec![
        format!("💬 {}", format_compact_count(post.reply_count)),
        format!("🔁 {}", format_compact_count(post.repost_count)),
        format!("♥ {}", format_compact_count(post.like_count)),
        format!("🔖 {}", format_compact_count(post.bookmark_count)),
    ];
    if post_has_playable_video_or_gif(post) {
        labels.push("▶ Play".to_string());
    }
    if !is_private {
        labels.push(if is_pinned {
            "💾 Archived".to_string()
        } else {
            "💾 Archive".to_string()
        });
    }
    labels.push("↗ Web".to_string());
    if is_own {
        labels.push("🗑 Delete".to_string());
    }

    let mut total = 0.0_f32;
    for (i, lbl) in labels.iter().enumerate() {
        if i > 0 {
            total += gap;
        }
        total += estimate_chip_width(lbl, fs, chip_pad);
    }
    if let Some(views) = post.view_count {
        let v_lbl = format!("👁 {}", format_compact_count(views));
        total += gap + estimate_chip_width(&v_lbl, fs, 6.0);
    }
    total + 12.0
}

pub fn compute_reply_pills_natural_width(
    backlinks: &[XReplyBacklink],
    unloaded_reply_count: u64,
    scale: f32,
) -> (f32, Option<WrappedPillsSpec<'static>>) {
    let fs = (11.0 * scale).round().max(9.0);
    let pill_pad = 14.0;
    let gap = 6.0;

    if backlinks.is_empty() {
        if unloaded_reply_count > 0 {
            let lbl = format!("💬 Show {} replies", format_compact_count(unloaded_reply_count));
            let w = estimate_chip_width(&lbl, fs, pill_pad) + 8.0;
            let spec = WrappedPillsSpec {
                prefix_label: None,
                sample_label: Cow::Owned(lbl),
                pill_count: 1,
                font_size: fs,
                pill_horizontal_padding: pill_pad,
            };
            return (w, Some(spec));
        }
        return (0.0, None);
    }

    let prefix = "Replies:";
    let mut total = estimate_chip_width(prefix, fs, 4.0);
    let mut longest = String::new();
    let mut pill_count = backlinks.len();
    for bl in backlinks {
        let icon = if bl.is_quote { "❝" } else { "↪" };
        let lbl = format!("{icon} @{}", bl.author_handle);
        if lbl.len() > longest.len() {
            longest = lbl.clone();
        }
        total += gap + estimate_chip_width(&lbl, fs, pill_pad);
    }
    if unloaded_reply_count > 0 {
        let more_lbl = format!("⬇ +{} more", format_compact_count(unloaded_reply_count));
        if more_lbl.len() > longest.len() {
            longest = more_lbl.clone();
        }
        total += gap + estimate_chip_width(&more_lbl, fs, pill_pad);
        pill_count += 1;
    }
    let spec = WrappedPillsSpec {
        prefix_label: Some(Cow::Borrowed("Replies:")),
        sample_label: Cow::Owned(if longest.is_empty() {
            "↪ @user".to_string()
        } else {
            longest
        }),
        pill_count,
        font_size: fs,
        pill_horizontal_padding: pill_pad,
    };
    (total + 10.0, Some(spec))
}

pub fn build_post_media_grid_spec(
    post: &XPost,
    tab: &XTabSession,
    settings: &XSettings,
    is_full_available: impl Fn(&str) -> bool,
) -> CardMediaSpec {
    build_post_media_grid_spec_for_path(post, None, tab, settings, is_full_available)
}

pub fn build_post_media_grid_spec_for_path(
    post: &XPost,
    nested_path: Option<XNestedPath>,
    tab: &XTabSession,
    settings: &XSettings,
    is_full_available: impl Fn(&str) -> bool,
) -> CardMediaSpec {
    if post.media.is_empty() {
        return CardMediaSpec::None;
    }
    let root_item_key = nested_path.map_or(post.status_id, |p| p.root_id());
    let mut tile_specs = Vec::with_capacity(post.media.len().min(4));
    for (idx, att) in post.media.iter().take(4).enumerate() {
        let tile_u8 = idx as u8;
        let sub_key = match nested_path {
            Some(path) => XSubKey::NestedPost {
                path,
                media_tile: Some(tile_u8),
            },
            None => XSubKey::MediaTile(tile_u8),
        };
        let exp_mode: MediaExpansionMode =
            tab.stream.media_expansion_mode(root_item_key, Some(&sub_key));
        let blurred = post.possibly_sensitive
            && settings.blur_sensitive_media
            && !tab
                .stream
                .is_sensitive_revealed(root_item_key, Some(&sub_key));
        let dims = att.width.zip(att.height).filter(|&(w, h)| w > 0 && h > 0);
        let full_ready = attachment_is_inline_expandable(att)
            && tab
                .media_origs
                .get(&att.media_id)
                .is_some_and(is_renderable_inline_orig_key)
            && is_full_available(&att.media_id);
        tile_specs.push(CardMediaTileSpec {
            kind: attachment_tile_kind(att),
            thumb_dims: dims,
            natural_dims: dims,
            expansion_mode: exp_mode,
            full_ready,
            sensitive_blurred: blurred,
        });
    }
    CardMediaSpec::Grid(
        CardMediaGridSpec::from_slice(&tile_specs)
            .with_gap(CARD_MEDIA_GRID_GAP)
            .with_max_grid_height(DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT)
            .with_max_expanded_height(560.0)
            .with_scrollbar_allowance(HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE)
            .with_after_body(true),
    )
}

pub fn build_post_header_specs(
    post: &XPost,
    is_focal: bool,
    is_ancestor: bool,
    is_nested: bool,
    scale: f32,
    timestamp_display_mode: TimestampDisplayMode,
) -> (Vec<HeaderItemSpec<'static>>, Vec<HeaderItemSpec<'static>>) {
    let author_lbl = if post.author.verified {
        format!("{} ✓", post.author.name)
    } else if post.author.protected {
        format!("{} 🔒", post.author.name)
    } else {
        post.author.name.clone()
    };
    let mut left = Vec::with_capacity(6);
    if !is_nested {
        left.push(HeaderItemSpec {
            label: Cow::Borrowed("☐"),
            font_size: 13.0 * scale,
            horizontal_padding: 6.0,
        });
    }
    left.push(HeaderItemSpec {
        label: Cow::Owned(author_lbl),
        font_size: 13.5 * scale,
        horizontal_padding: 4.0,
    });
    left.push(HeaderItemSpec {
        label: Cow::Owned(format!("@{}", post.author.handle)),
        font_size: 12.5 * scale,
        horizontal_padding: 4.0,
    });
    let ts_display = format_x_post_timestamp(post, timestamp_display_mode);
    if !ts_display.is_empty() {
        left.push(HeaderItemSpec {
            label: Cow::Owned(ts_display),
            font_size: 11.5 * scale,
            horizontal_padding: 4.0,
        });
    }
    if is_focal {
        left.push(HeaderItemSpec {
            label: Cow::Borrowed("Focal Post"),
            font_size: 11.0 * scale,
            horizontal_padding: 16.0,
        });
    } else if is_ancestor {
        left.push(HeaderItemSpec {
            label: Cow::Borrowed("Ancestor"),
            font_size: 11.0 * scale,
            horizontal_padding: 16.0,
        });
    }
    if post.is_note_tweet {
        left.push(HeaderItemSpec {
            label: Cow::Borrowed("Long-Form"),
            font_size: 11.0 * scale,
            horizontal_padding: 16.0,
        });
    }
    if post.deleted {
        left.push(HeaderItemSpec {
            label: Cow::Borrowed("Deleted"),
            font_size: 11.0 * scale,
            horizontal_padding: 16.0,
        });
    }

    let right = if is_nested {
        vec![HeaderItemSpec {
            label: Cow::Borrowed("✕"),
            font_size: 11.0 * scale,
            horizontal_padding: 14.0,
        }]
    } else {
        Vec::new()
    };
    (left, right)
}

pub fn estimate_extra_children_height(post: &XPost, tab: &XTabSession, font_scale: f32) -> f32 {
    let scale = font_scale.clamp(0.5, 3.0);
    let mut extra_h = 0.0;
    if let Some(ref poll) = post.poll {
        let rows = poll.options.len() as f32;
        extra_h += (rows * 26.0 + 28.0) * scale;
    }
    if let Some(ref qp) = post.quoted_post {
        let lines = ((qp.text.chars().count() / 64) + 1).min(6) as f32;
        extra_h += (44.0 + lines * 18.0) * scale;
    }
    if tab.pending_repost_confirm == Some(post.status_id)
        || tab.pending_delete_confirm == Some(post.status_id)
    {
        extra_h += 36.0 * scale;
    }
    extra_h
}

pub fn build_nested_node_card_spec(
    node: &ProjectedXNestedNode,
    tab: &XTabSession,
    settings: &XSettings,
    font_scale: f32,
    timestamp_display_mode: TimestampDisplayMode,
    is_full_available: &dyn Fn(&str) -> bool,
) -> UniversalCardSpec<'static> {
    build_nested_node_card_spec_at_width(
        node,
        tab,
        settings,
        font_scale,
        timestamp_display_mode,
        is_full_available,
        tab.stream.viewport_width.max(320.0),
    )
}

fn build_nested_node_card_spec_at_width(
    node: &ProjectedXNestedNode,
    tab: &XTabSession,
    settings: &XSettings,
    font_scale: f32,
    timestamp_display_mode: TimestampDisplayMode,
    is_full_available: &dyn Fn(&str) -> bool,
    avail_vp_w: f32,
) -> UniversalCardSpec<'static> {
    let scale = font_scale.clamp(0.5, 3.0);
    let Some(ref post) = node.post else {
        let msg = if node.is_loading {
            format!("⏳ Loading post #{}…", node.status_id)
        } else {
            format!("Post #{} unavailable", node.status_id)
        };
        return UniversalCardSpec {
            font_scale: scale,
            is_compact: true,
            padding: CardPadding::new(8.0, 12.0, 8.0, 12.0),
            header_items: vec![HeaderItemSpec {
                label: Cow::Owned(msg),
                font_size: 12.0 * scale,
                horizontal_padding: 6.0,
            }],
            right_header_items: vec![HeaderItemSpec {
                label: Cow::Borrowed("✕"),
                font_size: 11.0 * scale,
                horizontal_padding: 14.0,
            }],
            min_inner_width: 220.0,
            ..Default::default()
        };
    };

    let (header_items, right_header_items) =
        build_post_header_specs(post, false, false, true, scale, timestamp_display_mode);
    let mut sub_headers = Vec::new();
    if let Some(ref r_handle) = post.in_reply_to_handle {
        sub_headers.push(Cow::Owned(format!("↩ Replying to @{r_handle}")));
    }
    let (unloaded_replies, _) = unloaded_reply_count_for_post(post, &node.backlinks, tab);
    let (_reply_pills_w, wrapped_pills) =
        compute_reply_pills_natural_width(&node.backlinks, unloaded_replies, scale);
    let is_pinned = tab.is_archived() || tab.pinned_post_ids.contains(&post.status_id);
    let footer_w = compute_post_footer_natural_width(post, false, false, is_pinned, scale);
    let media_spec =
        build_post_media_grid_spec_for_path(post, Some(node.path), tab, settings, is_full_available);
    let (children_h, children_max_w) = estimate_nested_nodes_metrics_at_width(
        &node.children,
        tab,
        settings,
        scale,
        timestamp_display_mode,
        is_full_available,
        avail_vp_w,
    );
    let extra_h = estimate_extra_children_height(post, tab, scale) + children_h;
    let embedded_w = estimate_embedded_content_min_inner_width(post, scale);

    UniversalCardSpec {
        font_scale: scale,
        padding: CardPadding::new(8.0, 12.0, 8.0, 12.0),
        header_items,
        right_header_items,
        sub_header_texts: sub_headers,
        media_items: UniversalCardSpec::media_items_from_single(media_spec),
        wrapped_pills,
        body_text: (!post.text.is_empty()).then(|| Cow::Owned(post.text.clone())),
        is_body_expanded: true,
        footer_min_width: footer_w,
        footer_height: 28.0 * scale,
        extra_children_height: extra_h,
        min_inner_width: footer_w.max(children_max_w).max(embedded_w).max(260.0),
        ..Default::default()
    }
}

fn estimate_embedded_content_min_inner_width(post: &XPost, scale: f32) -> f32 {
    let s = if scale.is_finite() {
        scale.clamp(0.5, 1.8)
    } else {
        1.0
    };
    let mut min_w = 0.0_f32;
    if let Some(q) = post.quoted_post.as_deref() {
        let longest_line_chars = q
            .text
            .lines()
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(0) as f32;
        if longest_line_chars > 0.0 {
            let text_w = (longest_line_chars * 7.2 * s + 24.0)
                .max(320.0 * s)
                .min(520.0 * s);
            min_w = min_w.max(text_w);
        }
        if !q.media.is_empty() {
            min_w = min_w.max(440.0 * s);
        }
    }
    if post.poll.is_some() {
        min_w = min_w.max(380.0 * s);
    }
    min_w
}

fn estimate_nested_nodes_metrics(
    nodes: &[ProjectedXNestedNode],
    tab: &XTabSession,
    settings: &XSettings,
    scale: f32,
    timestamp_display_mode: TimestampDisplayMode,
    is_full_available: &dyn Fn(&str) -> bool,
) -> (f32, f32) {
    estimate_nested_nodes_metrics_at_width(
        nodes,
        tab,
        settings,
        scale,
        timestamp_display_mode,
        is_full_available,
        tab.stream.viewport_width.max(320.0),
    )
}

fn estimate_nested_nodes_metrics_at_width(
    nodes: &[ProjectedXNestedNode],
    tab: &XTabSession,
    settings: &XSettings,
    scale: f32,
    timestamp_display_mode: TimestampDisplayMode,
    is_full_available: &dyn Fn(&str) -> bool,
    avail_vp_w: f32,
) -> (f32, f32) {
    if nodes.is_empty() {
        return (0.0, 0.0);
    }
    let vp_h = tab.stream.viewport_height.max(240.0);
    let child_vp_w = (avail_vp_w - scry_core::NESTED_CARD_RAIL_INDENT - 24.0).max(260.0);
    let mut total_h = 4.0;
    let mut max_w = 0.0_f32;
    for (idx, node) in nodes.iter().enumerate() {
        if idx > 0 {
            total_h += 6.0;
        }
        let child_spec = build_nested_node_card_spec_at_width(
            node,
            tab,
            settings,
            scale,
            timestamp_display_mode,
            is_full_available,
            child_vp_w,
        );
        let (_, child_outer_w, child_outer_h) = scry_core::compute_universal_card_geometry(
            &child_spec,
            settings.card_width_mode,
            settings.max_card_width as f32,
            child_vp_w,
            vp_h,
            32.0,
            settings.card_width_mode == scry_core::CardWidthMode::Tight,
            None,
        );
        total_h += child_outer_h;
        max_w = max_w.max(child_outer_w + scry_core::NESTED_CARD_RAIL_INDENT);
    }
    (total_h, max_w)
}

pub fn build_stream_item_card_spec(
    item: &XStreamItem,
    tab: &XTabSession,
    settings: &XSettings,
    font_scale: f32,
    is_matched: bool,
    timestamp_display_mode: TimestampDisplayMode,
    is_full_available: impl Fn(&str) -> bool,
) -> UniversalCardSpec<'static> {
    let proj = tab.projection(settings);
    build_stream_item_card_spec_with_index(
        item,
        tab,
        settings,
        font_scale,
        is_matched,
        timestamp_display_mode,
        &proj.by_id,
        &proj.backlinks,
        &HashSet::new(),
        false,
        &is_full_available,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_stream_item_card_spec_with_index(
    item: &XStreamItem,
    tab: &XTabSession,
    settings: &XSettings,
    font_scale: f32,
    is_matched: bool,
    timestamp_display_mode: TimestampDisplayMode,
    by_id: &HashMap<u64, XPost>,
    backlinks_map: &HashMap<u64, Vec<XReplyBacklink>>,
    own_author_ids: &HashSet<String>,
    is_private: bool,
    is_full_available: &dyn Fn(&str) -> bool,
) -> UniversalCardSpec<'static> {
    let scale = font_scale.clamp(0.5, 3.0);
    match item {
        XStreamItem::CollapsedFilterStub {
            post,
            matched_rule_label,
            depth,
        } => scry_core::CollapsedCardStubSpec::new(
            format!("post by @{}", post.author.handle),
            Some(Cow::Borrowed(matched_rule_label.as_str())),
        )
        .to_card_spec(scale, card_padding_for_depth(*depth), is_matched),
        XStreamItem::ShowMoreReplies { cursor_item } => UniversalCardSpec {
            font_scale: scale,
            padding: card_padding_for_depth(cursor_item.depth),
            header_items: vec![HeaderItemSpec {
                label: Cow::Owned(format!("💬 {}", cursor_item.label)),
                font_size: 13.0 * scale,
                horizontal_padding: 8.0,
            }],
            min_inner_width: 220.0,
            ..Default::default()
        },
        XStreamItem::Trend { trend } => {
            let mut header_items = vec![
                HeaderItemSpec {
                    label: Cow::Owned(format!("#{}", trend.rank)),
                    font_size: 12.5 * scale,
                    horizontal_padding: 4.0,
                },
                HeaderItemSpec {
                    label: Cow::Owned(trend.name.clone()),
                    font_size: 14.0 * scale,
                    horizontal_padding: 4.0,
                },
            ];
            if let Some(vol) = trend.tweet_volume {
                header_items.push(HeaderItemSpec {
                    label: Cow::Owned(format!("{} posts", format_compact_count(vol))),
                    font_size: 11.5 * scale,
                    horizontal_padding: 16.0,
                });
            }
            let sub_headers = trend
                .domain_context
                .as_ref()
                .map(|ctx| vec![Cow::Owned(ctx.clone())])
                .unwrap_or_default();
            UniversalCardSpec {
                font_scale: scale,
                padding: card_padding_for_depth(0),
                header_items,
                is_matched,
                sub_header_texts: sub_headers,
                min_inner_width: 240.0,
                ..Default::default()
            }
        }
        XStreamItem::LoadMoreTimeline { .. } => UniversalCardSpec {
            font_scale: scale,
            padding: card_padding_for_depth(0),
            header_items: vec![HeaderItemSpec {
                label: Cow::Borrowed("⬇ Load more posts"),
                font_size: 13.0 * scale,
                horizontal_padding: 8.0,
            }],
            min_inner_width: 220.0,
            ..Default::default()
        },
        XStreamItem::Post {
            post,
            depth,
            is_focal,
            is_ancestor,
        } => {
            let (header_items, right_header_items) = build_post_header_specs(
                post,
                *is_focal,
                *is_ancestor,
                false,
                scale,
                timestamp_display_mode,
            );

            let mut sub_headers = Vec::new();
            if let Some(ref reposter) = post.reposted_by {
                sub_headers.push(Cow::Owned(format!(
                    "🔁 Reposted by {} (@{})",
                    reposter.name, reposter.handle
                )));
            }
            if let Some(ref reply_handle) = post.in_reply_to_handle {
                sub_headers.push(Cow::Owned(format!("↩ Replying to @{reply_handle}")));
            }

            let backlinks = backlinks_map
                .get(&post.status_id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let (unloaded_replies, _) = unloaded_reply_count_for_post(post, backlinks, tab);
            let (_reply_pills_w, wrapped_pills) =
                compute_reply_pills_natural_width(backlinks, unloaded_replies, scale);
            let is_own = !post.author.rest_id.is_empty()
                && own_author_ids.contains(post.author.rest_id.trim());
            let is_pinned = tab.is_archived() || tab.pinned_post_ids.contains(&post.status_id);
            let footer_w =
                compute_post_footer_natural_width(post, is_own, is_private, is_pinned, scale);

            let projected_nested =
                project_x_nested_replies(tab, post.status_id, by_id, backlinks_map);
            let (nested_h, nested_max_w) = estimate_nested_nodes_metrics(
                &projected_nested,
                tab,
                settings,
                scale,
                timestamp_display_mode,
                is_full_available,
            );

            let media_spec = build_post_media_grid_spec(post, tab, settings, is_full_available);
            let extra_h = estimate_extra_children_height(post, tab, scale) + nested_h;
            let embedded_w = estimate_embedded_content_min_inner_width(post, scale);

            UniversalCardSpec {
                font_scale: scale,
                padding: card_padding_for_depth(*depth),
                header_items,
                right_header_items,
                is_matched,
                sub_header_texts: sub_headers,
                media_items: UniversalCardSpec::media_items_from_single(media_spec),
                wrapped_pills,
                body_text: (!post.text.is_empty()).then(|| Cow::Owned(post.text.clone())),
                is_body_expanded: true,
                footer_min_width: footer_w,
                footer_height: 28.0 * scale,
                extra_children_height: extra_h,
                min_inner_width: footer_w.max(nested_max_w).max(embedded_w).max(280.0),
                ..Default::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::post::{XAuthor, XNestedPath};

    fn make_short_post(status_id: u64, handle: &str, text: &str) -> XPost {
        XPost {
            status_id,
            author: XAuthor {
                rest_id: format!("u_{status_id}"),
                handle: handle.to_string(),
                name: handle.to_string(),
                ..Default::default()
            },
            text: text.to_string(),
            created_at_display: "2026-01-01".to_string(),
            created_at_unix: 1_767_225_600,
            reply_count: 1,
            like_count: 2,
            ..Default::default()
        }
    }

    #[test]
    fn tight_nested_reply_card_width_is_snug_below_max_card_width() {
        let settings = XSettings {
            card_width_mode: scry_core::CardWidthMode::Tight,
            max_card_width: 960,
            ..Default::default()
        };

        let tab = XTabSession::default();
        let reply = make_short_post(200, "alice", "Short reply.");
        let root_path = XNestedPath::root(100);
        let child_path = root_path.push(200).expect("child nested path");
        let node = ProjectedXNestedNode {
            path: child_path,
            parent_path: root_path,
            status_id: 200,
            post: Some(reply),
            is_loading: false,
            backlinks: Vec::new(),
            children: Vec::new(),
        };

        let nested_spec = build_nested_node_card_spec(
            &node,
            &tab,
            &settings,
            1.0,
            TimestampDisplayMode::SystemTime,
            &|_| false,
        );
        let (_, nested_outer_w, _) = scry_core::compute_universal_card_geometry(
            &nested_spec,
            scry_core::CardWidthMode::Tight,
            960.0,
            960.0,
            720.0,
            0.0,
            true,
            None,
        );
        assert!(
            nested_outer_w < 620.0,
            "Short nested reply in Tight mode should hug content (< 620px), got {nested_outer_w}px"
        );

        let (_, est_max_w) = estimate_nested_nodes_metrics(
            &[node],
            &tab,
            &settings,
            1.0,
            TimestampDisplayMode::SystemTime,
            &|_| false,
        );
        assert!(
            est_max_w < 640.0,
            "Parent nested width estimate in Tight mode should stay snug (< 640px), got {est_max_w}px"
        );
    }

    #[test]
    fn post_font_size_20_scales_card_spec_typography_proportionally() {
        let settings = XSettings::default();
        let tab = XTabSession::default();
        let post = make_short_post(100, "bob", "Typography scaling check.");
        let item = XStreamItem::Post {
            post: Box::new(post),
            depth: 0,
            is_focal: true,
            is_ancestor: false,
        };

        let scale_13 = scry_core::post_font_scale(13);
        let scale_20 = scry_core::post_font_scale(20);
        assert!((scale_20 - (20.0 / 13.0)).abs() < 1e-4);

        let spec_13 = build_stream_item_card_spec(
            &item,
            &tab,
            &settings,
            scale_13,
            false,
            TimestampDisplayMode::SystemTime,
            |_| false,
        );
        let spec_20 = build_stream_item_card_spec(
            &item,
            &tab,
            &settings,
            scale_20,
            false,
            TimestampDisplayMode::SystemTime,
            |_| false,
        );

        assert!((spec_13.font_scale - 1.0).abs() < 1e-4);
        assert!((spec_20.font_scale - (20.0 / 13.0)).abs() < 1e-4);
        assert!(
            !spec_13.header_items.is_empty() && !spec_20.header_items.is_empty(),
            "post card spec should include header items"
        );
        let ratio = spec_20.header_items[0].font_size / spec_13.header_items[0].font_size;
        assert!(
            (ratio - (20.0 / 13.0)).abs() < 1e-3,
            "header font size should scale by 20/13, got ratio {ratio}"
        );
    }

    #[test]
    fn many_reply_pills_never_exceed_tight_max_card_width() {
        let focal = make_short_post(100, "focal", "Long-form focal post with many replies.");
        let mut by_id = HashMap::new();
        by_id.insert(100, focal.clone());
        let mut backlinks = Vec::new();
        for i in 0..25_u64 {
            let sid = 200 + i;
            let handle = format!("replier_handle_{i:02}");
            let mut reply = make_short_post(sid, &handle, "Nice post!");
            reply.in_reply_to_status_id = Some(100);
            by_id.insert(sid, reply);
            backlinks.push(XReplyBacklink {
                status_id: sid,
                author_handle: handle,
                is_quote: false,
            });
        }
        let mut backlinks_map = HashMap::new();
        backlinks_map.insert(100, backlinks);

        let tab = XTabSession::default();
        let settings = XSettings {
            card_width_mode: scry_core::CardWidthMode::Tight,
            max_card_width: 760,
            ..Default::default()
        };

        let item = XStreamItem::Post {
            post: Box::new(focal),
            depth: 0,
            is_focal: true,
            is_ancestor: false,
        };
        let own_ids = HashSet::new();
        let spec = build_stream_item_card_spec_with_index(
            &item,
            &tab,
            &settings,
            1.0,
            false,
            TimestampDisplayMode::SystemTime,
            &by_id,
            &backlinks_map,
            &own_ids,
            false,
            &|_| false,
        );

        let outer_w = scry_core::compute_universal_card_width(&spec, 1800.0, 760.0, None);
        assert!(
            outer_w <= 760.5,
            "25 reply pills must wrap inside max_card_width (760px) instead of stretching to 1800px, got {outer_w}"
        );
    }

    #[test]
    fn x_catalog_tile_spec_projects_text_only_and_sensitive_media_and_route_gating() {
        use crate::model::route::{HomeTimelineMode, XRoute};
        let mut post = make_short_post(42, "ferris", "Systems programming in Rust");
        post.is_note_tweet = true;
        post.reply_count = 12;
        post.repost_count = 1500;
        post.like_count = 3400;
        let tab = XTabSession::default();
        let settings = XSettings::default();

        // Text-only tile omits thumbnail and exposes Long-Form flair + stats.
        let tile = build_x_catalog_tile_spec(
            &post,
            &tab,
            &settings,
            TimestampDisplayMode::SystemTime,
            true,
            false,
            false,
        );
        assert!(tile.thumbnail.is_none());
        assert_eq!(tile.flair.as_deref(), Some("Long-Form"));
        assert!(tile.is_focused);
        assert!(tile.stats_line.contains("RP:1.5K"));

        // Route gating: listing routes support catalog, ConversationThread / Trends stay Stream.
        let home = XRoute::HomeTimeline {
            mode: HomeTimelineMode::Following,
        };
        let thread = XRoute::ConversationThread {
            status_id: 42,
            author_hint: None,
        };
        let trends = XRoute::Trends {
            woeid: 1,
            explore_tab: None,
        };
        assert!(home.supports_catalog_view());
        assert!(!thread.supports_catalog_view());
        assert!(!trends.supports_catalog_view());

        // Settings default persistence round-trip.
        let cat_settings = XSettings {
            default_listing_view_mode: scry_core::ListingViewMode::Catalog,
            ..Default::default()
        };
        assert_eq!(
            tab.effective_listing_view_mode(&home, &cat_settings),
            scry_core::ListingViewMode::Catalog
        );
        assert_eq!(
            tab.effective_listing_view_mode(&thread, &cat_settings),
            scry_core::ListingViewMode::Stream
        );
        let json = serde_json::to_string(&cat_settings).expect("serialize XSettings");
        let parsed: XSettings = serde_json::from_str(&json).expect("deserialize XSettings");
        assert_eq!(
            parsed.default_listing_view_mode,
            scry_core::ListingViewMode::Catalog
        );
    }
}
