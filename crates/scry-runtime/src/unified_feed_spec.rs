//! Toolkit-free [`UniversalCardSpec`] projection, header/stub formatting, and state-hash
//! calculation for scry's built-in `Container` `UnifiedFeed`, shared identically across
//! `scry-iced` and `scry-egui`.

use std::borrow::Cow;
use std::hash::{Hash, Hasher};

use scry_core::{
    CARD_MEDIA_GRID_GAP, CardMediaGridSpec, CardMediaSpec, CardMediaTileKind, CardMediaTileSpec,
    CardWidthMode, CollapsedCardStubSpec, DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT, FeedItem,
    FeedMediaAttachment, FeedMediaLayout, HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, HeaderItemSpec,
    MAX_CARD_MEDIA_GRID_TILES, MediaExpansionMode, RichTextSpan, RichTextStyle,
    StandardScreenshotJob, StreamCardSpec, StreamChipSpec, StreamMediaGridSpec,
    StreamMediaTileSpec, StreamQuotedCardSpec, StreamTone, TimestampDisplayMode,
    UNIFIED_FEED_THUMB_MAX_BOX, UniversalCardSpec, VirtualStream,
};

use crate::media::MediaStore;
use crate::timestamp::format_post_timestamp;

/// Formats a [`FeedItem`]'s timestamp using [`TimestampDisplayMode`] when `timestamp_unix > 0`,
/// falling back to `item.timestamp_display`.
pub fn unified_feed_timestamp_display(item: &FeedItem, mode: TimestampDisplayMode) -> String {
    format_post_timestamp(item.timestamp_unix, mode, Some(&item.timestamp_display))
}

/// Toolkit-neutral media classification for a [`FeedMediaAttachment`] in `UnifiedFeed`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnifiedFeedMediaKind {
    StaticImage,
    AnimatedGif,
    Video { badge_label: String },
}

/// Maps a 0-based `UnifiedFeed` attachment/tile index to its [`VirtualStream`] `SubKey` (`None`
/// for the primary tile `0`, `Some(idx)` for secondary tiles).
#[inline]
pub const fn unified_feed_tile_sub_key(tile_idx: u8) -> Option<u8> {
    if tile_idx == 0 { None } else { Some(tile_idx) }
}

/// Classifies a [`FeedMediaAttachment`] into static image, animated GIF, or video with an
/// uppercase extension badge.
pub fn unified_feed_attachment_media_kind(att: &FeedMediaAttachment) -> UnifiedFeedMediaKind {
    match att.kind {
        CardMediaTileKind::Video => UnifiedFeedMediaKind::Video {
            badge_label: att
                .full_media
                .as_ref()
                .and_then(|k| k.extension())
                .map(str::to_ascii_uppercase)
                .unwrap_or_else(|| "VIDEO".to_string()),
        },
        CardMediaTileKind::Gif => UnifiedFeedMediaKind::AnimatedGif,
        CardMediaTileKind::Image => {
            let is_gif = att
                .full_media
                .as_ref()
                .or(att.thumbnail.as_ref())
                .and_then(|k| k.extension())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("gif"));
            if is_gif {
                UnifiedFeedMediaKind::AnimatedGif
            } else {
                UnifiedFeedMediaKind::StaticImage
            }
        }
    }
}

/// Estimates the inner content width of a `UnifiedFeed` card given viewport width, horizontal
/// padding, [`CardWidthMode`], and optional max card width.
pub fn unified_feed_est_inner_width(
    vp_w: f32,
    h_pad: f32,
    card_width_mode: CardWidthMode,
    max_card_width: f32,
) -> f32 {
    let avail_outer = (vp_w - h_pad * 2.0).max(188.0);
    let max_outer = if matches!(card_width_mode, CardWidthMode::Expand) || max_card_width <= 0.0 {
        avail_outer
    } else {
        avail_outer.min(max_card_width).max(188.0)
    };
    (max_outer - 28.0).max(160.0)
}

/// Formats the primary header label for a [`FeedItem`] without a separate `handle_or_subtitle`.
pub fn unified_feed_header_text(item: &FeedItem) -> String {
    match (&item.author, &item.title) {
        (Some(a), Some(t)) if !t.is_empty() => format!("{a} — {t}"),
        (None, Some(t)) if !t.is_empty() => t.clone(),
        (Some(a), _) => a.clone(),
        _ => item.source_label.clone(),
    }
}

