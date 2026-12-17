//! Toolkit-free [`scry_core::StreamPageSpec<HnMessage>`] projection for `HnPlugin`.
//!
//! Shared identically by `HnIcedView` (via `StandardIcedView`) and `HnEguiView`
//! (via `StandardEguiView`).

use std::collections::HashSet;
use std::hash::{Hash, Hasher};

use scry_core::{
    ListingViewMode, NestedCardNode, RichTextSpan, StreamCardSpec, StreamCatalogTileItem,
    StreamChipSpec, StreamFooterPillSpec, StreamLoadMoreSpec, StreamPageBody, StreamPageSpec,
    StreamTone, TabId, TimestampDisplayMode, ToolbarSpec,
};

use super::card_spec::{HnCardSpec, HnCardTone, build_hn_nested_tree};
use super::{HnCore, HnMessage, HnTabSession};
use crate::model::html::HnLinkTarget;
use crate::model::route::{HnFeedKind, HnRoute, HnSearchSort, HnThreadSort};
use crate::model::settings::HnThreadViewMode;

fn map_tone(t: HnCardTone) -> StreamTone {
    match t {
        HnCardTone::Primary => StreamTone::Primary,
        HnCardTone::Secondary => StreamTone::Secondary,
        HnCardTone::Muted => StreamTone::Muted,
        HnCardTone::Accent => StreamTone::Accent,
        HnCardTone::Success => StreamTone::Success,
        HnCardTone::Warning => StreamTone::Warning,
    }
}

/// Converts an [`HnCardSpec`] into a toolkit-free [`StreamCardSpec<HnMessage>`].
pub fn hn_card_to_stream_card(
    spec: &HnCardSpec,
    tab_id: TabId,
    card_idx: usize,
    is_focused: bool,
    is_selected: bool,
    is_matched: bool,
) -> StreamCardSpec<HnMessage> {
    let header_chips = spec
        .header_chips
        .iter()
        .map(|chip| StreamChipSpec {
            text: chip.text.clone(),
            tone: map_tone(chip.tone),
            bold: chip.bold,
            on_click: chip.link.as_ref().map(|target| HnMessage::OpenLink {
                tab_id,
                target: target.clone(),
                background: false,
                force_external: false,
            }),
        })
        .collect();

    let title = spec.title.as_ref().filter(|t| !t.is_empty()).map(|t| {
        let title_link = spec
            .story_id
            .map(|id| HnMessage::OpenLink {
                tab_id,
                target: HnLinkTarget::Item(id),
                background: false,
                force_external: false,
            })
            .or_else(|| {
                spec.external_url.as_ref().map(|u| HnMessage::OpenLink {
                    tab_id,
                    target: HnLinkTarget::ExternalUrl(u.clone()),
                    background: false,
                    force_external: false,
                })
            });
        (t.clone(), title_link)
    });

    let body_spans: Vec<RichTextSpan<HnMessage>> = spec
        .body_spans
        .iter()
        .map(|s| RichTextSpan {
            text: s.text.clone(),
            style: s.style,
            bold: s.bold,
            underline: s.underline,
            highlight: s.highlight,
            link: s.link.as_ref().map(|target| HnMessage::OpenLink {
                tab_id,
                target: target.clone(),
                background: false,
                force_external: false,
            }),
        })
        .collect();

    let footer_pills = spec
        .footer_pills
        .iter()
        .map(|p| StreamFooterPillSpec {
            label: p.label.clone(),
            tone: map_tone(p.tone),
            on_click: p.link.as_ref().map(|target| HnMessage::OpenLink {
                tab_id,
                target: target.clone(),
                background: false,
                force_external: false,
            }),
            hint_id: None,
        })
        .collect();

    let on_click = if spec.is_story_card && !spec.is_op && let Some(sid) = spec.story_id {
        Some(HnMessage::OpenLink {
            tab_id,
            target: HnLinkTarget::Item(sid),
            background: false,
            force_external: false,
        })
    } else {
        Some(HnMessage::FocusCard {
            tab_id,
            index: card_idx,
        })
    };
    let on_middle_click = if spec.is_story_card && !spec.is_op {
        spec.story_id.map(|sid| HnMessage::OpenLink {
            tab_id,
            target: HnLinkTarget::Item(sid),
            background: true,
            force_external: false,
        })
    } else {
        None
    };

    StreamCardSpec {
        key: spec.key.clone(),
        item_key: spec.stream_key,
        title,
        header_chips,
        body_spans,
        media_grid: None,
        quoted_card: None,
        media_pills: Vec::new(),
        embeds: Vec::new(),
        footer_pills,
        raw_depth: spec.raw_depth,
        is_focused,
        is_selected,
        is_matched,
        is_op: spec.is_op,
        is_sticky: false,
        is_category_header: false,
        dimmed: false,
        is_filtered_stub: spec.is_filtered_stub,
        filtered_stub_label: Some("Click to reveal filtered item".to_string()),
        on_reveal_stub: Some(HnMessage::RevealStub {
            tab_id,
            card_key: spec.key.clone(),
        }),
        on_click,
        on_middle_click,
        width_mode: spec.width_mode,
        max_width_px: spec.max_width_px,
    }
}

