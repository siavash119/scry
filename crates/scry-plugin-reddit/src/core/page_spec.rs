//! Toolkit-free [`StreamPageSpec<RedditMessage>`] projection for `RedditPlugin`.
//!
//! Projects Reddit `Subreddit`, `Thread`, `User`, and `Search` tabs (in both `Stream` and
//! `Catalog` modes, including `CardMediaGrid`, recursive nested comments, `Load More`, and
//! `AuthRecoveryBanner`) into a single declarative [`StreamPageSpec<RedditMessage>`] rendered
//! identically by `StandardIcedView` and `StandardEguiView`.

use std::hash::{Hash, Hasher};

use scry_core::{
    CardMediaTileKind, IconId, ListingViewMode, NestedCardNode, RefreshWave, RichTextSpan,
    StreamCardSpec, StreamCatalogTileItem, StreamChipSpec, StreamFooterPillSpec,
    StreamLoadMoreSpec, StreamMediaGridSpec, StreamMediaTileSpec, StreamPageBody, StreamPageSpec,
    StreamQuotedCardSpec, StreamTone, TabId, TimestampDisplayMode, ToolbarItem, ToolbarSpec,
};

use crate::core::card_spec::{
    RedditCardSpec, RedditCardTone, RedditHeaderItem, RedditLinkTarget, RedditNestedCardNode,
};
use crate::core::{RedditCore, RedditMessage, RedditTabSession, reddit_card_stream_key};
use crate::model::{
    RedditCommentSort, RedditListingSort, RedditRoute, RedditSearchSort, RedditThreadViewMode,
    RedditTimeRange, RedditUserTab,
};

fn map_tone(tone: RedditCardTone) -> StreamTone {
    match tone {
        RedditCardTone::Primary => StreamTone::Primary,
        RedditCardTone::Secondary | RedditCardTone::Neutral => StreamTone::Secondary,
        RedditCardTone::Muted => StreamTone::Muted,
        RedditCardTone::Accent => StreamTone::Accent,
        RedditCardTone::Success => StreamTone::Success,
        RedditCardTone::Warning => StreamTone::Warning,
        RedditCardTone::Danger => StreamTone::Danger,
    }
}

fn map_spans(
    tab_id: TabId,
    spans: &[RichTextSpan<RedditLinkTarget>],
) -> Vec<RichTextSpan<RedditMessage>> {
    spans
        .iter()
        .map(|sp| RichTextSpan {
            text: sp.text.clone(),
            style: sp.style,
            bold: sp.bold,
            underline: sp.underline,
            highlight: sp.highlight,
            link: sp.link.as_ref().map(|target| RedditMessage::OpenLink {
                tab_id,
                target: target.clone(),
            }),
        })
        .collect()
}