/// Collects sub-header metadata lines for a [`FeedItem`], appending non-empty attachment file-info
/// lines when using [`FeedMediaLayout::SideBySideThumbs`].
pub fn unified_feed_sub_header_lines(item: &FeedItem) -> Vec<String> {
    let mut lines = item.sub_headers.clone();
    if item.media_layout == FeedMediaLayout::SideBySideThumbs {
        for att in &item.media {
            if let Some(ref info) = att.file_info
                && !info.trim().is_empty()
            {
                lines.push(info.clone());
            }
        }
    }
    lines
}

/// Formats the collapsed filter-stub subject line for a [`FeedItem`].
pub fn unified_feed_stub_subject(item: &FeedItem) -> String {
    if let Some(ref handle) = item.handle_or_subtitle
        && !handle.is_empty()
    {
        format!("{} {} · {handle}", item.plugin_badge, item.source_label)
    } else if let Some(ref author) = item.author
        && !author.is_empty()
    {
        format!("{} {} · {author}", item.plugin_badge, item.source_label)
    } else {
        format!("{} {}", item.plugin_badge, item.source_label)
    }
}

/// Computes a deterministic layout-invalidation state hash for a `UnifiedFeed` stream slice.
pub fn unified_feed_state_hash(
    newest_first: bool,
    media_only: bool,
    items: &[FeedItem],
    highlight_query: Option<&str>,
    expansion_hash: u64,
    sub_focus: Option<u8>,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    newest_first.hash(&mut hasher);
    media_only.hash(&mut hasher);
    items.len().hash(&mut hasher);
    highlight_query.hash(&mut hasher);
    expansion_hash.hash(&mut hasher);
    sub_focus.hash(&mut hasher);
    let mut content_mix: u64 = 0;
    for (i, it) in items.iter().enumerate() {
        let media_ready_bits: u64 = it
            .media
            .iter()
            .enumerate()
            .fold(0u64, |acc, (mi, m)| {
                let t_bit = u64::from(m.thumbnail.is_some()) << ((mi * 2) & 62);
                let f_bit = u64::from(m.full_media.is_some()) << (((mi * 2) + 1) & 62);
                acc ^ t_bit ^ f_bit
            });
        let len_sig = (it.body_summary.len() as u64)
            ^ ((it.title.as_deref().map_or(0, str::len) as u64) << 16)
            ^ ((u64::from(it.thumbnail_path.is_some())) << 32)
            ^ ((it.media.len() as u64) << 36)
            ^ media_ready_bits.rotate_left(7);
        content_mix = content_mix.wrapping_add(len_sig.rotate_left((i & 63) as u32));
    }
    content_mix.hash(&mut hasher);
    hasher.finish()
}

fn resolve_attachment_natural_dims(
    att: &FeedMediaAttachment,
    media_store: Option<&MediaStore>,
) -> Option<(u32, u32)> {
    if let Some(dims) = att.natural_dims {
        return Some(dims);
    }
    if let Some(store) = media_store {
        if let Some(ref fk) = att.full_media
            && let Some(dims) = store.resolve_full_dimensions(fk.clone())
        {
            return Some(dims);
        }
        if let Some(ref tk) = att.thumbnail
            && let Some(dims) = store.resolve_full_dimensions(tk.clone())
        {
            return Some(dims);
        }
    }
    att.thumb_dims
}

fn is_attachment_static_full_ready(
    att: &FeedMediaAttachment,
    media_store: Option<&MediaStore>,
) -> bool {
    matches!(
        unified_feed_attachment_media_kind(att),
        UnifiedFeedMediaKind::StaticImage
    ) && media_store.is_some_and(|store| {
        att.full_media
            .as_ref()
            .or(att.thumbnail.as_ref())
            .is_some_and(|k| store.is_media_available(k.clone()))
    })
}

/// Canonical media-click dispatch outcome for a `UnifiedFeed` attachment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnifiedFeedMediaClickAction {
    PlayExternal { target: String, is_file: bool },
    ToggleInline,
}