fn map_nested_node(
    node: &scry_core::NestedCardNode<HnCardSpec>,
    tab_id: TabId,
    sess: &HnTabSession,
    matched_set: &HashSet<u64>,
) -> NestedCardNode<StreamCardSpec<HnMessage>> {
    let spec = hn_card_to_stream_card(
        &node.spec,
        tab_id,
        node.card_idx,
        sess.stream.focused_idx == node.card_idx,
        sess.stream.selection.contains(node.spec.stream_key),
        matched_set.contains(&node.spec.stream_key),
    );
    let children = node
        .children
        .iter()
        .map(|c| map_nested_node(c, tab_id, sess, matched_set))
        .collect();
    NestedCardNode {
        item_key: node.item_key,
        card_idx: node.card_idx,
        spec,
        raw_depth: node.raw_depth,
        children,
    }
}

fn compute_state_hash(
    core: &HnCore,
    route: &HnRoute,
    sess: &HnTabSession,
    ts_mode: TimestampDisplayMode,
) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    route.hash(&mut h);
    sess.thread_sort.hash(&mut h);
    (sess.effective_thread_view_mode(&core.settings) == HnThreadViewMode::Flat).hash(&mut h);
    (sess.effective_listing_view_mode(&core.settings) == ListingViewMode::Catalog).hash(&mut h);
    core.settings.hide_dead_comments.hash(&mut h);
    core.settings.max_comment_indent_depth.hash(&mut h);
    sess.filter_query.hash(&mut h);
    sess.collapsed_comments.len().hash(&mut h);
    sess.flat_expanded_replies_hash().hash(&mut h);
    sess.revealed_stubs.len().hash(&mut h);
    sess.selected_only_filter.hash(&mut h);
    sess.stream.selection.len().hash(&mut h);
    sess.search_query.hash(&mut h);
    sess.search_highlight.hash(&mut h);
    sess.search_matches.hash(&mut h);
    ts_mode.hash(&mut h);
    if let Some(ref tree) = sess.thread {
        tree.story.id.hash(&mut h);
        tree.roots.len().hash(&mut h);
    }
    if let Some(ref page) = sess.listing {
        page.stories.len().hash(&mut h);
    }
    h.finish()
}

fn build_toolbar_spec(
    core: &HnCore,
    tab_id: TabId,
    route: &HnRoute,
    sess: &HnTabSession,
) -> ToolbarSpec<HnMessage> {
    let mut tb = ToolbarSpec::new().title(route.display_title());

    match route {
        HnRoute::Feed { kind } => {
            for fk in HnFeedKind::ALL {
                tb = tb.push_left_toggle(
                    None,
                    fk.label(),
                    *kind == fk,
                    None,
                    HnMessage::SwitchFeed { tab_id, kind: fk },
                );
            }
        }
        HnRoute::Item { .. } => {
            for sort in HnThreadSort::ALL {
                tb = tb.push_left_toggle(
                    None,
                    sort.label(),
                    sess.thread_sort == sort,
                    None,
                    HnMessage::SelectThreadSort { tab_id, sort },
                );
            }
            let mode = sess.effective_thread_view_mode(&core.settings);
            tb = tb.push_left_toggle(
                None,
                mode.short_label(),
                mode == HnThreadViewMode::Threaded,
                None,
                HnMessage::ToggleThreadViewMode(tab_id),
            );
            tb = tb.push_left_toggle(
                None,
                if sess.is_archived { "Archived" } else { "Archive" },
                sess.is_archived,
                None,
                HnMessage::ToggleArchiveThread(tab_id),
            );
        }
        HnRoute::Search { sort, .. } => {
            for ss in HnSearchSort::ALL {
                tb = tb.push_left_toggle(
                    None,
                    ss.label(),
                    *sort == ss,
                    None,
                    HnMessage::SelectSearchSort { tab_id, sort: ss },
                );
            }
        }
        HnRoute::User { .. } => {}
    }

    if route.is_listing() {
        let mode = sess.effective_listing_view_mode(&core.settings);
        tb = tb.push_left_toggle(
            None,
            if mode == ListingViewMode::Catalog {
                "Catalog"
            } else {
                "Stream"
            },
            mode == ListingViewMode::Catalog,
            None,
            HnMessage::ToggleListingViewMode(tab_id),
        );
    }

    if !sess.stream.selection.is_empty() {
        tb = tb.push_right_button(
            None,
            format!("Screenshot ({})", sess.stream.selection.len()),
            HnMessage::ScreenshotSelected(tab_id),
        );
        tb = tb.push_right_button(None, "Clear", HnMessage::ClearSelection(tab_id));
    }
    tb = tb.push_right_button(
        None,
        if sess.is_loading { "Loading..." } else { "Refresh" },
        HnMessage::RefreshTab(tab_id),
    );
    tb
}

