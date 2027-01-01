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
        .map(|sp| {
            let hover_preview_key = match sp.link.as_ref() {
                Some(RedditLinkTarget::JumpToComment(cid)) => Some(if cid.is_empty() {
                    "reddit:op".to_string()
                } else {
                    format!("reddit:{cid}")
                }),
                _ => None,
            };
            RichTextSpan {
                text: sp.text.clone(),
                style: sp.style,
                bold: sp.bold,
                underline: sp.underline,
                highlight: sp.highlight,
                is_parent_ref: sp.is_parent_ref,
                link: sp.link.as_ref().map(|target| RedditMessage::OpenLink {
                    tab_id,
                    target: target.clone(),
                }),
                hover_preview_key,
            }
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
                ..Default::default()
            },
            RedditHeaderItem::Text { text, tone, bold } => StreamChipSpec {
                text: text.clone(),
                tone: map_tone(*tone),
                bold: *bold,
                ..Default::default()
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
                    ..Default::default()
                }
            })
            .collect();
        StreamMediaGridSpec {
            tiles,
            expansion_mode: grid.expansion_mode,
            sensitive_blurred: grid.sensitive_blurred,
            max_expanded_height: 520.0,
            ..Default::default()
        }
    });

    let quoted_card = spec.embedded_quote.as_ref().map(|q| {
        Box::new(StreamQuotedCardSpec {
            author_label: q.author_label.clone(),
            timestamp_label: q.timestamp_label.clone(),
            body_spans: map_spans(tab_id, &q.body_spans),
            meta_label: q.meta_label.clone(),
            media_tiles: Vec::new(),
            on_click: None,
        })
    });

    let footer_pills: Vec<StreamFooterPillSpec<RedditMessage>> = if for_screenshot {
        Vec::new()
    } else {
        spec.footer_pills
            .iter()
            .enumerate()
            .map(|(pill_idx, pill)| {
                let hint_id = match pill.action {
                    Some(RedditLinkTarget::ExternalVideo(_) | RedditLinkTarget::ExternalUrl(_)) => {
                        Some(format!("reddit:pill:{item_key}:{pill_idx}"))
                    }
                    _ => None,
                };
                StreamFooterPillSpec {
                    label: pill.label.clone(),
                    tone: map_tone(pill.tone),
                    on_click: pill.action.as_ref().map(|target| RedditMessage::OpenLink {
                        tab_id,
                        target: target.clone(),
                    }),
                    hint_id,
                    ..Default::default()
                }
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
        header_chips,
        body_spans,
        media_grid,
        quoted_card,
        footer_pills,
        raw_depth,
        is_focused: spec.is_focused && !for_screenshot,
        is_selected: spec.is_selected && !for_screenshot,
        is_matched: is_matched && !for_screenshot,
        is_op: card_key.starts_with("sub:") && raw_depth == 0,
        is_sticky,
        is_filtered_stub: spec.is_stub,
        filtered_stub_label: spec
            .is_stub
            .then(|| "Filtered item — click to reveal".to_string()),
        on_reveal_stub,
        width_mode: spec.width_mode,
        max_width_px: spec.max_width_px.max(0.0).round() as u32,
        hover_target_key: if card_key.starts_with("sub:") && raw_depth == 0 {
            Some("reddit:op".to_string())
        } else if let Some(id) = card_key.strip_prefix("c:") {
            Some(format!("reddit:{id}"))
        } else if let Some(rest) = card_key.strip_prefix("flat_inline:") {
            rest.rsplit('/')
                .next()
                .filter(|id| !id.is_empty())
                .map(|id| format!("reddit:{id}"))
        } else {
            None
        },
        ..Default::default()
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

    let has_active_filter = !sess.filter_query.trim().is_empty()
        || sess.media_only
        || sess.stream.is_selected_only();
    let has_loaded_data = sess.thread.is_some()
        || sess
            .listing
            .as_ref()
            .is_some_and(|l| !l.submissions.is_empty());
    let filtered_empty = has_loaded_data && has_active_filter;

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
            empty_message: if filtered_empty {
                "No Reddit items match the active filters.".to_string()
            } else {
                "No comments loaded yet.".to_string()
            },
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
            empty_message: if filtered_empty {
                "No Reddit items match the active filters.".to_string()
            } else {
                "No Reddit posts loaded yet. Click Refresh to fetch.".to_string()
            },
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
            empty_message: if filtered_empty {
                "No Reddit items match the active filters.".to_string()
            } else {
                "No Reddit items loaded yet. Click Refresh to fetch.".to_string()
            },
        }
    };

    let mut body = body;
    if let StreamPageBody::Stream { ref mut roots, .. } = body {
        core.link_embeds.apply_to_nested_nodes(
            "reddit",
            tab_id,
            is_private,
            roots,
            &|action| RedditMessage::LinkEmbedAction { tab_id, action },
        );
    }
    let op_id_key = reddit_op_hover_key(sess);
    let parent_aliases: Vec<(&str, &str)> = op_id_key
        .as_deref()
        .map(|k| vec![(k, "reddit:op")])
        .unwrap_or_default();
    body.mark_nested_parent_quote_references(&parent_aliases);
    let hover_previews = build_reddit_hover_previews(sess, &body, timestamp_mode);

    let state_hash = state_hash ^ core.link_embeds.state_hash_salt(tab_id, is_private);

    StreamPageSpec {
        plugin_prefix: "reddit",
        toolbar: tb,
        auth_recovery: sess.auth_recovery.clone(),
        error: sess.error_message.clone(),
        is_loading: sess.loading,
        loading_message: "Loading Reddit…".to_string(),
        empty_action: (!filtered_empty).then(|| scry_core::StreamEmptyActionSpec {
            label: "Refresh".to_string(),
            on_click: RedditMessage::RefreshTab(tab_id),
        }),
        state_hash,
        focus_item_key,
        body,
        hover_previews,
    }
}