/// Resolves whether clicking `att` in `UnifiedFeed` launches an external media player (preferring
/// a locally cached file on disk over `external_url` or `item.target_url`) or toggles inline
/// media expansion.
pub fn resolve_feed_media_click_action(
    att: &FeedMediaAttachment,
    item: &FeedItem,
) -> UnifiedFeedMediaClickAction {
    if att.kind == CardMediaTileKind::Video {
        if let Some(p_disk) = att
            .full_media
            .as_ref()
            .and_then(|k| k.as_disk_path())
            .filter(|p_disk| p_disk.is_file())
        {
            UnifiedFeedMediaClickAction::PlayExternal {
                target: p_disk.to_string_lossy().into_owned(),
                is_file: true,
            }
        } else {
            UnifiedFeedMediaClickAction::PlayExternal {
                target: att
                    .external_url
                    .clone()
                    .unwrap_or_else(|| item.target_url.clone()),
                is_file: false,
            }
        }
    } else {
        UnifiedFeedMediaClickAction::ToggleInline
    }
}

/// Resolves the navigation target URL for a quoted card inside `UnifiedFeed`.
pub fn resolve_feed_quoted_card_url<'a>(
    qc: &'a scry_core::FeedQuotedCard,
    item: &'a FeedItem,
) -> &'a str {
    if qc.target_url.trim().is_empty() {
        item.target_url.as_str()
    } else {
        qc.target_url.as_str()
    }
}

/// Canonical source badge string (`"{plugin_badge} {source_label}"`) for `UnifiedFeed` cards.
pub fn format_unified_feed_source_badge(item: &FeedItem) -> String {
    format!("{} {}", item.plugin_badge, item.source_label)
}

/// Projects a canonical [`UniversalCardSpec`] for a `UnifiedFeed` item using toolkit-free
/// [`VirtualStream`] expansion/zoom state and optional [`MediaStore`] dimension probing.
pub fn project_unified_feed_card_spec<'a>(
    item: &'a FeedItem,
    stub_reason: Option<&'a str>,
    is_matched: bool,
    uf_stream: &VirtualStream<u8>,
    media_store: Option<&MediaStore>,
    max_exp_h: f32,
) -> UniversalCardSpec<'a> {
    project_unified_feed_card_spec_with_mode(
        item,
        stub_reason,
        is_matched,
        uf_stream,
        media_store,
        max_exp_h,
        false,
    )
}

/// Resolves the per-card active attachment index (`0..total_tiles`) for `item_key` in a
/// `UnifiedFeed` stream so unfocused cards keep their own page/attachment state independently.
pub fn unified_feed_active_tile(
    stream: &VirtualStream<u8>,
    item_key: u64,
    total_tiles: usize,
) -> usize {
    stream.active_root_attachment(item_key, total_tiles)
}

/// Computes the 4-tile sliding page start offset for `PostBodyGrid` cards with more than
/// [`MAX_CARD_MEDIA_GRID_TILES`] attachments so `{`/`}` can browse every attachment inline.
pub fn unified_feed_grid_page_start(total_tiles: usize, active_tile: usize) -> usize {
    if total_tiles > MAX_CARD_MEDIA_GRID_TILES {
        (active_tile.min(total_tiles.saturating_sub(1)) / MAX_CARD_MEDIA_GRID_TILES)
            * MAX_CARD_MEDIA_GRID_TILES
    } else {
        0
    }
}

