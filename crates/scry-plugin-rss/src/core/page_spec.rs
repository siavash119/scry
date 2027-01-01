//! Toolkit-free [`StreamPageSpec<RssMessage>`] projection for `RssPlugin`.
//!
//! Projects RSS `Subscriptions`, `Feed`, and `Article` tabs into a single declarative
//! [`StreamPageSpec<RssMessage>`] rendered identically by `StandardIcedView` and
//! `StandardEguiView`.

use std::hash::{Hash, Hasher};

use scry_core::{
    CardWidthMode, IconId, NestedCardNode, RefreshWave, RichTextSpan,
    StreamCardSpec, StreamChipSpec, StreamFooterPillSpec, StreamMediaGridSpec,
    StreamMediaTileSpec, StreamPageBody, StreamPageSpec, StreamTone, TabId, TimestampDisplayMode,
    ToolbarItem, ToolbarSpec,
};

use crate::core::card_spec::build_rss_entry_card_model;
use crate::core::{RssCore, RssMessage, RssTabSession, rss_media_tile_kind};
use crate::model::{RssEntry, RssRoute};

/// Projects a single [`RssEntry`] into a toolkit-free [`StreamCardSpec<RssMessage>`] shared by
/// both live streams and offscreen screenshots.
#[allow(clippy::too_many_arguments)]
pub fn project_rss_entry_card_spec(
    tab_id: TabId,
    vis_idx: usize,
    entry: &RssEntry,
    sess: &RssTabSession,
    width_mode: CardWidthMode,
    max_width_px: u32,
    timestamp_mode: TimestampDisplayMode,
    is_focused: bool,
    is_matched: bool,
    full_article: bool,
    for_screenshot: bool,
) -> StreamCardSpec<RssMessage> {
    let model = build_rss_entry_card_model(entry, 1.0, timestamp_mode, full_article);

    let mut header_chips: Vec<StreamChipSpec<RssMessage>> = Vec::with_capacity(3);
    header_chips.push(StreamChipSpec {
        text: model.read_badge_label.to_string(),
        tone: if model.is_unread_accent {
            StreamTone::Accent
        } else {
            StreamTone::Muted
        },
        bold: model.is_unread_accent,
        on_click: (!for_screenshot).then(|| RssMessage::ToggleEntryRead {
            tab_id,
            feed_url: entry.feed_url.clone(),
            entry_id: entry.entry_id.clone(),
        }),
        ..Default::default()
    });
    if let Some(author) = model.author {
        header_chips.push(StreamChipSpec {
            text: author,
            tone: StreamTone::Secondary,
            ..Default::default()
        });
    }
    if let Some(ts) = model.timestamp_label {
        header_chips.push(StreamChipSpec {
            text: ts,
            tone: StreamTone::Muted,
            ..Default::default()
        });
    }

    let body_spans = if !model.body_text.trim().is_empty() {
        vec![RichTextSpan::plain(model.body_text)]
    } else {
        Vec::new()
    };

    let media_grid = entry
        .media_url
        .as_ref()
        .and_then(|media_url| sess.media_key_for_url(media_url).map(|mk| (media_url, mk)))
        .map(|(media_url, mk)| {
            let exp = sess.stream.media_expansion_mode(entry.key, None);
            let kind = rss_media_tile_kind(media_url);
            StreamMediaGridSpec {
                tiles: vec![StreamMediaTileSpec {
                    thumbnail: Some(mk.clone()),
                    full_media: Some(mk),
                    kind,
                    on_press: (!for_screenshot).then_some(RssMessage::ToggleMediaExpand {
                        tab_id,
                        entry_key: entry.key,
                    }),
                    on_toggle_zoom: (!for_screenshot).then_some(RssMessage::ToggleMediaZoom {
                        tab_id,
                        entry_key: entry.key,
                    }),
                    ..Default::default()
                }],
                expansion_mode: exp,
                max_expanded_height: 380.0,
                ..Default::default()
            }
        });

    let mut footer_pills: Vec<StreamFooterPillSpec<RssMessage>> = Vec::new();
    if !for_screenshot {
        if !full_article {
            footer_pills.push(StreamFooterPillSpec {
                label: "Read Article".to_string(),
                tone: StreamTone::Primary,
                on_click: Some(RssMessage::OpenArticle {
                    tab_id,
                    feed_url: entry.feed_url.clone(),
                    entry_id: entry.entry_id.clone(),
                }),
                hint_id: Some(format!("rss:read:{}", entry.key)),
                ..Default::default()
            });
        } else {
            footer_pills.push(StreamFooterPillSpec {
                label: "Back to Feed".to_string(),
                tone: StreamTone::Primary,
                on_click: Some(RssMessage::OpenFeed {
                    tab_id,
                    url: entry.feed_url.clone(),
                }),
                ..Default::default()
            });
        }
        if let Some(ref link) = entry.link
            && !link.trim().is_empty()
        {
            footer_pills.push(StreamFooterPillSpec {
                label: if full_article {
                    "Open in Browser".to_string()
                } else {
                    "Open Link".to_string()
                },
                tone: StreamTone::Accent,
                on_click: Some(RssMessage::OpenExternalUrl {
                    tab_id,
                    url: link.clone(),
                }),
                hint_id: Some(format!("rss:link:{}", entry.key)),
                ..Default::default()
            });
        }
        footer_pills.push(StreamFooterPillSpec {
            label: if entry.is_read {
                "Mark Unread".to_string()
            } else {
                "Mark Read".to_string()
            },
            tone: StreamTone::Secondary,
            on_click: Some(RssMessage::ToggleEntryRead {
                tab_id,
                feed_url: entry.feed_url.clone(),
                entry_id: entry.entry_id.clone(),
            }),
            ..Default::default()
        });
    }

    let is_selected = !for_screenshot && !full_article && sess.stream.is_card_selected(entry.key);
    let effective_mode = if full_article {
        CardWidthMode::Expand
    } else {
        width_mode
    };

    StreamCardSpec {
        key: format!("rss:{}", entry.key),
        item_key: entry.key,
        title: Some((entry.title.clone(), None)),
        header_chips,
        body_spans,
        media_grid,
        footer_pills,
        is_focused: is_focused && !full_article,
        is_selected,
        is_matched: is_matched && !full_article,
        dimmed: model.is_dimmed,
        on_click: (!for_screenshot && !full_article).then_some(RssMessage::FocusEntry {
            tab_id,
            index: vis_idx,
        }),
        width_mode: effective_mode,
        max_width_px,
        ..Default::default()
    }
}