/// Converts a single [`RedditCardSpec`] into a toolkit-free [`StreamCardSpec<RedditMessage>`]
/// shared by both live views and offscreen screenshots.
#[allow(clippy::too_many_arguments)]
pub fn reddit_card_to_stream_card(
    tab_id: TabId,
    _card_idx: usize,
    item_key: u64,
    card_key: &str,
    raw_depth: u16,
    spec: &RedditCardSpec,
    sess: &RedditTabSession,
    is_matched: bool,
    for_screenshot: bool,
) -> StreamCardSpec<RedditMessage> {
    let header_chips: Vec<StreamChipSpec<RedditMessage>> = spec
        .header_items
        .iter()
        .map(|it| match it {
            RedditHeaderItem::Badge { label, tone } => StreamChipSpec {
                text: label.clone(),
                tone: map_tone(*tone),
                bold: true,
                on_click: None,
            },
            RedditHeaderItem::Text { text, tone, bold } => StreamChipSpec {
                text: text.clone(),
                tone: map_tone(*tone),
                bold: *bold,
                on_click: None,
            },
        })
        .collect();

    let body_spans = map_spans(tab_id, &spec.body_spans);

    let media_grid = spec.media_grid.as_ref().map(|grid| {
        let sub_id = grid.submission_id.clone();
        let total_tiles = grid.tiles.len();
        let active_att = if total_tiles == 0 {
            0
        } else {
            grid.active_attachment.min(total_tiles - 1)
        };
        let max_tiles = scry_core::MAX_CARD_MEDIA_GRID_TILES;
        let page_start = if total_tiles > max_tiles {
            (active_att / max_tiles) * max_tiles
        } else {
            0
        };
        let tiles = grid
            .tiles
            .iter()
            .enumerate()
            .skip(page_start)
            .take(max_tiles)
            .map(|(att_idx, tile)| {
                let tk = sess.media_key_for_url(&tile.thumb_key);
                let fk = tile
                    .full_key
                    .as_deref()
                    .and_then(|u| sess.media_key_for_url(u))
                    .or_else(|| tk.clone());
                let kind = if tile.is_video {
                    CardMediaTileKind::Video
                } else if tile.is_gif {
                    CardMediaTileKind::Gif
                } else {
                    CardMediaTileKind::Image
                };
                let full_url = tile
                    .full_key
                    .clone()
                    .unwrap_or_else(|| tile.thumb_key.clone());
                let tile_expansion = grid.tile_expansion_mode(att_idx);
                let is_sub_focused =
                    !for_screenshot && spec.is_focused && total_tiles > 1 && att_idx == active_att;
                let (on_press, on_toggle_zoom) = if for_screenshot {
                    (None, None)
                } else if tile.is_external_link {
                    (
                        Some(RedditMessage::OpenLink {
                            tab_id,
                            target: RedditLinkTarget::ExternalUrl(full_url),
                        }),
                        None,
                    )
                } else {
                    (
                        Some(RedditMessage::ActivateMediaTile {
                            tab_id,
                            item_key,
                            attachment_idx: att_idx,
                            full_url: full_url.clone(),
                            is_video: tile.is_video,
                        }),
                        Some(RedditMessage::ToggleMediaZoom {
                            tab_id,
                            item_key,
                            attachment_idx: att_idx,
                            full_url,
                        }),
                    )
                };
                StreamMediaTileSpec {
                    attachment_idx: att_idx,
                    thumbnail: tk,
                    full_media: fk,
                    natural_dims: tile.width.zip(tile.height),
                    kind,
                    badge_label: tile.badge.clone(),
                    expansion_mode: Some(tile_expansion),
                    is_sub_focused,
                    on_press,
                    on_toggle_zoom,
                    on_reveal_sensitive: (!for_screenshot).then(|| {
                        RedditMessage::RevealSensitive {
                            tab_id,
                            submission_id: sub_id.clone(),
                        }
                    }),
                }
            })
            .collect();
        StreamMediaGridSpec {
            tiles,
            expansion_mode: grid.expansion_mode,
            sensitive_blurred: grid.sensitive_blurred,
            max_expanded_height: 520.0,
        }
    });

    let quoted_card = spec.embedded_quote.as_ref().map(|q| {
        Box::new(StreamQuotedCardSpec {
            author_label: q.author_label.clone(),
            timestamp_label: q.timestamp_label.clone(),
            body_spans: map_spans(tab_id, &q.body_spans),
            meta_label: q.meta_label.clone(),
            on_click: None,
        })
    });

    let footer_pills: Vec<StreamFooterPillSpec<RedditMessage>> = if for_screenshot {
        Vec::new()
    } else {
        spec.footer_pills
            .iter()
            .map(|pill| StreamFooterPillSpec {
                label: pill.label.clone(),
                tone: map_tone(pill.tone),
                on_click: pill.action.as_ref().map(|target| RedditMessage::OpenLink {
                    tab_id,
                    target: target.clone(),
                }),
                hint_id: None,
            })
            .collect()
    };

    let on_reveal_stub = if spec.is_stub && !for_screenshot {
        Some(RedditMessage::OpenLink {
            tab_id,
            target: RedditLinkTarget::RevealStub(card_key.to_string()),
        })
    } else {
        None
    };

    let is_sticky = spec.header_items.iter().any(|it| {
        matches!(
            it,
            RedditHeaderItem::Badge { label, .. } if label.eq_ignore_ascii_case("PINNED") || label.eq_ignore_ascii_case("STICKY")
        )
    });

    StreamCardSpec {
        key: card_key.to_string(),
        item_key,
        title: None,
        header_chips,
        body_spans,
        media_grid,
        quoted_card,
        media_pills: Vec::new(),
        embeds: Vec::new(),
        footer_pills,
        raw_depth,
        is_focused: spec.is_focused && !for_screenshot,
        is_selected: spec.is_selected && !for_screenshot,
        is_matched: is_matched && !for_screenshot,
        is_op: card_key.starts_with("sub:") && raw_depth == 0,
        is_sticky,
        is_category_header: false,
        dimmed: false,
        is_filtered_stub: spec.is_stub,
        filtered_stub_label: spec
            .is_stub
            .then(|| "Filtered item — click to reveal".to_string()),
        on_reveal_stub,
        on_click: None,
        on_middle_click: None,
        width_mode: spec.width_mode,
        max_width_px: spec.max_width_px.max(0.0).round() as u32,
    }
}