/// Projects an active `HnPlugin` tab into a complete toolkit-free [`StreamPageSpec<HnMessage>`].
pub fn project_hn_page_spec(
    core: &HnCore,
    tab_id: TabId,
    route: &HnRoute,
    sess: &HnTabSession,
    ts_mode: TimestampDisplayMode,
) -> StreamPageSpec<HnMessage> {
    let toolbar = build_toolbar_spec(core, tab_id, route, sess);
    let state_hash = compute_state_hash(core, route, sess, ts_mode);
    let matched_set: HashSet<u64> =
        if sess.search_highlight && !sess.search_query.trim().is_empty() {
            sess.search_matches.iter().copied().collect()
        } else {
            HashSet::new()
        };

    let is_catalog = route.is_listing()
        && sess.effective_listing_view_mode(&core.settings) == ListingViewMode::Catalog;

    let (body, focus_item_key) = if is_catalog {
        let projected = sess.project_catalog_tiles(&core.settings, ts_mode, &matched_set);
        let focus_key = projected
            .get(sess.stream.focused_idx)
            .map(|(_, t)| t.item_key);
        let tiles: Vec<StreamCatalogTileItem<HnMessage>> = projected
            .into_iter()
            .map(|(target_route, spec)| {
                let target = match target_route {
                    HnRoute::Item { id } => HnLinkTarget::Item(id),
                    HnRoute::User { handle } => HnLinkTarget::User(handle),
                    other => HnLinkTarget::ExternalUrl(other.canonical_url()),
                };
                StreamCatalogTileItem {
                    spec,
                    on_click: HnMessage::OpenLink {
                        tab_id,
                        target: target.clone(),
                        background: false,
                        force_external: false,
                    },
                    on_middle_click: Some(HnMessage::OpenLink {
                        tab_id,
                        target,
                        background: true,
                        force_external: false,
                    }),
                }
            })
            .collect();
        let load_more = sess.has_more_listing().then(|| StreamLoadMoreSpec {
            label: "Load More".to_string(),
            is_loading: sess.is_loading_more,
            is_focused: sess.load_more_focused,
            on_click: HnMessage::LoadMoreListing(tab_id),
        });
        (
            StreamPageBody::Catalog {
                tiles,
                load_more,
                empty_message: "No stories loaded yet. Click Refresh to fetch.".to_string(),
            },
            focus_key,
        )
    } else {
        let cards = sess.project_cards(&core.settings, core.global_card_layout, ts_mode);
        let focus_key = cards.get(sess.stream.focused_idx).map(|(k, _)| *k);
        let (root_story, comment_roots) = build_hn_nested_tree(cards);
        let mut roots: Vec<NestedCardNode<StreamCardSpec<HnMessage>>> =
            Vec::with_capacity(comment_roots.len() + usize::from(root_story.is_some()));
        if let Some((idx, story_spec)) = root_story {
            let item_key = story_spec.stream_key;
            roots.push(NestedCardNode {
                item_key,
                card_idx: idx,
                spec: hn_card_to_stream_card(
                    &story_spec,
                    tab_id,
                    idx,
                    sess.stream.focused_idx == idx,
                    sess.stream.selection.contains(item_key),
                    matched_set.contains(&item_key),
                ),
                raw_depth: 0,
                children: Vec::new(),
            });
        }
        for node in &comment_roots {
            roots.push(map_nested_node(node, tab_id, sess, &matched_set));
        }
        let load_more = (route.is_listing() && sess.has_more_listing()).then(|| StreamLoadMoreSpec {
            label: "Load More".to_string(),
            is_loading: sess.is_loading_more,
            is_focused: false,
            on_click: HnMessage::LoadMoreListing(tab_id),
        });
        (
            StreamPageBody::Stream {
                roots,
                max_visual_depth: core.settings.max_comment_indent_depth,
                load_more,
                empty_message: "No Hacker News items loaded yet. Click Refresh to fetch."
                    .to_string(),
            },
            focus_key,
        )
    };

    StreamPageSpec {
        plugin_prefix: "hn",
        toolbar,
        auth_recovery: None,
        error: sess.error.clone(),
        is_loading: sess.is_loading,
        loading_message: "Loading Hacker News...".to_string(),
        state_hash,
        focus_item_key,
        body,
    }
}
