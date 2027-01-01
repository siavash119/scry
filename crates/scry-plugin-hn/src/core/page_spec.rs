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
            ..Default::default()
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
        .map(|s| {
            let hover_preview_key = match s.link.as_ref() {
                Some(HnLinkTarget::JumpToComment(cid)) if *cid > 0 => Some(format!("hn:{cid}")),
                _ => None,
            };
            RichTextSpan {
                text: s.text.clone(),
                style: s.style,
                bold: s.bold,
                underline: s.underline,
                highlight: s.highlight,
                is_parent_ref: s.is_parent_ref,
                link: s.link.as_ref().map(|target| HnMessage::OpenLink {
                    tab_id,
                    target: target.clone(),
                    background: false,
                    force_external: false,
                }),
                hover_preview_key,
            }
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
            ..Default::default()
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
        footer_pills,
        raw_depth: spec.raw_depth,
        is_focused,
        is_selected,
        is_matched,
        is_op: spec.is_op,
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
        hover_target_key: spec.comment_id.or(spec.story_id).map(|id| format!("hn:{id}")),
        ..Default::default()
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
    tab_id: TabId,
    route: &HnRoute,
    sess: &HnTabSession,
    is_private: bool,
    ts_mode: TimestampDisplayMode,
) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    route.hash(&mut h);
    core.link_embeds.state_hash_salt(tab_id, is_private).hash(&mut h);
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
    is_private: bool,
    ts_mode: TimestampDisplayMode,
) -> StreamPageSpec<HnMessage> {
    let toolbar = build_toolbar_spec(core, tab_id, route, sess);
    let state_hash = compute_state_hash(core, tab_id, route, sess, is_private, ts_mode);
    let matched_set: HashSet<u64> =
        if sess.search_highlight && !sess.search_query.trim().is_empty() {
            sess.search_matches.iter().copied().collect()
        } else {
            HashSet::new()
        };

    let is_catalog = route.is_listing()
        && sess.effective_listing_view_mode(&core.settings) == ListingViewMode::Catalog;

    let has_active_filter = !sess.filter_query.trim().is_empty() || sess.selected_only_filter;
    let has_loaded_data = sess.thread.is_some()
        || sess.listing.as_ref().is_some_and(|l| !l.stories.is_empty());
    let filtered_empty = has_loaded_data && has_active_filter;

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
                empty_message: if filtered_empty {
                    "No Hacker News items match the active filters.".to_string()
                } else {
                    "No stories loaded yet. Click Refresh to fetch.".to_string()
                },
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
                empty_message: if filtered_empty {
                    "No Hacker News items match the active filters.".to_string()
                } else {
                    "No Hacker News items loaded yet. Click Refresh to fetch.".to_string()
                },
            },
            focus_key,
        )
    };

    let mut body = body;
    if let StreamPageBody::Stream { ref mut roots, .. } = body {
        core.link_embeds
            .apply_to_nested_nodes("hn", tab_id, is_private, roots, &|action| {
                HnMessage::LinkEmbedAction { tab_id, action }
            });
    }
    body.mark_nested_parent_quote_references(&[]);
    let hover_previews = build_hn_hover_previews(sess, &body, ts_mode);

    StreamPageSpec {
        plugin_prefix: "hn",
        toolbar,
        auth_recovery: None,
        error: sess.error.clone(),
        is_loading: sess.is_loading,
        loading_message: "Loading Hacker News...".to_string(),
        empty_action: (!filtered_empty).then(|| scry_core::StreamEmptyActionSpec {
            label: "Refresh".to_string(),
            on_click: HnMessage::RefreshTab(tab_id),
        }),
        state_hash,
        focus_item_key,
        body,
        hover_previews,
    }
}