/// Recursively converts a [`RedditNestedCardNode`] into a [`NestedCardNode<StreamCardSpec<RedditMessage>>`].
fn convert_nested_node(
    tab_id: TabId,
    node: &RedditNestedCardNode,
    sess: &RedditTabSession,
    search_highlight_on: bool,
    for_screenshot: bool,
) -> NestedCardNode<StreamCardSpec<RedditMessage>> {
    let card_idx = node.item_key as usize;
    let is_matched = search_highlight_on && sess.search_matches.binary_search(&card_idx).is_ok();
    let spec = reddit_card_to_stream_card(
        tab_id,
        card_idx,
        node.item_key,
        &node.card_key,
        node.raw_depth,
        &node.spec,
        sess,
        is_matched,
        for_screenshot,
    );
    let children = node
        .children
        .iter()
        .map(|c| convert_nested_node(tab_id, c, sess, search_highlight_on, for_screenshot))
        .collect();
    NestedCardNode {
        card_idx,
        item_key: node.item_key,
        raw_depth: node.raw_depth,
        spec,
        children,
    }
}

/// Computes the deterministic layout invalidation hash for a Reddit tab session.
pub fn compute_reddit_state_hash(
    core: &RedditCore,
    route: &RedditRoute,
    sess: &RedditTabSession,
    timestamp_mode: TimestampDisplayMode,
) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    route.hash(&mut h);
    sess.filter_query.hash(&mut h);
    sess.media_only.hash(&mut h);
    std::mem::discriminant(&sess.effective_thread_view_mode(&core.settings)).hash(&mut h);
    sess.effective_listing_view_mode(&core.settings).hash(&mut h);
    sess.collapsed_comments.len().hash(&mut h);
    sess.flat_expanded_replies.state_hash().hash(&mut h);
    sess.revealed_sensitive.len().hash(&mut h);
    sess.revealed_stubs.len().hash(&mut h);
    sess.downloaded_media.len().hash(&mut h);
    sess.listing.as_ref().map(|p| p.submissions.len()).hash(&mut h);
    sess.thread.as_ref().map(|t| t.roots.len()).hash(&mut h);
    sess.stream.layout_geometry_hash().hash(&mut h);
    core.settings.card_width_mode.hash(&mut h);
    core.settings.max_card_width_px.hash(&mut h);
    core.settings.gallery_layout_mode.hash(&mut h);
    timestamp_mode.hash(&mut h);
    h.finish()
}