/// Projects a canonical [`UniversalCardSpec`] for a `UnifiedFeed` item, omitting interactive
/// selection checkboxes and `"Open →"` controls when `for_screenshot` is `true`.
pub fn project_unified_feed_card_spec_with_mode<'a>(
    item: &'a FeedItem,
    stub_reason: Option<&'a str>,
    is_matched: bool,
    uf_stream: &VirtualStream<u8>,
    media_store: Option<&MediaStore>,
    max_exp_h: f32,
    for_screenshot: bool,
) -> UniversalCardSpec<'a> {
    let badge_str = format_unified_feed_source_badge(item);
    let item_key = item.stable_u64_key();
    if let Some(reason) = stub_reason
        && !uf_stream.is_filter_stub_expanded(item_key)
    {
        let stub_spec = CollapsedCardStubSpec::new(
            unified_feed_stub_subject(item),
            Some(Cow::Borrowed(reason)),
        );
        return UniversalCardSpec::from_collapsed_stub(&stub_spec, 1.0, 12.0.into(), is_matched);
    }

    let mut header_items = Vec::with_capacity(6);
    if !for_screenshot {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed("☐"),
            font_size: 11.0,
            horizontal_padding: 8.0,
        });
    }
    header_items.push(HeaderItemSpec {
        label: Cow::Owned(badge_str),
        font_size: 11.0,
        horizontal_padding: 12.0,
    });
    if let Some(ref handle) = item.handle_or_subtitle {
        if let Some(ref a) = item.author
            && !a.is_empty()
        {
            header_items.push(HeaderItemSpec {
                label: Cow::Borrowed(a.as_str()),
                font_size: 13.5,
                horizontal_padding: 0.0,
            });
        }
        if !handle.is_empty() {
            header_items.push(HeaderItemSpec {
                label: Cow::Borrowed(handle.as_str()),
                font_size: 12.5,
                horizontal_padding: 0.0,
            });
        }
        if let Some(ref t) = item.title
            && !t.is_empty()
        {
            header_items.push(HeaderItemSpec {
                label: Cow::Borrowed(t.as_str()),
                font_size: 13.5,
                horizontal_padding: 0.0,
            });
        }
    } else {
        header_items.push(HeaderItemSpec {
            label: Cow::Owned(unified_feed_header_text(item)),
            font_size: 13.5,
            horizontal_padding: 0.0,
        });
    }
    let ts_label = unified_feed_timestamp_display(item, TimestampDisplayMode::SystemTime);
    if !ts_label.is_empty() {
        header_items.push(HeaderItemSpec {
            label: Cow::Owned(ts_label),
            font_size: 11.5,
            horizontal_padding: 0.0,
        });
    }
    for hb in &item.header_badges {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed(hb.as_str()),
            font_size: 11.0,
            horizontal_padding: 12.0,
        });
    }

    let sub_lines = unified_feed_sub_header_lines(item);
    let sub_header_texts: Vec<Cow<'a, str>> = sub_lines.into_iter().map(Cow::Owned).collect();

    let eff_media = item.effective_media();
    let media_items: Vec<CardMediaSpec> = if eff_media.is_empty() {
        Vec::new()
    } else if item.media_layout == FeedMediaLayout::PostBodyGrid {
        let active_tile = unified_feed_active_tile(uf_stream, item_key, eff_media.len());
        let page_start = unified_feed_grid_page_start(eff_media.len(), active_tile);
        let tile_specs: Vec<CardMediaTileSpec> = eff_media
            .iter()
            .enumerate()
            .skip(page_start)
            .take(MAX_CARD_MEDIA_GRID_TILES)
            .map(|(t_idx, att)| {
                let ti = t_idx.min(u8::MAX as usize) as u8;
                let exp =
                    uf_stream.media_expansion_mode(item_key, unified_feed_tile_sub_key(ti).as_ref());
                let blurred =
                    att.sensitive_blurred && !uf_stream.is_sensitive_revealed(item_key, Some(&ti));
                CardMediaTileSpec {
                    kind: att.kind,
                    thumb_dims: att.thumb_dims,
                    natural_dims: resolve_attachment_natural_dims(att, media_store),
                    expansion_mode: exp,
                    full_ready: is_attachment_static_full_ready(att, media_store),
                    sensitive_blurred: blurred,
                }
            })
            .collect();
        UniversalCardSpec::media_items_from_single(CardMediaSpec::Grid(
            CardMediaGridSpec::from_slice(&tile_specs)
                .with_gap(CARD_MEDIA_GRID_GAP)
                .with_max_grid_height(DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT)
                .with_max_expanded_height(max_exp_h)
                .with_scrollbar_allowance(HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE)
                .with_after_body(true),
        ))
    } else {
        eff_media
            .iter()
            .enumerate()
            .map(|(att_idx, att)| {
                let ti = att_idx.min(u8::MAX as usize) as u8;
                let exp =
                    uf_stream.media_expansion_mode(item_key, unified_feed_tile_sub_key(ti).as_ref());
                let (tn_w, tn_h) = match att.thumb_dims {
                    Some((w, h)) => (Some(w), Some(h)),
                    None => (None, None),
                };
                let resolved_nat = resolve_attachment_natural_dims(att, media_store);
                let (orig_w, orig_h) = match resolved_nat {
                    Some((w, h)) => (Some(w), Some(h)),
                    None => (None, None),
                };
                if att.kind == CardMediaTileKind::Video {
                    CardMediaSpec::Thumbnail {
                        tn_w,
                        tn_h,
                        orig_w,
                        orig_h,
                        max_box: UNIFIED_FEED_THUMB_MAX_BOX,
                        extra_height: 0.0,
                    }
                } else if is_attachment_static_full_ready(att, media_store)
                    && exp.is_full_resolution()
                {
                    let (ow, oh) = resolved_nat.unwrap_or((125, 125));
                    CardMediaSpec::FullResImage {
                        orig_w: ow,
                        orig_h: oh,
                        scrollbar_allowance: HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
                    }
                } else if exp.is_expanded() {
                    let (ow, oh) = resolved_nat.unwrap_or((150, 150));
                    CardMediaSpec::ExpandedImage {
                        orig_w: ow,
                        orig_h: oh,
                        max_expanded_height: max_exp_h,
                    }
                } else {
                    CardMediaSpec::Thumbnail {
                        tn_w,
                        tn_h,
                        orig_w,
                        orig_h,
                        max_box: UNIFIED_FEED_THUMB_MAX_BOX,
                        extra_height: 0.0,
                    }
                }
            })
            .collect()
    };

    let mut extra_children_height = 0.0_f32;
    let mut min_inner_width = 0.0_f32;
    if let Some(ref qc) = item.quoted_card {
        let lines = (qc.body_text.chars().count() / 68).clamp(1, 6) as f32;
        extra_children_height += 36.0 + lines * 18.0;
        min_inner_width = min_inner_width.max(300.0);
    }

    let (footer_min_width, footer_height) = if item.footer_badges.is_empty() {
        (0.0, 0.0)
    } else {
        let pills_w: f32 = item
            .footer_badges
            .iter()
            .map(|s| (s.chars().count() as f32) * 6.8 + 16.0)
            .sum::<f32>()
            + (item.footer_badges.len().saturating_sub(1) as f32) * 8.0;
        (pills_w.min(360.0), 22.0)
    };

    UniversalCardSpec {
        header_items,
        right_header_items: if for_screenshot {
            Vec::new()
        } else {
            vec![HeaderItemSpec {
                label: Cow::Borrowed("Open →"),
                font_size: 12.0,
                horizontal_padding: 16.0,
            }]
        },
        is_matched,
        sub_header_texts,
        media_items,
        body_text: (!item.body_summary.is_empty()).then_some(Cow::Borrowed(&item.body_summary)),
        extra_children_height,
        footer_min_width,
        footer_height,
        min_inner_width,
        ..UniversalCardSpec::default()
    }
}