/// Computes the deterministic layout invalidation hash for an RSS tab session.
pub fn compute_rss_state_hash(
    route: &RssRoute,
    sess: &RssTabSession,
    timestamp_mode: TimestampDisplayMode,
) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    route.hash(&mut h);
    sess.unread_only.hash(&mut h);
    sess.filter_query.hash(&mut h);
    sess.entries.len().hash(&mut h);
    sess.subscriptions.len().hash(&mut h);
    let read_mask: u64 = sess
        .entries
        .iter()
        .fold(0u64, |acc, e| acc.rotate_left(1) ^ u64::from(e.is_read) ^ e.key);
    read_mask.hash(&mut h);
    sess.stream.layout_geometry_hash().hash(&mut h);
    timestamp_mode.hash(&mut h);
    h.finish()
}

/// Projects an RSS tab into a complete toolkit-free [`StreamPageSpec<RssMessage>`].
#[allow(clippy::too_many_arguments)]
pub fn project_rss_page_spec(
    core: &RssCore,
    tab_id: TabId,
    route: &RssRoute,
    sess: &RssTabSession,
    is_private: bool,
    search_highlight_on: bool,
    timestamp_mode: TimestampDisplayMode,
) -> StreamPageSpec<RssMessage> {
    let title = sess
        .feed
        .as_ref()
        .map(|f| f.title.clone())
        .unwrap_or_else(|| route.default_title());
    let unread_count = sess.entries.iter().filter(|e| !e.is_read).count();

    let mut tb = ToolbarSpec::new()
        .title(title)
        .push_pill(format!("{} entries", sess.entries.len()));
    if unread_count > 0 {
        tb = tb.push_pill(format!("{unread_count} unread"));
    }
    if let Some(refreshed) = sess.formatted_refreshed_pill(timestamp_mode) {
        tb = tb.push_pill(refreshed);
    }
    tb = tb.push_refresh(
        RefreshWave::from_active(sess.loading),
        RssMessage::RefreshTab(tab_id),
    );

    match route {
        RssRoute::Subscriptions => {
            tb = tb
                .push_left_toggle(
                    None,
                    "Unread Only",
                    sess.unread_only,
                    None,
                    RssMessage::ToggleUnreadOnly(tab_id),
                )
                .push_left_button(None, "Mark All Read", RssMessage::MarkFeedAllRead(tab_id));
            if sess.stream.selected_count() > 0 || sess.stream.is_selected_only() {
                let sel_n = sess.stream.selected_count();
                tb = tb
                    .push_left_toggle(
                        Some(IconId::Check),
                        format!("Selected ({sel_n})"),
                        sess.stream.is_selected_only(),
                        None,
                        RssMessage::ToggleSelectedOnly(tab_id),
                    )
                    .push_left_button(
                        Some(IconId::Xmark),
                        "Clear",
                        RssMessage::ClearEntrySelection(tab_id),
                    );
            }
            if !is_private {
                tb = tb
                    .push_right_button(None, "Import OPML", RssMessage::RequestImportOpmlDialog)
                    .push_right_button(None, "Export OPML", RssMessage::RequestExportOpmlDialog);
            }
        }
        RssRoute::Feed { .. } => {
            tb = tb
                .push_left_toggle(
                    None,
                    "Unread Only",
                    sess.unread_only,
                    None,
                    RssMessage::ToggleUnreadOnly(tab_id),
                )
                .push_left_button(None, "Mark All Read", RssMessage::MarkFeedAllRead(tab_id));
            if sess.stream.selected_count() > 0 || sess.stream.is_selected_only() {
                let sel_n = sess.stream.selected_count();
                tb = tb
                    .push_left_toggle(
                        Some(IconId::Check),
                        format!("Selected ({sel_n})"),
                        sess.stream.is_selected_only(),
                        None,
                        RssMessage::ToggleSelectedOnly(tab_id),
                    )
                    .push_left_button(
                        Some(IconId::Xmark),
                        "Clear",
                        RssMessage::ClearEntrySelection(tab_id),
                    );
            }
            if !is_private && sess.feed.is_some() {
                tb = tb.push_left_button(
                    None,
                    "Subscribe",
                    RssMessage::SubscribeCurrentFeed(tab_id),
                );
            }
            tb = tb.push_right(ToolbarItem::ArchiveControls {
                state: sess.archive_state,
                is_private,
                has_missing_media: sess.has_missing_archive_media(),
                on_toggle_archive: RssMessage::ToggleArchiveFeed(tab_id),
                on_archive_full: RssMessage::ArchiveFeedFullMedia(tab_id),
            });
        }
        RssRoute::Article { feed_url, .. } => {
            tb = tb.push_left_button(
                None,
                "Back to Feed",
                RssMessage::OpenFeed {
                    tab_id,
                    url: feed_url.clone(),
                },
            );
            if let Some(link) = sess.entries.first().and_then(|e| e.link.clone()) {
                tb = tb.push_left_button(
                    None,
                    "Open in Browser",
                    RssMessage::OpenExternalUrl { tab_id, url: link },
                );
            }
        }
    }

    if !matches!(route, RssRoute::Article { .. }) {
        tb = tb.push_right_filter(
            Some(tab_id),
            "Filter entries...",
            sess.filter_query.clone(),
            move |q| RssMessage::SetFilterQuery { tab_id, query: q },
        );
    }

    let layout = core.settings.effective_card_layout(core.global_card_layout);
    let width_mode = layout.card_width_mode;
    let max_width_px = layout.max_card_width;

    let mut roots: Vec<NestedCardNode<StreamCardSpec<RssMessage>>> = Vec::new();
    let mut focus_item_key: Option<u64> = None;

    if matches!(route, RssRoute::Subscriptions) && !sess.subscriptions.is_empty() {
        let mut sub_pills: Vec<StreamFooterPillSpec<RssMessage>> = Vec::new();
        for sub in &sess.subscriptions {
            let label = if sub.title.trim().is_empty() {
                sub.feed_url.clone()
            } else {
                sub.title.clone()
            };
            sub_pills.push(StreamFooterPillSpec {
                label,
                tone: StreamTone::Accent,
                on_click: Some(RssMessage::OpenFeed {
                    tab_id,
                    url: sub.feed_url.clone(),
                }),
                ..Default::default()
            });
            if !is_private {
                sub_pills.push(StreamFooterPillSpec {
                    label: "×".to_string(),
                    tone: StreamTone::Muted,
                    on_click: Some(RssMessage::UnsubscribeFeed {
                        tab_id,
                        feed_url: sub.feed_url.clone(),
                    }),
                    ..Default::default()
                });
            }
        }
        let subs_card = StreamCardSpec {
            key: "rss:subscriptions_strip".to_string(),
            item_key: u64::MAX - 10,
            header_chips: vec![StreamChipSpec {
                text: format!("Subscriptions ({})", sess.subscriptions.len()),
                tone: StreamTone::Secondary,
                bold: true,
                ..Default::default()
            }],
            footer_pills: sub_pills,
            is_category_header: true,
            width_mode: CardWidthMode::Expand,
            max_width_px,
            ..Default::default()
        };
        roots.push(NestedCardNode {
            card_idx: 0,
            item_key: subs_card.item_key,
            raw_depth: 0,
            spec: subs_card,
            children: Vec::new(),
        });
    }

    let has_active_filter = !matches!(route, RssRoute::Article { .. })
        && (sess.unread_only
            || !sess.filter_query.trim().is_empty()
            || sess.stream.is_selected_only());
    let filtered_empty = !sess.entries.is_empty() && has_active_filter;

    let empty_message = if matches!(route, RssRoute::Article { .. }) {
        if let Some(entry) = sess.entries.first() {
            let card = project_rss_entry_card_spec(
                tab_id,
                0,
                entry,
                sess,
                CardWidthMode::Expand,
                max_width_px,
                timestamp_mode,
                false,
                false,
                true,
                false,
            );
            focus_item_key = Some(card.item_key);
            roots.push(NestedCardNode {
                card_idx: roots.len(),
                item_key: card.item_key,
                raw_depth: 0,
                spec: card,
                children: Vec::new(),
            });
        }
        "Article not loaded yet. Click Refresh to fetch.".to_string()
    } else {
        let visible_indices = sess.visible_entry_indices();
        let focused_vis = (!visible_indices.is_empty())
            .then(|| sess.stream.focused_idx.min(visible_indices.len() - 1));
        for (vis_idx, &entry_idx) in visible_indices.iter().enumerate() {
            if let Some(entry) = sess.entries.get(entry_idx) {
                let is_focused = focused_vis == Some(vis_idx);
                if is_focused {
                    focus_item_key = Some(entry.key);
                }
                let is_matched =
                    search_highlight_on && sess.search_matches.binary_search(&vis_idx).is_ok();
                let card = project_rss_entry_card_spec(
                    tab_id,
                    vis_idx,
                    entry,
                    sess,
                    width_mode,
                    max_width_px,
                    timestamp_mode,
                    is_focused,
                    is_matched,
                    false,
                    false,
                );
                roots.push(NestedCardNode {
                    card_idx: roots.len(),
                    item_key: card.item_key,
                    raw_depth: 0,
                    spec: card,
                    children: Vec::new(),
                });
            }
        }
        // When on `Subscriptions` with existing subscriptions, `subs_card` occupies `roots[0]`
        // so `roots.is_empty()` is false even if 0 entries are visible. Append an explicit
        // empty-entries notice card below the subscriptions strip so users still see feedback
        // and an inline Refresh action (when not filtered-empty).
        if matches!(route, RssRoute::Subscriptions)
            && !sess.subscriptions.is_empty()
            && visible_indices.is_empty()
            && !sess.loading
            && sess.error_message.is_none()
        {
            let notice_text = if filtered_empty {
                "No RSS entries match the active filters."
            } else {
                "No RSS entries to display."
            };
            let footer_pills = if filtered_empty {
                Vec::new()
            } else {
                vec![StreamFooterPillSpec {
                    label: "Refresh".to_string(),
                    tone: StreamTone::Accent,
                    on_click: Some(RssMessage::RefreshTab(tab_id)),
                    ..Default::default()
                }]
            };
            let notice_card = StreamCardSpec {
                key: "rss:empty_entries_notice".to_string(),
                item_key: scry_core::VIRTUAL_STREAM_SENTINEL_START - 11,
                body_spans: vec![scry_core::RichTextSpan::plain(notice_text)],
                footer_pills,
                is_category_header: true,
                dimmed: true,
                width_mode: CardWidthMode::Expand,
                max_width_px,
                ..Default::default()
            };
            roots.push(NestedCardNode {
                card_idx: roots.len(),
                item_key: notice_card.item_key,
                raw_depth: 0,
                spec: notice_card,
                children: Vec::new(),
            });
        }
        if matches!(route, RssRoute::Subscriptions) && sess.subscriptions.is_empty() {
            if is_private {
                "No subscriptions yet. Open a feed URL to browse.".to_string()
            } else {
                "No subscriptions yet. Open a feed URL or import an OPML file.".to_string()
            }
        } else if filtered_empty {
            "No RSS entries match the active filters.".to_string()
        } else {
            "No RSS entries to display.".to_string()
        }
    };

    let empty_action = if matches!(route, RssRoute::Subscriptions) && sess.subscriptions.is_empty() {
        (!is_private).then(|| scry_core::StreamEmptyActionSpec {
            label: "Import OPML".to_string(),
            on_click: RssMessage::RequestImportOpmlDialog,
        })
    } else if filtered_empty {
        None
    } else {
        Some(scry_core::StreamEmptyActionSpec {
            label: "Refresh".to_string(),
            on_click: RssMessage::RefreshTab(tab_id),
        })
    };

    core.link_embeds.apply_to_nested_nodes(
        "rss",
        tab_id,
        is_private,
        &mut roots,
        &|action| RssMessage::LinkEmbedAction { tab_id, action },
    );

    let state_hash = compute_rss_state_hash(route, sess, timestamp_mode)
        ^ core.link_embeds.state_hash_salt(tab_id, is_private);

    StreamPageSpec {
        plugin_prefix: "rss",
        toolbar: tb,
        auth_recovery: None,
        error: sess.error_message.clone(),
        is_loading: sess.loading,
        loading_message: "Loading feed...".to_string(),
        empty_action,
        state_hash,
        focus_item_key,
        hover_previews: std::collections::HashMap::new(),
        body: StreamPageBody::Stream {
            roots,
            max_visual_depth: 0,
            load_more: None,
            empty_message,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FeedSubscription, RssEntry};

    #[test]
    fn rss_empty_action_respects_private_tab_filter_and_subscriptions_strip() {
        let core = RssCore::new();
        let tab_id: TabId = 13;
        let subs_route = RssRoute::Subscriptions;
        let mut sess = RssTabSession::new(subs_route.clone(), false);

        // Empty Subscriptions (non-private) -> Import OPML.
        let page_public = project_rss_page_spec(
            &core,
            tab_id,
            &subs_route,
            &sess,
            false,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        let act = page_public
            .empty_action
            .expect("public empty subscriptions offers Import OPML");
        assert_eq!(act.label, "Import OPML");
        assert!(matches!(act.on_click, RssMessage::RequestImportOpmlDialog));

        // Empty Subscriptions (private) -> None and copy omits OPML import.
        let page_private = project_rss_page_spec(
            &core,
            tab_id,
            &subs_route,
            &sess,
            true,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        assert!(page_private.empty_action.is_none());
        if let StreamPageBody::Stream { empty_message, .. } = page_private.body {
            assert!(!empty_message.contains("OPML"));
        }

        // Subscriptions non-empty with 0 visible entries -> notice card appended with Refresh pill.
        sess.subscriptions.push(FeedSubscription {
            feed_url: "https://example.com/feed.xml".to_string(),
            title: "Example".to_string(),
            site_url: None,
            category: None,
            last_fetched_ts: None,
            etag: None,
            last_modified: None,
        });
        let page_subs_no_entries = project_rss_page_spec(
            &core,
            tab_id,
            &subs_route,
            &sess,
            false,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        if let StreamPageBody::Stream { roots, .. } = page_subs_no_entries.body {
            assert_eq!(roots.len(), 2);
            assert_eq!(roots[1].spec.key, "rss:empty_entries_notice");
            assert_eq!(roots[1].spec.footer_pills.len(), 1);
            assert_eq!(roots[1].spec.footer_pills[0].label, "Refresh");
        } else {
            panic!("expected Stream body");
        }

        // Subscriptions non-empty with entries hidden by filter -> notice card omits Refresh pill.
        sess.entries.push(RssEntry {
            key: 99,
            feed_url: "https://example.com/feed.xml".to_string(),
            entry_id: "e99".to_string(),
            title: "Read item".to_string(),
            author: None,
            link: None,
            published_ts: None,
            summary: String::new(),
            content_text: String::new(),
            media_url: None,
            is_read: true,
        });
        sess.unread_only = true;
        let page_subs_filtered_empty = project_rss_page_spec(
            &core,
            tab_id,
            &subs_route,
            &sess,
            false,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        if let StreamPageBody::Stream { roots, .. } = page_subs_filtered_empty.body {
            assert_eq!(roots.len(), 2);
            assert_eq!(roots[1].spec.key, "rss:empty_entries_notice");
            assert!(roots[1].spec.footer_pills.is_empty());
        } else {
            panic!("expected Stream body");
        }

        // Feed route unloaded -> Refresh; Feed route with entries + non-matching filter -> None.
        let feed_route = RssRoute::Feed {
            url: "https://example.com/feed.xml".to_string(),
        };
        let mut feed_sess = RssTabSession::new(feed_route.clone(), false);
        let page_feed_empty = project_rss_page_spec(
            &core,
            tab_id,
            &feed_route,
            &feed_sess,
            false,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        assert_eq!(
            page_feed_empty.empty_action.as_ref().map(|a| a.label.as_str()),
            Some("Refresh")
        );

        feed_sess.entries.push(RssEntry {
            key: 1,
            feed_url: "https://example.com/feed.xml".to_string(),
            entry_id: "e1".to_string(),
            title: "Hello RSS".to_string(),
            author: None,
            link: None,
            published_ts: None,
            summary: String::new(),
            content_text: String::new(),
            media_url: None,
            is_read: false,
        });
        feed_sess.filter_query = "zzz_no_match".to_string();
        let page_feed_filtered = project_rss_page_spec(
            &core,
            tab_id,
            &feed_route,
            &feed_sess,
            false,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        assert!(page_feed_filtered.empty_action.is_none());
    }

    #[test]
    fn rss_projects_interleaved_link_embeds_and_honors_mode_and_privacy() {
        let mut core = RssCore::new();
        let tab_id: TabId = 19;
        let route = RssRoute::Article {
            feed_url: "https://example.com/feed.xml".to_string(),
            entry_id: "e1".to_string(),
        };
        let mut sess = RssTabSession::new(route.clone(), false);
        sess.entries.push(RssEntry {
            key: 1,
            feed_url: "https://example.com/feed.xml".to_string(),
            entry_id: "e1".to_string(),
            title: "Video Post".to_string(),
            author: Some("Alice".to_string()),
            link: Some("https://example.com/post".to_string()),
            published_ts: None,
            summary: String::new(),
            content_text: "Watch https://youtu.be/dQw4w9WgXcQ and https://x.com/jack/status/20"
                .to_string(),
            media_url: None,
            is_read: false,
        });

        let page = project_rss_page_spec(
            &core,
            tab_id,
            &route,
            &sess,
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
        assert_eq!(embed_count, 2);

        core.link_embeds.set_mode(scry_core::LinkEmbedMode::Off);
        let page_off = project_rss_page_spec(
            &core,
            tab_id,
            &route,
            &sess,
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
