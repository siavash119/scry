use std::borrow::Cow;

use bough_core::{
    CARD_MEDIA_GRID_GAP, CardMediaGridSpec, CardMediaSpec, CardMediaTileKind, CardMediaTileSpec,
    CardPadding, DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT, HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
    HeaderItemSpec, MediaExpansionMode, UniversalCardSpec,
};

use crate::core::XTabState;
use crate::model::post::{XMediaKind, XPost, XStreamItem, XSubKey};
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

pub fn card_padding_for_depth(depth: u8) -> CardPadding {
    let indent = f32::from(depth.min(6)) * 18.0;
    CardPadding {
        top: 10.0,
        right: 14.0,
        bottom: 10.0,
        left: 14.0 + indent,
    }
}

pub fn to_core_tile_kind(kind: XMediaKind) -> CardMediaTileKind {
    match kind {
        XMediaKind::Image => CardMediaTileKind::Image,
        XMediaKind::Gif => CardMediaTileKind::Gif,
        XMediaKind::Video => CardMediaTileKind::Video,
    }
}

pub fn build_post_media_grid_spec(
    post: &XPost,
    tab: &XTabState,
    settings: &XSettings,
    is_full_available: impl Fn(&str) -> bool,
) -> CardMediaSpec {
    if post.media.is_empty() {
        return CardMediaSpec::None;
    }
    let mut tile_specs = Vec::with_capacity(post.media.len().min(4));
    for (idx, att) in post.media.iter().take(4).enumerate() {
        let tile_u8 = idx as u8;
        let sub_key = XSubKey::MediaTile(tile_u8);
        let exp_mode: MediaExpansionMode =
            tab.stream.media_expansion_mode(post.status_id, Some(&sub_key));
        let blurred = post.possibly_sensitive
            && settings.blur_sensitive_media
            && !tab.stream.is_sensitive_revealed(post.status_id, Some(&sub_key));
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

pub fn estimate_extra_children_height(post: &XPost, tab: &XTabState, font_scale: f32) -> f32 {
    let scale = font_scale.clamp(0.5, 3.0);
    let mut extra_h = 0.0_f32;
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

pub fn build_stream_item_card_spec(
    item: &XStreamItem,
    tab: &XTabState,
    settings: &XSettings,
    font_scale: f32,
    is_matched: bool,
    is_full_available: impl Fn(&str) -> bool,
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
                horizontal_padding: 6.0,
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
                    horizontal_padding: 6.0,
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
            let mut header_items = vec![
                HeaderItemSpec {
                    label: Cow::Owned(post.author.name.clone()),
                    font_size: 13.5 * scale,
                    horizontal_padding: 4.0,
                },
                HeaderItemSpec {
                    label: Cow::Owned(format!("@{}", post.author.handle)),
                    font_size: 12.5 * scale,
                    horizontal_padding: 4.0,
                },
            ];
            if !post.created_at_display.is_empty() {
                header_items.push(HeaderItemSpec {
                    label: Cow::Owned(post.created_at_display.clone()),
                    font_size: 11.5 * scale,
                    horizontal_padding: 4.0,
                });
            }
            if *is_focal {
                header_items.push(HeaderItemSpec {
                    label: Cow::Borrowed("Focal Post"),
                    font_size: 11.5 * scale,
                    horizontal_padding: 8.0,
                });
            } else if *is_ancestor {
                header_items.push(HeaderItemSpec {
                    label: Cow::Borrowed("Ancestor"),
                    font_size: 11.5 * scale,
                    horizontal_padding: 8.0,
                });
            }
            if post.is_note_tweet {
                header_items.push(HeaderItemSpec {
                    label: Cow::Borrowed("Long-Form"),
                    font_size: 11.5 * scale,
                    horizontal_padding: 8.0,
                });
            }
            if post.deleted {
                header_items.push(HeaderItemSpec {
                    label: Cow::Borrowed("👻 Deleted"),
                    font_size: 11.5 * scale,
                    horizontal_padding: 8.0,
                });
            }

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

            let media_spec = build_post_media_grid_spec(post, tab, settings, is_full_available);
            let extra_h = estimate_extra_children_height(post, tab, scale);

            UniversalCardSpec {
                font_scale: scale,
                padding: card_padding_for_depth(*depth),
                header_items,
                is_matched,
                sub_header_texts: sub_headers,
                media_items: UniversalCardSpec::media_items_from_single(media_spec),
                body_text: (!post.text.is_empty()).then(|| Cow::Owned(post.text.clone())),
                is_body_expanded: true,
                footer_min_width: 260.0 * scale,
                footer_height: 28.0 * scale,
                extra_children_height: extra_h,
                min_inner_width: 280.0,
                ..Default::default()
            }
        }
    }
}