fn build_reddit_hover_previews<M>(
    sess: &RedditTabSession,
    body: &StreamPageBody<M>,
    timestamp_mode: scry_core::TimestampDisplayMode,
) -> std::collections::HashMap<String, scry_core::QuoteHoverPreviewCard> {
    let Some(ref tree) = sess.thread else {
        return std::collections::HashMap::new();
    };
    let sub = &tree.submission;
    let op_id_key = format!("reddit:{}", sub.id);
    let aliases: Vec<(&str, &str)> = if sub.id.is_empty() {
        Vec::new()
    } else {
        vec![(op_id_key.as_str(), "reddit:op")]
    };
    body.derive_quote_hover_previews(&aliases, |key| {
        let cid = key.strip_prefix("reddit:")?;
        if key == "reddit:op" || (!sub.id.is_empty() && cid == sub.id) {
            let mut op_meta = vec![format!("{} pts", sub.score)];
            if sub.created_utc > 0 {
                let ts =
                    scry_plugin_sdk::format_post_timestamp(sub.created_utc, timestamp_mode, None);
                if !ts.is_empty() {
                    op_meta.push(ts);
                }
            }
            let op_body: Vec<RichTextSpan<()>> = if sub.selftext.trim().is_empty() {
                Vec::new()
            } else {
                scry_core::parse_markdown_spans::<(), _>(&sub.selftext, |_| None)
            };
            return Some(scry_core::QuoteHoverPreviewCard {
                author: format!("u/{}", sub.author),
                header_meta: op_meta,
                is_you: false,
                is_op: true,
                title: (!sub.title.is_empty()).then(|| sub.title.clone()),
                thumbnail_path: None,
                thumbnail_url: None,
                body_spans: op_body,
                status: scry_core::QuoteHoverPreviewStatus::Ready,
            });
        }
        fn find_comment<'a>(
            nodes: &'a [crate::model::RedditCommentNode],
            target_id: &str,
        ) -> Option<&'a crate::model::RedditComment> {
            for node in nodes {
                if let crate::model::RedditCommentNode::Comment { comment, replies } = node {
                    if comment.id == target_id {
                        return Some(comment);
                    }
                    if let Some(found) = find_comment(replies, target_id) {
                        return Some(found);
                    }
                }
            }
            None
        }
        if let Some(c) = find_comment(&tree.roots, cid) {
            let mut meta = vec![format!("{} pts", c.score)];
            if c.created_utc > 0 {
                let ts =
                    scry_plugin_sdk::format_post_timestamp(c.created_utc, timestamp_mode, None);
                if !ts.is_empty() {
                    meta.push(ts);
                }
            }
            let body_spans: Vec<RichTextSpan<()>> =
                scry_core::parse_markdown_spans::<(), _>(&c.body, |_| None);
            return Some(scry_core::QuoteHoverPreviewCard {
                author: format!("u/{}", c.author),
                header_meta: meta,
                is_you: false,
                is_op: c.is_submitter,
                title: None,
                thumbnail_path: None,
                thumbnail_url: None,
                body_spans,
                status: scry_core::QuoteHoverPreviewStatus::Ready,
            });
        }
        Some(scry_core::QuoteHoverPreviewCard::unavailable(format!(
            "Post #{cid} — not loaded"
        )))
    })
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