/// Projects a [`FeedItem`] into a toolkit-free [`StreamCardSpec<()>`] suitable for
/// `StandardPluginView` rendering and [`StandardScreenshotJob`] offscreen capture.
pub fn project_unified_feed_stream_card(
    item: &FeedItem,
    stub_reason: Option<&str>,
    stream: &VirtualStream<u8>,
    card_width_mode: CardWidthMode,
    max_card_width: f32,
    timestamp_mode: TimestampDisplayMode,
    for_screenshot: bool,
) -> StreamCardSpec<()> {
    let item_key = item.stable_u64_key();
    let is_collapsed_stub =
        stub_reason.is_some() && !stream.is_filter_stub_expanded(item_key);

    let mut header_chips = Vec::with_capacity(3);
    header_chips.push(StreamChipSpec {
        text: format_unified_feed_source_badge(item),
        tone: StreamTone::Accent,
        bold: true,
        on_click: None,
    });
    if let Some(ref author) = item.author
        && !author.trim().is_empty()
    {
        header_chips.push(StreamChipSpec {
            text: author.clone(),
            tone: StreamTone::Secondary,
            bold: false,
            on_click: None,
        });
    }
    let ts = unified_feed_timestamp_display(item, timestamp_mode);
    if !ts.trim().is_empty() {
        header_chips.push(StreamChipSpec {
            text: ts,
            tone: StreamTone::Muted,
            bold: false,
            on_click: None,
        });
    }

    let body_spans = if is_collapsed_stub || item.body_summary.trim().is_empty() {
        Vec::new()
    } else {
        vec![RichTextSpan {
            text: item.body_summary.clone(),
            style: RichTextStyle::Plain,
            bold: false,
            underline: false,
            highlight: false,
            link: None,
            hover_preview_key: None,
        }]
    };

    let eff_media = item.effective_media();
    let media_grid = (!is_collapsed_stub && !eff_media.is_empty()).then(|| {
        let total_tiles = eff_media.len();
        let active_tile = unified_feed_active_tile(stream, item_key, total_tiles);
        let page_start = unified_feed_grid_page_start(total_tiles, active_tile);
        let mut any_blurred = false;
        let mut grid_exp = MediaExpansionMode::Thumbnail;
        let tiles = eff_media
            .iter()
            .enumerate()
            .skip(page_start)
            .take(MAX_CARD_MEDIA_GRID_TILES)
            .map(|(idx, att)| {
                let ti = idx.min(u8::MAX as usize) as u8;
                let exp = stream.media_expansion_mode(item_key, unified_feed_tile_sub_key(ti).as_ref());
                if exp != MediaExpansionMode::Thumbnail && grid_exp == MediaExpansionMode::Thumbnail {
                    grid_exp = exp;
                }
                if att.sensitive_blurred && !stream.is_sensitive_revealed(item_key, Some(&ti)) {
                    any_blurred = true;
                }
                let badge = match unified_feed_attachment_media_kind(att) {
                    UnifiedFeedMediaKind::StaticImage => None,
                    UnifiedFeedMediaKind::AnimatedGif => Some("GIF".to_string()),
                    UnifiedFeedMediaKind::Video { badge_label } => Some(badge_label),
                };
                StreamMediaTileSpec {
                    attachment_idx: idx,
                    thumbnail: att.thumbnail.clone(),
                    full_media: att.full_media.clone().or_else(|| att.thumbnail.clone()),
                    natural_dims: att.natural_dims,
                    kind: att.kind,
                    badge_label: badge,
                    expansion_mode: Some(exp),
                    is_sub_focused: false,
                    on_press: None,
                    on_toggle_zoom: None,
                    on_reveal_sensitive: None,
                }
            })
            .collect();
        StreamMediaGridSpec {
            tiles,
            expansion_mode: grid_exp,
            sensitive_blurred: any_blurred,
            max_expanded_height: DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT,
        }
    });

    let quoted_card = (!is_collapsed_stub)
        .then_some(item.quoted_card.as_ref())
        .flatten()
        .map(|q| {
            Box::new(StreamQuotedCardSpec {
                author_label: q.author_label.clone(),
                timestamp_label: String::new(),
                body_spans: if q.body_text.trim().is_empty() {
                    Vec::new()
                } else {
                    vec![RichTextSpan {
                        text: q.body_text.clone(),
                        style: RichTextStyle::Plain,
                        bold: false,
                        underline: false,
                        highlight: false,
                        link: None,
                        hover_preview_key: None,
                    }]
                },
                meta_label: None,
                on_click: None,
            })
        });

    StreamCardSpec {
        key: format!("uf:{item_key}"),
        item_key,
        title: (!is_collapsed_stub)
            .then(|| {
                item.title
                    .as_ref()
                    .filter(|t| !t.trim().is_empty())
                    .map(|t| (t.clone(), None))
            })
            .flatten(),
        header_chips,
        body_spans,
        media_grid,
        quoted_card,
        media_pills: Vec::new(),
        embeds: Vec::new(),
        footer_pills: Vec::new(),
        raw_depth: 0,
        is_focused: false,
        is_selected: !for_screenshot && stream.is_card_selected(item_key),
        is_matched: false,
        is_op: false,
        is_sticky: false,
        is_category_header: false,
        dimmed: false,
        is_filtered_stub: is_collapsed_stub,
        filtered_stub_label: is_collapsed_stub.then(|| unified_feed_stub_subject(item)),
        on_reveal_stub: None,
        on_click: None,
        on_middle_click: None,
        width_mode: card_width_mode,
        max_width_px: max_card_width.max(0.0).round() as u32,
        hover_target_key: None,
    }
}