/// Projects a Reddit tab into a complete toolkit-free [`StreamPageSpec<RedditMessage>`].
#[allow(clippy::too_many_arguments)]
pub fn project_reddit_page_spec(
    core: &RedditCore,
    tab_id: TabId,
    route: &RedditRoute,
    sess: &RedditTabSession,
    is_private: bool,
    search_highlight_on: bool,
    cmd_held: bool,
    timestamp_mode: TimestampDisplayMode,
) -> StreamPageSpec<RedditMessage> {
    let mut tb = ToolbarSpec::new().title(format!("Reddit · {}", route.default_title()));
    if let Some(tree) = &sess.thread {
        tb = tb.push_pill(format!("{} comments", tree.submission.num_comments));
    } else if let Some(page) = &sess.listing {
        tb = tb.push_pill(format!("{} posts", page.submissions.len()));
    }
    if let Some(refreshed) = sess.formatted_refreshed_pill(timestamp_mode) {
        tb = tb.push_pill(refreshed);
    }
    tb = tb.push_refresh(
        RefreshWave::from_active(sess.loading),
        RedditMessage::RefreshTab(tab_id),
    );

    let selected_count = sess.stream.selected_count();
    if selected_count > 0 || sess.stream.is_selected_only() {
        tb = tb
            .push_right_toggle(
                None,
                format!("Selected ({selected_count})"),
                sess.stream.is_selected_only(),
                None,
                RedditMessage::ToggleSelectedOnly(tab_id),
            )
            .push_right_button(None, "Clear", RedditMessage::ClearSelection(tab_id))
            .push_right_button(
                None,
                "Screenshot",
                RedditMessage::ScreenshotSelected(tab_id),
            );
    }

    match route {
        RedditRoute::Subreddit { sort, time, .. } => {
            for s in RedditListingSort::ALL {
                tb = tb.push_left_toggle(
                    None,
                    s.label(),
                    *sort == s,
                    None,
                    RedditMessage::SelectListingSort { tab_id, sort: s },
                );
            }
            if *sort == RedditListingSort::Top {
                let cur_t = time.unwrap_or_default();
                for t in RedditTimeRange::ALL {
                    tb = tb.push_left_toggle(
                        None,
                        t.label(),
                        cur_t == t,
                        None,
                        RedditMessage::SelectTimeRange { tab_id, time: t },
                    );
                }
            }
        }
        RedditRoute::Thread { sort, .. } => {
            let cur_s = sort.unwrap_or(core.settings.default_comment_sort);
            for s in [
                RedditCommentSort::Best,
                RedditCommentSort::Top,
                RedditCommentSort::New,
            ] {
                tb = tb.push_left_toggle(
                    None,
                    s.label(),
                    cur_s == s,
                    None,
                    RedditMessage::SelectCommentSort { tab_id, sort: s },
                );
            }
            let thread_mode = sess.effective_thread_view_mode(&core.settings);
            let is_flat = thread_mode == RedditThreadViewMode::Flat;
            tb = tb.push_right_toggle(
                None,
                if is_flat { "≡ Flat" } else { "↳ Threaded" },
                is_flat,
                Some(92.0),
                RedditMessage::ToggleThreadViewMode(tab_id),
            );
            tb = tb.push_right(ToolbarItem::ArchiveControls {
                state: sess.archive_state,
                is_private,
                has_missing_media: sess.has_missing_archive_media(),
                on_toggle_archive: RedditMessage::ToggleArchiveThread(tab_id),
                on_archive_full: RedditMessage::ArchiveThreadFullMedia(tab_id),
            });
        }
        RedditRoute::User {
            tab, sort, time, ..
        } => {
            for t in RedditUserTab::ALL {
                tb = tb.push_left_toggle(
                    None,
                    t.label(),
                    *tab == t,
                    None,
                    RedditMessage::SelectUserTab { tab_id, tab: t },
                );
            }
            if *sort == RedditListingSort::Top {
                let cur_t = time.unwrap_or_default();
                for tr in RedditTimeRange::ALL {
                    tb = tb.push_left_toggle(
                        None,
                        tr.label(),
                        cur_t == tr,
                        None,
                        RedditMessage::SelectTimeRange { tab_id, time: tr },
                    );
                }
            }
        }
        RedditRoute::Search { sort, time, .. } => {
            for s in [
                RedditSearchSort::Relevance,
                RedditSearchSort::Top,
                RedditSearchSort::New,
            ] {
                tb = tb.push_left_toggle(
                    None,
                    s.label(),
                    *sort == s,
                    None,
                    RedditMessage::SelectSearchSort { tab_id, sort: s },
                );
            }
            let cur_t = time.unwrap_or_default();
            for tr in RedditTimeRange::ALL {
                tb = tb.push_left_toggle(
                    None,
                    tr.label(),
                    cur_t == tr,
                    None,
                    RedditMessage::SelectTimeRange { tab_id, time: tr },
                );
            }
        }
    }

    if route.supports_catalog_view() {
        let is_cat = sess.effective_listing_view_mode(&core.settings) == ListingViewMode::Catalog;
        tb = tb
            .push_right_toggle(
                Some(IconId::WindowRestore),
                "Catalog",
                is_cat,
                None,
                RedditMessage::ToggleListingViewMode(tab_id),
            )
            .push_right_toggle(
                Some(IconId::Image),
                "Media Only",
                sess.media_only,
                None,
                RedditMessage::ToggleMediaOnly(tab_id),
            );
    }

    tb = tb.push_right_filter(
        Some(tab_id),
        "Filter",
        sess.filter_query.clone(),
        move |q| RedditMessage::SetFilterQuery { tab_id, query: q },
    );

    let state_hash = compute_reddit_state_hash(core, route, sess, timestamp_mode);
    let mut focus_item_key: Option<u64> = None;

    let body = if let Some((op_card, comment_roots)) =
        sess.project_thread_tree(&core.settings, timestamp_mode)
    {
        let mut roots: Vec<NestedCardNode<StreamCardSpec<RedditMessage>>> =
            Vec::with_capacity(1 + comment_roots.len());
        let op_matched = search_highlight_on && sess.search_matches.binary_search(&0).is_ok();
        let op_key = sess
            .thread
            .as_ref()
            .map(|t| format!("sub:{}", t.submission.id))
            .unwrap_or_else(|| "sub:0".to_string());
        let op_spec = reddit_card_to_stream_card(
            tab_id,
            0,
            0,
            &op_key,
            0,
            &op_card,
            sess,
            op_matched,
            false,
        );
        if op_spec.is_focused {
            focus_item_key = Some(0);
        }
        roots.push(NestedCardNode {
            card_idx: 0,
            item_key: 0,
            raw_depth: 0,
            spec: op_spec,
            children: Vec::new(),
        });
        for node in &comment_roots {
            let converted = convert_nested_node(tab_id, node, sess, search_highlight_on, false);
            if focus_item_key.is_none() {
                focus_item_key = find_focused_key(&converted);
            }
            roots.push(converted);
        }
        StreamPageBody::Stream {
            roots,
            max_visual_depth: 6,
            load_more: None,
            empty_message: "No comments loaded yet.".to_string(),
        }
    } else if route.supports_catalog_view()
        && sess.effective_listing_view_mode(&core.settings) == ListingViewMode::Catalog
    {
        let match_set: std::collections::HashSet<usize> = if search_highlight_on {
            sess.search_matches.iter().copied().collect()
        } else {
            std::collections::HashSet::new()
        };
        let projected = sess.project_catalog_tiles(&core.settings, timestamp_mode, &match_set);
        let tile_count = projected.len();
        let tiles: Vec<StreamCatalogTileItem<RedditMessage>> = projected
            .into_iter()
            .map(|(sub_route, tile_spec)| StreamCatalogTileItem {
                spec: tile_spec,
                on_click: RedditMessage::OpenSubmissionThread {
                    tab_id,
                    route: sub_route.clone(),
                    background: cmd_held,
                },
                on_middle_click: Some(RedditMessage::OpenSubmissionThread {
                    tab_id,
                    route: sub_route,
                    background: true,
                }),
            })
            .collect();
        let load_more = sess
            .listing
            .as_ref()
            .is_some_and(|p| p.after.is_some())
            .then(|| StreamLoadMoreSpec {
                label: if sess.loading_more {
                    "Loading more…".to_string()
                } else {
                    "Load more".to_string()
                },
                is_loading: sess.loading_more,
                is_focused: sess.stream.focused_idx == tile_count,
                on_click: RedditMessage::LoadMoreListing(tab_id),
            });
        StreamPageBody::Catalog {
            tiles,
            load_more,
            empty_message: "No Reddit posts loaded yet. Click Refresh to fetch.".to_string(),
        }
    } else {
        let cards = sess.project_cards(&core.settings, timestamp_mode);
        let mut roots: Vec<NestedCardNode<StreamCardSpec<RedditMessage>>> =
            Vec::with_capacity(cards.len());
        for (idx, (card_key, spec)) in cards.iter().enumerate() {
            let is_matched = search_highlight_on && sess.search_matches.binary_search(&idx).is_ok();
            let item_key = idx as u64;
            let converted = reddit_card_to_stream_card(
                tab_id,
                idx,
                item_key,
                card_key,
                spec.nesting_depth,
                spec,
                sess,
                is_matched,
                false,
            );
            if converted.is_focused {
                focus_item_key = Some(item_key);
            }
            roots.push(NestedCardNode {
                card_idx: idx,
                item_key,
                raw_depth: spec.nesting_depth,
                spec: converted,
                children: Vec::new(),
            });
        }
        let load_more = sess
            .listing
            .as_ref()
            .is_some_and(|p| p.after.is_some())
            .then(|| StreamLoadMoreSpec {
                label: if sess.loading_more {
                    "Loading more…".to_string()
                } else {
                    "Load more".to_string()
                },
                is_loading: sess.loading_more,
                is_focused: false,
                on_click: RedditMessage::LoadMoreListing(tab_id),
            });
        StreamPageBody::Stream {
            roots,
            max_visual_depth: 6,
            load_more,
            empty_message: "No Reddit items loaded yet. Click Refresh to fetch.".to_string(),
        }
    };

    StreamPageSpec {
        plugin_prefix: "reddit",
        toolbar: tb,
        auth_recovery: sess.auth_recovery.clone(),
        error: sess.error_message.clone(),
        is_loading: sess.loading,
        loading_message: "Loading Reddit…".to_string(),
        state_hash,
        focus_item_key,
        body,
    }
}

fn find_focused_key<M>(node: &NestedCardNode<StreamCardSpec<M>>) -> Option<u64> {
    if node.spec.is_focused {
        return Some(node.item_key);
    }
    for c in &node.children {
        if let Some(k) = find_focused_key(c) {
            return Some(k);
        }
    }
    None
}

/// Converts a slice of `(card_key, RedditCardSpec)` captured for a screenshot into
/// [`StreamCardSpec<RedditMessage>`] ready for `StandardPluginView`'s offscreen screenshot helper.
pub fn project_reddit_screenshot_cards(
    tab_id: TabId,
    captured_cards: &[(String, RedditCardSpec)],
    sess: &RedditTabSession,
) -> Vec<StreamCardSpec<RedditMessage>> {
    captured_cards
        .iter()
        .enumerate()
        .map(|(idx, (card_key, spec))| {
            let item_key = reddit_card_stream_key(card_key);
            reddit_card_to_stream_card(
                tab_id,
                idx,
                item_key,
                card_key,
                spec.nesting_depth,
                spec,
                sess,
                false,
                true,
            )
        })
        .collect()
}