fn reddit_op_hover_key(sess: &RedditTabSession) -> Option<String> {
    sess.thread
        .as_ref()
        .filter(|t| !t.submission.id.is_empty())
        .map(|t| format!("reddit:{}", t.submission.id))
}

/// Converts a slice of `(card_key, RedditCardSpec)` captured for a screenshot into
/// [`StreamCardSpec<RedditMessage>`] ready for `StandardPluginView`'s offscreen screenshot helper.
pub fn project_reddit_screenshot_cards(
    tab_id: TabId,
    captured_cards: &[(String, RedditCardSpec)],
    sess: &RedditTabSession,
) -> Vec<StreamCardSpec<RedditMessage>> {
    let mut cards: Vec<StreamCardSpec<RedditMessage>> = captured_cards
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
        .collect();
    let op_id_key = reddit_op_hover_key(sess);
    let aliases: Vec<(&str, &str)> = op_id_key
        .as_deref()
        .map(|k| vec![(k, "reddit:op")])
        .unwrap_or_default();
    scry_core::mark_flat_nested_parent_quote_references(&mut cards, &aliases);
    cards
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_reddit_hover_previews_resolves_op_comment_and_unloaded() {
        let sub = crate::model::RedditSubmission {
            id: "t3_op".to_string(),
            fullname: "t3_op".to_string(),
            subreddit: "rust".to_string(),
            author: "op_user".to_string(),
            title: "Thread Title".to_string(),
            selftext: "OP **bold** body".to_string(),
            permalink: "/r/rust/comments/t3_op/thread".to_string(),
            url: String::new(),
            domain: "self.rust".to_string(),
            score: 42,
            num_comments: 1,
            created_utc: 0,
            flair_text: None,
            over_18: false,
            spoiler: false,
            stickied: false,
            locked: false,
            archived: false,
            media: crate::model::RedditMediaKind::SelfText,
            crosspost: None,
        };
        let c1 = crate::model::RedditComment {
            id: "c1".to_string(),
            fullname: "t1_c1".to_string(),
            parent_id: "t3_op".to_string(),
            author: "commenter".to_string(),
            body: "Parent reply text".to_string(),
            score: 5,
            created_utc: 0,
            depth: 0,
            is_submitter: false,
            stickied: false,
            distinguished: None,
            author_flair: None,
            permalink: "/r/rust/comments/t3_op/thread/c1".to_string(),
            inline_media: Vec::new(),
        };
        let sess = RedditTabSession {
            thread: Some(crate::model::RedditCommentTree {
                submission: sub,
                roots: vec![crate::model::RedditCommentNode::Comment {
                    comment: c1,
                    replies: Vec::new(),
                }],
            }),
            ..Default::default()
        };
        let dummy_card = StreamCardSpec::<()> {
            key: "reddit:c2".to_string(),
            item_key: 2,
            body_spans: vec![
                RichTextSpan::plain("↳ >>OP").with_hover_preview_key("reddit:op"),
                RichTextSpan::plain("↳ >>u/commenter").with_hover_preview_key("reddit:c1"),
                RichTextSpan::plain("↳ >>u/missing").with_hover_preview_key("reddit:missing99"),
            ],
            raw_depth: 1,
            width_mode: scry_core::CardWidthMode::Tight,
            max_width_px: 800,
            ..Default::default()
        };
        let body = StreamPageBody::Stream {
            roots: vec![NestedCardNode {
                card_idx: 0,
                item_key: 2,
                raw_depth: 1,
                spec: dummy_card,
                children: Vec::new(),
            }],
            max_visual_depth: 4,
            load_more: None,
            empty_message: String::new(),
        };
        let map =
            build_reddit_hover_previews(&sess, &body, scry_core::TimestampDisplayMode::SystemTime);
        assert_eq!(map["reddit:op"].author, "u/op_user");
        assert!(map["reddit:op"].is_op);
        assert_eq!(map["reddit:c1"].author, "u/commenter");
        assert!(matches!(
            map["reddit:missing99"].status,
            scry_core::QuoteHoverPreviewStatus::Unavailable(_)
        ));
    }

    #[test]
    fn reddit_op_crosspost_link_is_collected_in_hint_mode() {
        use crate::model::submission::RedditCrosspost;
        use crate::{RedditCommentTree, RedditMediaKind, RedditSubmission};

        let core = RedditCore::new();
        let route = RedditRoute::Thread {
            subreddit: "rust".to_string(),
            submission_id: "xpost_op".to_string(),
            slug: None,
            comment_id: None,
            sort: None,
        };
        let mut sess = RedditTabSession::new(route.clone());
        sess.thread = Some(RedditCommentTree {
            submission: RedditSubmission {
                id: "xpost_op".to_string(),
                fullname: "t3_xpost_op".to_string(),
                subreddit: "rust".to_string(),
                author: "op_user".to_string(),
                title: "Check out this crosspost".to_string(),
                selftext: String::new(),
                permalink: "/r/rust/comments/xpost_op/".to_string(),
                url: "https://www.reddit.com/r/programming/comments/orig99/".to_string(),
                domain: "reddit.com".to_string(),
                score: 42,
                num_comments: 3,
                created_utc: 1_750_000_000,
                flair_text: None,
                over_18: false,
                spoiler: false,
                stickied: false,
                locked: false,
                archived: false,
                media: RedditMediaKind::Video {
                    fallback_url: "https://v.redd.it/xpost_vid/DASH_720.mp4".to_string(),
                    dash_url: None,
                    hls_url: None,
                    poster_url: None,
                    duration_secs: Some(12),
                    width: Some(1280),
                    height: Some(720),
                },
                crosspost: Some(RedditCrosspost {
                    id: "orig99".to_string(),
                    subreddit: "programming".to_string(),
                    author: "orig_author".to_string(),
                    title: "Original Programming Thread".to_string(),
                    permalink: "/r/programming/comments/orig99/".to_string(),
                    score: 900,
                    num_comments: 120,
                    created_utc: 1_749_999_000,
                }),
            },
            roots: Vec::new(),
        });

        let page = project_reddit_page_spec(
            &core,
            1,
            &route,
            &sess,
            false,
            false,
            false,
            scry_core::TimestampDisplayMode::Relative,
        );
        let op_item_key = match &page.body {
            StreamPageBody::Stream { roots, .. } => roots.first().expect("op card").item_key,
            _ => panic!("expected stream body"),
        };
        let hints = page.collect_visible_hints(
            &sess.stream,
            "reddit",
            1,
            1200.0,
            800.0,
            |msg, hint_id, _| match msg {
                RedditMessage::OpenLink {
                    target:
                        RedditLinkTarget::ExternalUrl(u) | RedditLinkTarget::ExternalVideo(u),
                    ..
                } => Some(scry_core::HintCandidate::open_url(hint_id, u.clone())),
                RedditMessage::OpenLink {
                    target: RedditLinkTarget::Route(r),
                    ..
                } => Some(scry_core::HintCandidate::open_url(
                    hint_id,
                    r.canonical_url(),
                )),
                _ => None,
            },
        );
        let expected_crosspost_id =
            scry_core::stream_quoted_span_hint_id("reddit", op_item_key, 0);
        assert!(
            hints.iter().any(|h| h.id == expected_crosspost_id
                && matches!(
                    &h.action,
                    scry_core::HintTargetAction::OpenUrl { url }
                        if url.contains("/r/programming/comments/orig99")
                )),
            "OP crosspost link must be picked up in HintMode with canonical ID {expected_crosspost_id}; got hints: {hints:?}"
        );
        assert!(
            hints.iter().any(|h| h.id.starts_with(&format!("reddit:pill:{op_item_key}:"))
                && matches!(
                    &h.action,
                    scry_core::HintTargetAction::OpenUrl { url }
                        if url == "https://v.redd.it/xpost_vid/DASHPlaylist.mpd"
                )),
            "ExternalVideo footer pill must be picked up in HintMode; got hints: {hints:?}"
        );
    }

    #[test]
    fn reddit_empty_action_offers_refresh_when_unloaded_and_suppresses_when_filtered_empty() {
        let core = RedditCore::new();
        let tab_id: TabId = 7;
        let route = RedditRoute::Subreddit {
            subreddit: "rust".to_string(),
            sort: RedditListingSort::Hot,
            time: None,
        };
        let mut sess = RedditTabSession::new(route.clone());

        let page_unloaded = project_reddit_page_spec(
            &core,
            tab_id,
            &route,
            &sess,
            false,
            false,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        let act = page_unloaded.empty_action.expect("unloaded offers Refresh");
        assert_eq!(act.label, "Refresh");

        let post = crate::model::RedditSubmission {
            id: "p1".to_string(),
            fullname: "t3_p1".to_string(),
            subreddit: "rust".to_string(),
            author: "alice".to_string(),
            title: "Rust async".to_string(),
            selftext: String::new(),
            permalink: "/r/rust/comments/p1/rust_async/".to_string(),
            url: "https://www.reddit.com/r/rust/comments/p1/rust_async/".to_string(),
            domain: "self.rust".to_string(),
            score: 1,
            num_comments: 0,
            created_utc: 0,
            flair_text: None,
            over_18: false,
            spoiler: false,
            stickied: false,
            locked: false,
            archived: false,
            media: crate::model::RedditMediaKind::SelfText,
            crosspost: None,
        };
        sess.listing = Some(crate::model::RedditListingPage {
            submissions: vec![post],
            after: None,
            before: None,
        });
        sess.filter_query = "zzz_no_match".to_string();

        let page_filtered = project_reddit_page_spec(
            &core,
            tab_id,
            &route,
            &sess,
            false,
            false,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        assert!(page_filtered.empty_action.is_none());
    }

    #[test]
    fn reddit_projects_interleaved_link_embeds_and_honors_mode_and_privacy() {
        let mut core = RedditCore::new();
        let tab_id: TabId = 20;
        let route = RedditRoute::Thread {
            subreddit: "rust".to_string(),
            submission_id: "abc123".to_string(),
            slug: Some("embeds".to_string()),
            comment_id: None,
            sort: Some(crate::model::RedditCommentSort::Best),
        };
        let sub = crate::model::RedditSubmission {
            id: "abc123".to_string(),
            fullname: "t3_abc123".to_string(),
            subreddit: "rust".to_string(),
            title: "Rust Talk".to_string(),
            author: "ferris".to_string(),
            selftext: "Talk: https://youtu.be/dQw4w9WgXcQ?t=42s".to_string(),
            url: "https://www.reddit.com/r/rust/comments/abc123/embeds/".to_string(),
            permalink: "/r/rust/comments/abc123/embeds/".to_string(),
            domain: "self.rust".to_string(),
            score: 100,
            num_comments: 1,
            created_utc: 0,
            flair_text: None,
            over_18: false,
            spoiler: false,
            stickied: false,
            locked: false,
            archived: false,
            media: crate::model::RedditMediaKind::SelfText,
            crosspost: None,
        };
        let sess = RedditTabSession {
            route: route.clone(),
            thread: Some(crate::model::RedditCommentTree {
                submission: sub,
                roots: Vec::new(),
            }),
            ..Default::default()
        };

        let page = project_reddit_page_spec(
            &core,
            tab_id,
            &route,
            &sess,
            false,
            false,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        let StreamPageBody::Stream { roots, .. } = &page.body else {
            panic!("expected Stream body");
        };
        let embed_count = roots[0]
            .spec
            .body_blocks
            .iter()
            .filter(|b| matches!(b, scry_core::BodyBlock::LinkEmbed(_)))
            .count();
        assert_eq!(embed_count, 1);

        core.link_embeds.set_mode(scry_core::LinkEmbedMode::Off);
        let page_off = project_reddit_page_spec(
            &core,
            tab_id,
            &route,
            &sess,
            false,
            false,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        let StreamPageBody::Stream { roots: roots_off, .. } = &page_off.body else {
            panic!("expected Stream body");
        };
        assert!(roots_off[0].spec.body_blocks.is_empty());

        core.link_embeds.set_mode(scry_core::LinkEmbedMode::AutoLoad);
        assert!(
            core.schedule_autoload_link_embeds_for_tab(tab_id, true, &sess)
                .is_empty()
        );
        assert!(
            !core
                .schedule_autoload_link_embeds_for_tab(tab_id, false, &sess)
                .is_empty()
        );
    }
}
