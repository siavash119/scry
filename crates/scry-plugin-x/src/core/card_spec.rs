use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use scry_core::{
    CARD_MEDIA_GRID_GAP, CardMediaGridSpec, CardMediaSpec, CardMediaTileKind, CardMediaTileSpec,
    CardPadding, DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT, HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
    HeaderItemSpec, MediaExpansionMode, UniversalCardSpec, WrappedPillsSpec,
};

use crate::core::nested_replies::{
    ProjectedXNestedNode, XReplyBacklink, build_tab_reply_index_filtered, project_x_nested_replies,
};
use crate::core::XTabState;
use crate::model::post::{XMediaKind, XNestedPath, XPost, XStreamItem, XSubKey};
use crate::model::settings::XSettings;

pub fn format_compact_count(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", (count as f64) / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}K", (count as f64) / 1_000.0)
    } else {
        count.to_string()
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
    tab: &XTabState,
) -> (u64, Option<String>) {
    let direct_reply_backlinks = backlinks.iter().filter(|b| !b.is_quote).count() as u64;
    if let Some(ref th) = tab.thread {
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
            "📌 Pinned".to_string()
        } else {
            "📌 Archive".to_string()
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

fn scan_unique_urls_for_width(raw_text: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for word in raw_text.split_whitespace() {
        let trimmed = word.trim_matches(['(', ')', '[', ']', '"', '\'', ',', '.', ';', '!', '?']);
        if (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
            && trimmed.len() > 10
            && !urls.iter().any(|u| u == trimmed)
        {
            urls.push(trimmed.to_string());
        }
    }
    urls
}

fn compute_url_chips_dims(raw_text: &str, scale: f32) -> (f32, f32) {
    let urls = scan_unique_urls_for_width(raw_text);
    if urls.is_empty() {
        return (0.0, 0.0);
    }
    let fs = (11.5 * scale).round().max(9.0);
    let mut row_w = 0.0_f32;
    for (i, u) in urls.iter().enumerate() {
        if i > 0 {
            row_w += 6.0;
        }
        let disp = if u.chars().count() > 54 {
            let s: String = u.chars().take(52).collect();
            format!("🔗 {s}…")
        } else {
            format!("🔗 {u}")
        };
        row_w += estimate_chip_width(&disp, fs, 16.0);
    }
    (row_w + 8.0, 26.0 * scale)
}

pub fn build_post_media_grid_spec(
    post: &XPost,
    tab: &XTabState,
    settings: &XSettings,
    is_full_available: impl Fn(&str) -> bool,
) -> CardMediaSpec {
    build_post_media_grid_spec_for_path(post, None, tab, settings, is_full_available)
}

pub fn build_post_media_grid_spec_for_path(
    post: &XPost,
    nested_path: Option<XNestedPath>,
    tab: &XTabState,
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
        let full_ready = matches!(att.kind, XMediaKind::Image)
            && tab.media_origs.contains_key(&att.media_id)
            && is_full_available(&att.media_id);
        tile_specs.push(CardMediaTileSpec {
            kind: to_core_tile_kind(att.kind),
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
    if !post.created_at_display.is_empty() {
        left.push(HeaderItemSpec {
            label: Cow::Owned(post.created_at_display.clone()),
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
            label: Cow::Borrowed("👻 Deleted"),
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

pub fn estimate_extra_children_height(post: &XPost, tab: &XTabState, font_scale: f32) -> f32 {
    let scale = font_scale.clamp(0.5, 3.0);
    let (_, url_h) = compute_url_chips_dims(&post.text, scale);
    let mut extra_h = url_h;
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
    tab: &XTabState,
    settings: &XSettings,
    font_scale: f32,
    is_full_available: &dyn Fn(&str) -> bool,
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
        build_post_header_specs(post, false, false, true, scale);
    let mut sub_headers = Vec::new();
    if let Some(ref r_handle) = post.in_reply_to_handle {
        sub_headers.push(Cow::Owned(format!("↩ Replying to @{r_handle}")));
    }
    let (unloaded_replies, _) = unloaded_reply_count_for_post(post, &node.backlinks, tab);
    let (reply_pills_w, wrapped_pills) =
        compute_reply_pills_natural_width(&node.backlinks, unloaded_replies, scale);
    let (url_chips_w, _) = compute_url_chips_dims(&post.text, scale);
    let is_pinned = tab.is_pinned || tab.pinned_post_ids.contains(&post.status_id);
    let footer_w = compute_post_footer_natural_width(post, false, false, is_pinned, scale);
    let media_spec =
        build_post_media_grid_spec_for_path(post, Some(node.path), tab, settings, is_full_available);
    let (children_h, children_max_w) =
        estimate_nested_nodes_metrics(&node.children, tab, settings, scale, is_full_available);
    let extra_h = estimate_extra_children_height(post, tab, scale) + children_h;
    let pills_min_w = footer_w.max(reply_pills_w).max(url_chips_w);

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
        footer_min_width: pills_min_w,
        footer_height: 28.0 * scale,
        extra_children_height: extra_h,
        min_inner_width: pills_min_w.max(children_max_w).max(260.0),
        ..Default::default()
    }
}

fn estimate_nested_nodes_metrics(
    nodes: &[ProjectedXNestedNode],
    tab: &XTabState,
    settings: &XSettings,
    scale: f32,
    is_full_available: &dyn Fn(&str) -> bool,
) -> (f32, f32) {
    if nodes.is_empty() {
        return (0.0, 0.0);
    }
    let mut total_h = 4.0;
    let mut max_w = 0.0_f32;
    for (idx, node) in nodes.iter().enumerate() {
        if idx > 0 {
            total_h += 6.0;
        }
        let child_spec = build_nested_node_card_spec(node, tab, settings, scale, is_full_available);
        let (_, child_outer_w, child_outer_h) = scry_core::compute_universal_card_geometry(
            &child_spec,
            settings.card_width_mode,
            settings.max_card_width as f32,
            960.0,
            720.0,
            32.0,
            false,
            None,
        );
        total_h += child_outer_h;
        max_w = max_w.max(child_outer_w + scry_core::NESTED_CARD_RAIL_INDENT);
    }
    (total_h, max_w)
}

pub fn build_stream_item_card_spec(
    item: &XStreamItem,
    tab: &XTabState,
    settings: &XSettings,
    font_scale: f32,
    is_matched: bool,
    is_full_available: impl Fn(&str) -> bool,
) -> UniversalCardSpec<'static> {
    let (by_id, backlinks_map) = if !tab.stream.reply_tree.is_empty()
        || tab.thread.is_some()
        || tab.timeline.is_some()
    {
        build_tab_reply_index_filtered(tab, settings.hide_posts_before_op)
    } else {
        (HashMap::new(), HashMap::new())
    };
    build_stream_item_card_spec_with_index(
        item,
        tab,
        settings,
        font_scale,
        is_matched,
        &by_id,
        &backlinks_map,
        &HashSet::new(),
        false,
        &is_full_available,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_stream_item_card_spec_with_index(
    item: &XStreamItem,
    tab: &XTabState,
    settings: &XSettings,
    font_scale: f32,
    is_matched: bool,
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
        } => UniversalCardSpec {
            font_scale: scale,
            is_compact: true,
            padding: card_padding_for_depth(*depth),
            header_items: vec![HeaderItemSpec {
                label: Cow::Owned(format!(
                    "🔇 Filtered post by @{} ({}) — activate to expand",
                    post.author.handle, matched_rule_label
                )),
                font_size: 12.0 * scale,
                horizontal_padding: 8.0,
            }],
            is_matched,
            min_inner_width: 240.0,
            ..Default::default()
        },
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
            let (header_items, right_header_items) =
                build_post_header_specs(post, *is_focal, *is_ancestor, false, scale);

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
            let (reply_pills_w, wrapped_pills) =
                compute_reply_pills_natural_width(backlinks, unloaded_replies, scale);
            let (url_chips_w, _) = compute_url_chips_dims(&post.text, scale);
            let is_own = !post.author.rest_id.is_empty()
                && own_author_ids.contains(post.author.rest_id.trim());
            let is_pinned = tab.is_pinned || tab.pinned_post_ids.contains(&post.status_id);
            let footer_w =
                compute_post_footer_natural_width(post, is_own, is_private, is_pinned, scale);

            let projected_nested =
                project_x_nested_replies(tab, post.status_id, by_id, backlinks_map);
            let (nested_h, nested_max_w) = estimate_nested_nodes_metrics(
                &projected_nested,
                tab,
                settings,
                scale,
                is_full_available,
            );

            let media_spec = build_post_media_grid_spec(post, tab, settings, is_full_available);
            let extra_h = estimate_extra_children_height(post, tab, scale) + nested_h;
            let pills_min_w = footer_w.max(reply_pills_w).max(url_chips_w);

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
                footer_min_width: pills_min_w,
                footer_height: 28.0 * scale,
                extra_children_height: extra_h,
                min_inner_width: pills_min_w.max(nested_max_w).max(280.0),
                ..Default::default()
            }
        }
    }
}