/// Converts a [`crate::UnifiedFeedScreenshotJob`] into a canonical [`StandardScreenshotJob`]
/// directly renderable by any frontend's standard offscreen screenshot renderer.
pub fn project_unified_feed_screenshot_job(
    job: &crate::UnifiedFeedScreenshotJob,
) -> StandardScreenshotJob {
    let cards = job
        .items
        .iter()
        .map(|item| {
            let item_key = item.stable_u64_key();
            let stub_reason = job
                .collapsed_stub_reasons
                .get(&item_key)
                .map(String::as_str);
            project_unified_feed_stream_card(
                item,
                stub_reason,
                &job.stream,
                job.card_width_mode,
                job.max_card_width,
                TimestampDisplayMode::SystemTime,
                true,
            )
        })
        .collect();
    StandardScreenshotJob {
        plugin_prefix: "unified_feed",
        cards,
        max_visual_depth: 0,
        width_mode: job.card_width_mode,
        max_card_width: job.max_card_width,
        render_width: job.render_width.max(320.0),
        font_scale: job.font_scale.clamp(0.5, 3.0),
        crop_to_content_width: job.card_width_mode != CardWidthMode::Expand,
        effective_theme: job.effective_theme.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::{FeedQuotedCard, MediaKey};

    fn sample_feed_item() -> FeedItem {
        FeedItem {
            id: "x:1".to_string(),
            plugin_id: "x".to_string(),
            plugin_badge: "𝕏".to_string(),
            source_label: "@rustlang".to_string(),
            author: Some("Rust".to_string()),
            handle_or_subtitle: Some("@rustlang".to_string()),
            title: Some("Release".to_string()),
            body_summary: "Rust 1.99 released".to_string(),
            timestamp_unix: 1_700_000_000,
            timestamp_display: "1m".to_string(),
            is_unread: false,
            is_highlighted: false,
            thumbnail_path: None,
            header_badges: vec!["Pinned".to_string()],
            sub_headers: vec!["via web".to_string()],
            media: vec![FeedMediaAttachment {
                thumbnail: Some(MediaKey::Disk(std::path::PathBuf::from("/tmp/a.jpg"))),
                full_media: Some(MediaKey::Disk(std::path::PathBuf::from("/tmp/a.gif"))),
                thumb_dims: Some((120, 90)),
                natural_dims: Some((800, 600)),
                kind: CardMediaTileKind::Image,
                file_info: Some("a.gif (800x600)".to_string()),
                external_url: None,
                sensitive_blurred: false,
            }],
            media_layout: FeedMediaLayout::PostBodyGrid,
            quoted_card: Some(Box::new(FeedQuotedCard {
                author_label: "Clippy @clippy".to_string(),
                body_text: "Zero warnings!".to_string(),
                target_url: "https://x.com/clippy/status/2".to_string(),
            })),
            footer_badges: vec!["♡ 42".to_string(), "↻ 10".to_string()],
            target_url: "https://x.com/rustlang/status/1".to_string(),
            source_tab_id: 1,
        }
    }

    #[test]
    fn test_project_unified_feed_card_spec_stub_grid_quoted_and_state_hash() {
        let item = sample_feed_item();
        let mut stream = VirtualStream::<u8>::new();

        // 1. Collapsed filter stub short-circuits full card spec
        let stub = project_unified_feed_card_spec(&item, Some("Muted"), true, &stream, None, 600.0);
        assert!(stub.is_matched);
        assert!(stub.media_items.is_empty());

        // 2. Normal PostBodyGrid card includes grid spec, quoted card height, and footer pills
        let full = project_unified_feed_card_spec(&item, None, false, &stream, None, 600.0);
        assert!(matches!(full.media_items.first(), Some(CardMediaSpec::Grid(_))));
        assert!(full.extra_children_height >= 54.0);
        assert!(full.min_inner_width >= 300.0);
        assert!(full.footer_min_width > 0.0 && full.footer_height == 22.0);
        assert_eq!(
            unified_feed_attachment_media_kind(&item.media[0]),
            UnifiedFeedMediaKind::AnimatedGif
        );

        // 3. State hash changes when sort/filter/expansion changes
        let h1 = unified_feed_state_hash(true, false, std::slice::from_ref(&item), None, 0, None);
        let h2 = unified_feed_state_hash(false, false, std::slice::from_ref(&item), None, 0, None);
        assert_ne!(h1, h2);

        // 4. Expanded filter stub reveals full card
        stream.toggle_filter_stub_expanded(item.stable_u64_key());
        let expanded =
            project_unified_feed_card_spec(&item, Some("Muted"), false, &stream, None, 600.0);
        assert!(!expanded.media_items.is_empty());

        // 5. Screenshot mode omits checkbox & Open button cleanly without positional removal
        let shot = project_unified_feed_card_spec_with_mode(
            &item,
            None,
            false,
            &stream,
            None,
            600.0,
            true,
        );
        assert!(shot.right_header_items.is_empty());
        assert_eq!(shot.header_items.len(), full.header_items.len() - 1);

        // 6. Media click action & quoted URL helpers
        assert_eq!(
            resolve_feed_media_click_action(&item.media[0], &item),
            UnifiedFeedMediaClickAction::ToggleInline
        );
        let mut vid = item.media[0].clone();
        vid.kind = CardMediaTileKind::Video;
        vid.external_url = Some("https://video.example/clip.mp4".to_string());
        assert_eq!(
            resolve_feed_media_click_action(&vid, &item),
            UnifiedFeedMediaClickAction::PlayExternal {
                target: "https://video.example/clip.mp4".to_string(),
                is_file: false,
            }
        );
        let qc = item.quoted_card.as_ref().unwrap();
        assert_eq!(resolve_feed_quoted_card_url(qc, &item), "https://x.com/clippy/status/2");

        // 7. StreamCardSpec projection for StandardPluginView & StandardScreenshotJob
        //    preserves per-tile expansion, blur, and >4-tile sliding page window.
        let mut item6 = item.clone();
        item6.media = (0..6)
            .map(|i| {
                let mut m = item.media[0].clone();
                m.thumbnail = Some(MediaKey::ephemeral(format!("uf_t{i}")));
                m.full_media = Some(MediaKey::ephemeral(format!("uf_f{i}")));
                m.sensitive_blurred = i == 4;
                m
            })
            .collect();
        let mut paged_stream: VirtualStream<u8> = VirtualStream::new();
        paged_stream.sub_focus = Some(4);
        let _ = paged_stream.set_active_attachment_at_path(vec![item6.stable_u64_key()], 4);
        paged_stream.set_media_expanded(item6.stable_u64_key(), unified_feed_tile_sub_key(4), true);
        assert_eq!(unified_feed_grid_page_start(6, 0), 0);
        assert_eq!(unified_feed_grid_page_start(6, 3), 0);
        assert_eq!(unified_feed_grid_page_start(6, 4), 4);
        let scard = project_unified_feed_stream_card(
            &item6,
            None,
            &paged_stream,
            CardWidthMode::Tight,
            800.0,
            TimestampDisplayMode::SystemTime,
            true,
        );
        assert_eq!(scard.item_key, item6.stable_u64_key());
        let sgrid = scard.media_grid.as_ref().expect("media_grid");
        assert_eq!(sgrid.tiles.len(), 2, "page 2 of 6-image grid must contain 2 tiles");
        assert_eq!(sgrid.tiles[0].attachment_idx, 4);
        assert_eq!(sgrid.tile_expansion_mode(&sgrid.tiles[0]), MediaExpansionMode::Fit);
        assert_eq!(sgrid.tile_expansion_mode(&sgrid.tiles[1]), MediaExpansionMode::Thumbnail);
        assert!(sgrid.sensitive_blurred);
        assert!(!sgrid.tiles[0].is_sub_focused);
        assert!(scard.quoted_card.is_some());
    }
}