fn build_hn_hover_previews<M>(
    sess: &HnTabSession,
    body: &StreamPageBody<M>,
    timestamp_mode: scry_core::TimestampDisplayMode,
) -> std::collections::HashMap<String, scry_core::QuoteHoverPreviewCard> {
    let Some(ref tree) = sess.thread else {
        return std::collections::HashMap::new();
    };
    body.derive_quote_hover_previews(&[], |key| {
        let cid_str = key.strip_prefix("hn:")?;
        let cid = cid_str.parse::<u64>().ok()?;
        if cid == tree.story.id {
            let story = &tree.story;
            let mut op_meta = vec![format!("#{}", story.id), format!("{} pts", story.score)];
            if story.created_utc > 0 {
                let ts = scry_plugin_sdk::format_post_timestamp(
                    story.created_utc as i64,
                    timestamp_mode,
                    None,
                );
                if !ts.is_empty() {
                    op_meta.push(ts);
                }
            }
            let op_body: Vec<RichTextSpan<()>> = story
                .text_html
                .as_deref()
                .map(|html| {
                    crate::model::html::parse_hn_html(html)
                        .iter()
                        .map(RichTextSpan::without_link)
                        .collect()
                })
                .unwrap_or_default();
            return Some(scry_core::QuoteHoverPreviewCard {
                author: story.author.clone(),
                header_meta: op_meta,
                is_you: false,
                is_op: true,
                title: (!story.title.is_empty()).then(|| story.title.clone()),
                thumbnail_path: None,
                thumbnail_url: None,
                body_spans: op_body,
                status: scry_core::QuoteHoverPreviewStatus::Ready,
            });
        }
        fn find_comment(
            nodes: &[crate::model::HnCommentNode],
            target_id: u64,
        ) -> Option<&crate::model::HnComment> {
            for node in nodes {
                if node.comment.id == target_id {
                    return Some(&node.comment);
                }
                if let Some(found) = find_comment(&node.children, target_id) {
                    return Some(found);
                }
            }
            None
        }
        if let Some(c) = find_comment(&tree.roots, cid) {
            let mut meta = vec![format!("#{}", c.id)];
            if c.created_utc > 0 {
                let ts = scry_plugin_sdk::format_post_timestamp(
                    c.created_utc as i64,
                    timestamp_mode,
                    None,
                );
                if !ts.is_empty() {
                    meta.push(ts);
                }
            }
            let body_spans: Vec<RichTextSpan<()>> =
                crate::model::html::parse_hn_html(&c.text_html)
                    .iter()
                    .map(RichTextSpan::without_link)
                    .collect();
            return Some(scry_core::QuoteHoverPreviewCard {
                author: if c.author.is_empty() {
                    "[deleted]".to_string()
                } else {
                    c.author.clone()
                },
                header_meta: meta,
                is_you: false,
                is_op: !tree.story.author.is_empty() && c.author == tree.story.author,
                title: None,
                thumbnail_path: None,
                thumbnail_url: None,
                body_spans,
                status: scry_core::QuoteHoverPreviewStatus::Ready,
            });
        }
        Some(scry_core::QuoteHoverPreviewCard::unavailable(format!(
            "Post #{cid_str} — not loaded"
        )))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_hn_hover_previews_resolves_story_comment_and_unloaded() {
        let mut sess = HnTabSession::default();
        let story = crate::model::HnStory {
            id: 100,
            title: "Show HN: Scry".to_string(),
            author: "pg".to_string(),
            score: 10,
            descendants: 1,
            created_utc: 0,
            url: None,
            domain: None,
            text_html: Some("<p>Story body</p>".to_string()),
            item_type: "story".to_string(),
            dead: false,
            deleted: false,
            kids: vec![200],
        };
        let c1 = crate::model::HnComment {
            id: 200,
            parent_id: 100,
            author: "alice".to_string(),
            created_utc: 0,
            text_html: "<p>Parent comment</p>".to_string(),
            dead: false,
            deleted: false,
            depth: 0,
        };
        sess.thread = Some(crate::model::HnCommentTree {
            story,
            roots: vec![crate::model::HnCommentNode {
                comment: c1,
                children: Vec::new(),
            }],
            fetched_at_unix: 0,
            source: String::new(),
        });
        let dummy_card = StreamCardSpec::<()> {
            key: "hn:300".to_string(),
            item_key: 300,
            body_spans: vec![
                RichTextSpan::plain("^^ root").with_hover_preview_key("hn:100"),
                RichTextSpan::plain("^ alice").with_hover_preview_key("hn:200"),
                RichTextSpan::plain("^ missing").with_hover_preview_key("hn:999"),
            ],
            raw_depth: 1,
            width_mode: scry_core::CardWidthMode::Tight,
            max_width_px: 800,
            ..Default::default()
        };
        let body = StreamPageBody::Stream {
            roots: vec![NestedCardNode {
                card_idx: 0,
                item_key: 300,
                raw_depth: 1,
                spec: dummy_card,
                children: Vec::new(),
            }],
            max_visual_depth: 4,
            load_more: None,
            empty_message: String::new(),
        };
        let map = build_hn_hover_previews(&sess, &body, scry_core::TimestampDisplayMode::SystemTime);
        assert_eq!(map["hn:100"].author, "pg");
        assert!(map["hn:100"].is_op);
        assert_eq!(map["hn:200"].author, "alice");
        assert!(matches!(
            map["hn:999"].status,
            scry_core::QuoteHoverPreviewStatus::Unavailable(_)
        ));
    }

    #[test]
    fn hn_empty_action_offers_refresh_when_unloaded_and_suppresses_when_filtered_empty() {
        let core = HnCore::new();
        let tab_id: TabId = 9;
        let route = HnRoute::Feed {
            kind: crate::model::HnFeedKind::Top,
        };
        let mut sess = HnTabSession::new(route.clone(), &core.settings);

        let page_unloaded = project_hn_page_spec(
            &core,
            tab_id,
            &route,
            &sess,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        let act = page_unloaded.empty_action.expect("unloaded offers Refresh");
        assert_eq!(act.label, "Refresh");

        sess.listing = Some(crate::model::HnListingPage {
            stories: vec![crate::model::HnStory {
                id: 42,
                title: "Show HN: Rust".to_string(),
                url: None,
                domain: None,
                author: "pg".to_string(),
                score: 10,
                descendants: 0,
                created_utc: 0,
                text_html: None,
                item_type: "story".to_string(),
                dead: false,
                deleted: false,
                kids: Vec::new(),
            }],
            all_ids: vec![42],
            next_offset: 1,
            ..Default::default()
        });
        sess.filter_query = "zzz_no_match".to_string();

        let page_filtered = project_hn_page_spec(
            &core,
            tab_id,
            &route,
            &sess,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        assert!(page_filtered.empty_action.is_none());
    }

    #[test]
    fn hn_projects_interleaved_link_embeds_and_honors_mode_and_privacy() {
        let mut core = HnCore::new();
        let tab_id: TabId = 18;
        let route = HnRoute::Item { id: 9001 };
        let mut sess = HnTabSession::new(route.clone(), &core.settings);
        sess.thread = Some(crate::model::HnCommentTree {
            story: crate::model::HnStory {
                id: 9001,
                title: "Ask HN: Embeds".to_string(),
                url: None,
                domain: None,
                author: "alice".to_string(),
                score: 42,
                descendants: 0,
                created_utc: 0,
                text_html: Some(
                    "See <a href=\"https://youtu.be/dQw4w9WgXcQ\">https://youtu.be/dQw4w9WgXcQ</a>"
                        .to_string(),
                ),
                item_type: "story".to_string(),
                dead: false,
                deleted: false,
                kids: Vec::new(),
            },
            roots: Vec::new(),
            fetched_at_unix: 0,
            source: String::new(),
        });

        let page = project_hn_page_spec(
            &core,
            tab_id,
            &route,
            &sess,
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
        let page_off = project_hn_page_spec(
            &core,
            tab_id,
            &route,
            &sess,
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
