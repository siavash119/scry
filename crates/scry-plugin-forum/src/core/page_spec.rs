//! Toolkit-free [`scry_core::StreamPageSpec<ForumMessage>`] projection for `ForumPlugin`.
//!
//! Shared identically by `ForumIcedView` (via `StandardIcedView`) and `ForumEguiView`
//! (via `StandardEguiView`).

use std::hash::{Hash, Hasher};

use scry_core::{
    ListingViewMode, NestedCardNode, RichTextSpan, StreamCardSpec, StreamCatalogTileItem,
    StreamChipSpec, StreamEmbedSpec, StreamFooterPillSpec, StreamLoadMoreSpec, StreamMediaPillSpec,
    StreamPageBody, StreamPageSpec, StreamTone, TabId, TimestampDisplayMode, ToolbarSpec,
};

use super::card_spec::{ForumCardSpec, ForumCardTone};
use super::{ForumCore, ForumMessage, ForumTabSession};
use crate::model::forum::ForumLinkTarget;
use crate::model::route::ForumRoute;

fn map_tone(t: ForumCardTone) -> StreamTone {
    match t {
        ForumCardTone::Primary => StreamTone::Primary,
        ForumCardTone::Secondary => StreamTone::Secondary,
        ForumCardTone::Muted => StreamTone::Muted,
        ForumCardTone::Accent => StreamTone::Accent,
        ForumCardTone::Success => StreamTone::Success,
        ForumCardTone::Warning => StreamTone::Warning,
    }
}

/// Converts a [`ForumCardSpec`] into a toolkit-free [`StreamCardSpec<ForumMessage>`].
#[allow(clippy::too_many_arguments)]
pub fn forum_card_to_stream_card(
    spec: &ForumCardSpec,
    tab_id: TabId,
    card_idx: usize,
    is_focused: bool,
    is_selected: bool,
    is_matched: bool,
    expanded_media_urls: Option<&std::collections::HashSet<String>>,
) -> StreamCardSpec<ForumMessage> {
    let header_chips = spec
        .header_chips
        .iter()
        .map(|chip| StreamChipSpec {
            text: chip.text.clone(),
            tone: map_tone(chip.tone),
            bold: chip.bold,
            on_click: chip.link.as_ref().map(|target| ForumMessage::OpenLink {
                tab_id,
                target: target.clone(),
                background: false,
                force_external: false,
            }),
            ..Default::default()
        })
        .collect();

    let body_spans = spec
        .body_spans
        .iter()
        .map(|s| {
            let hover_preview_key = match s.link.as_ref() {
                Some(ForumLinkTarget::JumpToPost(pid)) if *pid > 0 => Some(format!("forum:{pid}")),
                _ => None,
            };
            RichTextSpan {
                text: s.text.clone(),
                style: s.style,
                bold: s.bold,
                underline: s.underline,
                highlight: s.highlight,
                is_parent_ref: s.is_parent_ref,
                link: s.link.as_ref().map(|target| ForumMessage::OpenLink {
                    tab_id,
                    target: target.clone(),
                    background: false,
                    force_external: false,
                }),
                hover_preview_key,
            }
        })
        .collect();

    let media_pills = spec
        .media
        .iter()
        .map(|m| {
            let is_exp = expanded_media_urls.is_some_and(|set| set.contains(&m.url));
            let label = if !m.filename.is_empty() {
                format!("[Media: {}]", m.filename)
            } else {
                "[Media]".to_string()
            };
            StreamMediaPillSpec {
                label,
                is_expanded: is_exp,
                on_click: Some(ForumMessage::OpenMediaLightbox {
                    tab_id,
                    url: m.url.clone(),
                    alt: m.filename.clone(),
                }),
            }
        })
        .collect();

    let embeds = spec
        .embeds
        .iter()
        .map(|e| StreamEmbedSpec {
            label: e.label.clone(),
            url: e.url.clone(),
            on_click: Some(ForumMessage::OpenLink {
                tab_id,
                target: ForumLinkTarget::ExternalUrl(e.url.clone()),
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
            on_click: p.link.as_ref().map(|target| ForumMessage::OpenLink {
                tab_id,
                target: target.clone(),
                background: false,
                force_external: false,
            }),
            ..Default::default()
        })
        .collect();

    let nav_route = spec.thread_route.as_ref().or(spec.subforum_route.as_ref());
    let on_click = if let Some(r) = nav_route {
        Some(ForumMessage::OpenLink {
            tab_id,
            target: ForumLinkTarget::Route(r.clone()),
            background: false,
            force_external: false,
        })
    } else {
        Some(ForumMessage::FocusCard {
            tab_id,
            index: card_idx,
        })
    };
    let on_middle_click = nav_route.map(|r| ForumMessage::OpenLink {
        tab_id,
        target: ForumLinkTarget::Route(r.clone()),
        background: true,
        force_external: false,
    });

    StreamCardSpec {
        key: spec.key.clone(),
        item_key: spec.stream_key,
        header_chips,
        body_spans,
        media_pills,
        embeds,
        footer_pills,
        raw_depth: spec.raw_depth,
        is_focused,
        is_selected,
        is_matched,
        is_op: spec.is_op,
        is_sticky: spec.is_sticky,
        is_category_header: spec.is_category_header,
        is_filtered_stub: spec.is_filtered_stub,
        filtered_stub_label: Some("Click to reveal filtered item".to_string()),
        on_reveal_stub: Some(ForumMessage::RevealStub {
            tab_id,
            card_key: spec.key.clone(),
        }),
        on_click,
        on_middle_click,
        width_mode: spec.width_mode,
        max_width_px: spec.max_width_px,
        hover_target_key: spec.post_id.map(|id| format!("forum:{id}")),
        ..Default::default()
    }
}

fn map_nested_node(
    node: &scry_core::NestedCardNode<ForumCardSpec>,
    tab_id: TabId,
    sess: &ForumTabSession,
    matched_set: &std::collections::HashSet<u64>,
) -> NestedCardNode<StreamCardSpec<ForumMessage>> {
    let spec = forum_card_to_stream_card(
        &node.spec,
        tab_id,
        node.card_idx,
        sess.stream.focused_idx == node.card_idx,
        sess.stream.selection.contains(node.spec.stream_key),
        matched_set.contains(&node.spec.stream_key),
        Some(&sess.expanded_media_urls),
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
    core: &ForumCore,
    tab_id: TabId,
    route: &ForumRoute,
    sess: &ForumTabSession,
    is_private: bool,
    ts_mode: TimestampDisplayMode,
) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    route.hash(&mut h);
    core.link_embeds.state_hash_salt(tab_id, is_private).hash(&mut h);
    (sess.effective_listing_view_mode(&core.settings) == ListingViewMode::Catalog).hash(&mut h);
    core.settings.max_nested_indent_depth.hash(&mut h);
    sess.filter_query.hash(&mut h);
    sess.flat_expanded_replies_hash().hash(&mut h);
    sess.revealed_stubs.len().hash(&mut h);
    sess.revealed_spoilers.len().hash(&mut h);
    let mut expanded_xor = 0u64;
    for url in &sess.expanded_media_urls {
        let mut uh = std::collections::hash_map::DefaultHasher::new();
        url.hash(&mut uh);
        expanded_xor ^= uh.finish();
    }
    sess.expanded_media_urls.len().hash(&mut h);
    expanded_xor.hash(&mut h);
    sess.stream.layout_geometry_hash().hash(&mut h);
    sess.selected_only_filter.hash(&mut h);
    sess.stream.selection.len().hash(&mut h);
    sess.search_query.hash(&mut h);
    sess.search_highlight.hash(&mut h);
    ts_mode.hash(&mut h);
    if let Some(ref th) = sess.thread {
        th.thread_id.hash(&mut h);
        th.pages.len().hash(&mut h);
        th.post_count().hash(&mut h);
    }
    if let Some(ref l) = sess.listing {
        l.threads.len().hash(&mut h);
        l.current_page.hash(&mut h);
    }
    if let Some(ref idx) = sess.site_index {
        idx.categories.len().hash(&mut h);
    }
    sess.member.is_some().hash(&mut h);
    h.finish()
}

fn build_toolbar_spec(
    core: &ForumCore,
    tab_id: TabId,
    route: &ForumRoute,
    sess: &ForumTabSession,
) -> ToolbarSpec<ForumMessage> {
    let mut tb = ToolbarSpec::new().title(route.display_title(&core.settings.site_registry));
    if let Some(site_id) = route.site_id() {
        tb = tb.push_left_toggle(
            None,
            "Index",
            matches!(route, ForumRoute::SiteIndex { .. }),
            None,
            ForumMessage::OpenLink {
                tab_id,
                target: ForumLinkTarget::Route(ForumRoute::SiteIndex {
                    site_id: site_id.to_string(),
                }),
                background: false,
                force_external: false,
            },
        );
        tb = tb.push_left_toggle(
            None,
            "What's New",
            matches!(route, ForumRoute::WhatsNew { .. }),
            None,
            ForumMessage::OpenLink {
                tab_id,
                target: ForumLinkTarget::Route(ForumRoute::WhatsNew {
                    site_id: site_id.to_string(),
                    page: 1,
                }),
                background: false,
                force_external: false,
            },
        );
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
            ForumMessage::ToggleListingViewMode(tab_id),
        );
    }

    if let Some(ref th) = sess.thread {
        if th.has_prev_page() {
            tb = tb.push_left_button(None, "Prev Page", ForumMessage::LoadPrevPage(tab_id));
        }
        tb = tb.push_pill(format!(
            "Page {}-{} / {}",
            th.lowest_loaded_page(),
            th.highest_loaded_page(),
            th.total_pages
        ));
        if th.has_next_page() {
            tb = tb.push_left_button(
                None,
                if sess.is_loading_more {
                    "Loading..."
                } else {
                    "Next Page"
                },
                ForumMessage::LoadNextPage(tab_id),
            );
        }
        tb = tb.push_right_toggle(
            None,
            if sess.is_archived { "Archived" } else { "Archive" },
            sess.is_archived,
            None,
            ForumMessage::ToggleArchiveThread(tab_id),
        );
        if th.total_pages > 1 {
            let all_label = match sess.archive_all_progress {
                Some((done, total)) => format!("Archiving {done}/{total}..."),
                None => "Archive All Pages".to_string(),
            };
            tb = tb.push_right_button(None, all_label, ForumMessage::ArchiveAllPages(tab_id));
        }
    }

    if !sess.stream.selection.is_empty() {
        tb = tb.push_right_button(
            None,
            format!("Screenshot ({})", sess.stream.selection.len()),
            ForumMessage::ScreenshotSelected(tab_id),
        );
        tb = tb.push_right_button(None, "Clear", ForumMessage::ClearSelection(tab_id));
    }

    tb = tb.push_right_button(
        None,
        if sess.is_loading {
            "Loading..."
        } else {
            "Refresh"
        },
        ForumMessage::RefreshTab(tab_id),
    );
    tb
}

/// Projects an active `ForumPlugin` tab into a complete toolkit-free [`StreamPageSpec<ForumMessage>`].
pub fn project_forum_page_spec(
    core: &ForumCore,
    tab_id: TabId,
    route: &ForumRoute,
    sess: &ForumTabSession,
    is_private: bool,
    ts_mode: TimestampDisplayMode,
) -> StreamPageSpec<ForumMessage> {
    let active_route = if matches!(route, ForumRoute::ProbeUrl { .. }) {
        &sess.route
    } else {
        route
    };
    let toolbar = build_toolbar_spec(core, tab_id, active_route, sess);
    let state_hash = compute_state_hash(core, tab_id, active_route, sess, is_private, ts_mode);
    let matched_set = sess.search_matched_set();

    let is_catalog = active_route.is_listing()
        && sess.effective_listing_view_mode(&core.settings) == ListingViewMode::Catalog;

    let has_active_filter = !sess.filter_query.trim().is_empty() || sess.selected_only_filter;
    let has_loaded_data = sess.thread.is_some()
        || sess.member.is_some()
        || sess.listing.as_ref().is_some_and(|l| !l.threads.is_empty())
        || sess
            .site_index
            .as_ref()
            .is_some_and(|s| !s.categories.is_empty());
    let filtered_empty = has_loaded_data && has_active_filter;

    let (body, focus_item_key) = if is_catalog {
        let projected = sess.project_catalog_tiles(&core.settings, ts_mode, &matched_set);
        let focus_key = projected
            .get(sess.stream.focused_idx)
            .map(|(_, t)| t.item_key);
        let tiles: Vec<StreamCatalogTileItem<ForumMessage>> = projected
            .into_iter()
            .map(|(target_route, spec)| StreamCatalogTileItem {
                spec,
                on_click: ForumMessage::OpenLink {
                    tab_id,
                    target: ForumLinkTarget::Route(target_route.clone()),
                    background: false,
                    force_external: false,
                },
                on_middle_click: Some(ForumMessage::OpenLink {
                    tab_id,
                    target: ForumLinkTarget::Route(target_route),
                    background: true,
                    force_external: false,
                }),
            })
            .collect();
        let load_more = sess.has_more_listing().then(|| StreamLoadMoreSpec {
            label: "Load Next Page".to_string(),
            is_loading: sess.is_loading_more,
            is_focused: sess.load_more_focused,
            on_click: ForumMessage::LoadNextPage(tab_id),
        });
        (
            StreamPageBody::Catalog {
                tiles,
                load_more,
                empty_message: if filtered_empty {
                    "No forum items match the active filters.".to_string()
                } else {
                    "No forum threads loaded yet. Click Refresh to fetch.".to_string()
                },
            },
            focus_key,
        )
    } else if sess.thread.is_some() {
        let forum_roots =
            sess.project_thread_tree(&core.settings, core.global_card_layout, ts_mode);
        let roots: Vec<NestedCardNode<StreamCardSpec<ForumMessage>>> = forum_roots
            .iter()
            .map(|n| map_nested_node(n, tab_id, sess, &matched_set))
            .collect();
        let focus_key = forum_roots
            .iter()
            .find_map(|r| find_card_key_by_idx(r, sess.stream.focused_idx));
        let load_more = sess
            .thread
            .as_ref()
            .is_some_and(|t| t.has_next_page())
            .then(|| StreamLoadMoreSpec {
                label: "Load Next Page".to_string(),
                is_loading: sess.is_loading_more,
                is_focused: false,
                on_click: ForumMessage::LoadNextPage(tab_id),
            });
        (
            StreamPageBody::Stream {
                roots,
                max_visual_depth: core.settings.max_nested_indent_depth,
                load_more,
                empty_message: if filtered_empty {
                    "No forum items match the active filters.".to_string()
                } else {
                    "No posts loaded yet. Click Refresh to fetch.".to_string()
                },
            },
            focus_key,
        )
    } else {
        let cards = sess.project_cards(&core.settings, core.global_card_layout, ts_mode);
        let focus_key = cards.get(sess.stream.focused_idx).map(|(k, _)| *k);
        let roots: Vec<NestedCardNode<StreamCardSpec<ForumMessage>>> = cards
            .iter()
            .enumerate()
            .map(|(card_idx, (item_key, spec))| NestedCardNode {
                item_key: *item_key,
                card_idx,
                spec: forum_card_to_stream_card(
                    spec,
                    tab_id,
                    card_idx,
                    sess.stream.focused_idx == card_idx,
                    sess.stream.selection.contains(*item_key),
                    matched_set.contains(item_key),
                    Some(&sess.expanded_media_urls),
                ),
                raw_depth: 0,
                children: Vec::new(),
            })
            .collect();
        let load_more = sess.has_more_listing().then(|| StreamLoadMoreSpec {
            label: "Load Next Page".to_string(),
            is_loading: sess.is_loading_more,
            is_focused: false,
            on_click: ForumMessage::LoadNextPage(tab_id),
        });
        (
            StreamPageBody::Stream {
                roots,
                max_visual_depth: 0,
                load_more,
                empty_message: if filtered_empty {
                    "No forum items match the active filters.".to_string()
                } else {
                    "No forum items loaded yet. Click Refresh to fetch.".to_string()
                },
            },
            focus_key,
        )
    };

    let mut body = body;
    if let StreamPageBody::Stream { ref mut roots, .. } = body {
        core.link_embeds.apply_to_nested_nodes(
            "forum",
            tab_id,
            is_private,
            roots,
            &|action| ForumMessage::LinkEmbedAction { tab_id, action },
        );
    }
    body.mark_nested_parent_quote_references(&[]);
    let hover_previews = build_forum_hover_previews(sess, &body, ts_mode);

    StreamPageSpec {
        plugin_prefix: "forum",
        toolbar,
        auth_recovery: sess.auth_recovery.clone(),
        error: sess.error.clone(),
        is_loading: sess.is_loading,
        loading_message: "Loading forum...".to_string(),
        empty_action: (!filtered_empty).then(|| scry_core::StreamEmptyActionSpec {
            label: "Refresh".to_string(),
            on_click: ForumMessage::RefreshTab(tab_id),
        }),
        state_hash,
        focus_item_key,
        body,
        hover_previews,
    }
}

fn build_forum_hover_previews<M>(
    sess: &ForumTabSession,
    body: &StreamPageBody<M>,
    timestamp_mode: scry_core::TimestampDisplayMode,
) -> std::collections::HashMap<String, scry_core::QuoteHoverPreviewCard> {
    let Some(ref thread) = sess.thread else {
        return std::collections::HashMap::new();
    };
    body.derive_quote_hover_previews(&[], |key| {
        let pid_str = key.strip_prefix("forum:")?;
        let pid = pid_str.parse::<u64>().ok()?;
        if let Some(post) = thread
            .pages
            .values()
            .flat_map(|ps| ps.iter())
            .find(|p| p.post_id == pid)
        {
            let mut header_meta = Vec::new();
            if let Some(num) = post.post_number {
                header_meta.push(format!("#{num}"));
            } else {
                header_meta.push(format!("#{}", post.post_id));
            }
            if post.created_utc > 0 {
                let ts =
                    crate::core::card_spec::format_forum_timestamp(post.created_utc, timestamp_mode);
                if !ts.is_empty() {
                    header_meta.push(ts);
                }
            }
            let body_spans: Vec<RichTextSpan<()>> = post
                .body_spans
                .iter()
                .map(|s| {
                    let mut out = s.without_link();
                    if let Some(ForumLinkTarget::JumpToPost(target_pid)) = s.link
                        && target_pid > 0
                    {
                        out.hover_preview_key = Some(format!("forum:{target_pid}"));
                    }
                    out
                })
                .collect();
            return Some(scry_core::QuoteHoverPreviewCard {
                author: post.author.clone(),
                header_meta,
                is_you: false,
                is_op: post.is_op,
                title: None,
                thumbnail_path: None,
                thumbnail_url: None,
                body_spans,
                status: scry_core::QuoteHoverPreviewStatus::Ready,
            });
        }
        Some(scry_core::QuoteHoverPreviewCard::unavailable(format!(
            "Post #{pid} — not loaded"
        )))
    })
}

fn find_card_key_by_idx<T>(node: &NestedCardNode<T>, target_idx: usize) -> Option<u64> {
    if node.card_idx == target_idx {
        return Some(node.item_key);
    }
    for c in &node.children {
        if let Some(k) = find_card_key_by_idx(c, target_idx) {
            return Some(k);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::forum::{ForumLinkTarget, ForumPost, ForumThreadPage, ForumThreadState};

    #[test]
    fn build_forum_hover_previews_resolves_loaded_and_unloaded_posts() {
        let p1 = ForumPost {
            post_id: 101,
            post_number: Some(1),
            page_number: 1,
            author: "Alice".to_string(),
            author_id: Some(1),
            author_slug: "alice".to_string(),
            author_title: None,
            is_op: true,
            created_utc: 0,
            body_spans: vec![RichTextSpan::plain("Opening post body")],
            plain_text: "Opening post body".to_string(),
            quotes: Vec::new(),
            media: Vec::new(),
            embeds: Vec::new(),
            spoilers: Vec::new(),
            reaction_summary: None,
        };
        let p2 = ForumPost {
            post_id: 102,
            post_number: Some(2),
            page_number: 1,
            author: "Bob".to_string(),
            author_id: Some(2),
            author_slug: "bob".to_string(),
            author_title: None,
            is_op: false,
            created_utc: 0,
            body_spans: vec![
                RichTextSpan::link("> Alice (#101)", ForumLinkTarget::JumpToPost(101)),
                RichTextSpan::link("> Missing (#999)", ForumLinkTarget::JumpToPost(999)),
            ],
            plain_text: String::new(),
            quotes: Vec::new(),
            media: Vec::new(),
            embeds: Vec::new(),
            spoilers: Vec::new(),
            reaction_summary: None,
        };
        let thread = ForumThreadState::from_page(ForumThreadPage {
            site_id: "demo".to_string(),
            thread_id: 1,
            slug: "demo".to_string(),
            title: "Demo".to_string(),
            prefix: None,
            subforum_id: None,
            subforum_title: None,
            current_page: 1,
            total_pages: 1,
            posts: vec![p1, p2],
            fetched_at_unix: 0,
        });
        let sess = ForumTabSession {
            thread: Some(thread),
            ..Default::default()
        };

        let core = ForumCore::new();
        let route = ForumRoute::Thread {
            site_id: "demo".to_string(),
            thread_id: 1,
            slug: "demo".to_string(),
            page: 1,
            focus_post_id: None,
        };
        let page = project_forum_page_spec(
            &core,
            1,
            &route,
            &sess,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        let map = page.hover_previews;
        let op = map.get("forum:101").expect("loaded op preview");
        assert_eq!(op.status, scry_core::QuoteHoverPreviewStatus::Ready);
        assert_eq!(op.author, "Alice");
        assert!(op.is_op);
        let missing = map.get("forum:999").expect("missing fallback");
        assert!(matches!(
            missing.status,
            scry_core::QuoteHoverPreviewStatus::Unavailable(_)
        ));
        assert!(!map.contains_key("forum:102"));
    }

    #[test]
    fn forum_empty_action_offers_refresh_when_unloaded_and_suppresses_when_filtered_empty() {
        let core = ForumCore::new();
        let tab_id: TabId = 11;
        let route = ForumRoute::SiteIndex {
            site_id: "demo".to_string(),
        };
        let mut sess = ForumTabSession::new(route.clone(), &core.settings);

        let page_unloaded = project_forum_page_spec(
            &core,
            tab_id,
            &route,
            &sess,
            false,
            scry_core::TimestampDisplayMode::SystemTime,
        );
        let act = page_unloaded.empty_action.expect("unloaded offers Refresh");
        assert_eq!(act.label, "Refresh");

        sess.listing = Some(crate::model::forum::ForumListingPage {
            site_id: "demo".to_string(),
            title: "General".to_string(),
            subforum_id: Some(1),
            threads: vec![crate::model::forum::ForumThreadSummary {
                thread_id: 10,
                slug: "hello".to_string(),
                title: "Hello world".to_string(),
                prefix: None,
                author: "Alice".to_string(),
                author_id: None,
                subforum_id: Some(1),
                subforum_title: None,
                created_utc: 0,
                last_post_utc: 0,
                last_poster: None,
                reply_count: 1,
                view_count: 5,
                is_sticky: false,
                is_locked: false,
                snippet: None,
            }],
            current_page: 1,
            total_pages: 1,
            fetched_at_unix: 0,
        });
        sess.filter_query = "zzz_no_match".to_string();

        let page_filtered = project_forum_page_spec(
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
    fn forum_projects_interleaved_link_embeds_and_honors_mode_and_privacy() {
        let mut core = ForumCore::new();
        let tab_id: TabId = 17;
        let route = ForumRoute::Thread {
            site_id: "demo".to_string(),
            thread_id: 7,
            slug: "embeds".to_string(),
            page: 1,
            focus_post_id: None,
        };
        let post = ForumPost {
            post_id: 701,
            post_number: Some(1),
            page_number: 1,
            author: "Alice".to_string(),
            author_id: Some(1),
            author_slug: "alice".to_string(),
            author_title: None,
            is_op: true,
            created_utc: 0,
            body_spans: vec![
                RichTextSpan::plain("Check out "),
                RichTextSpan::link(
                    "https://youtu.be/dQw4w9WgXcQ?t=42s",
                    ForumLinkTarget::ExternalUrl("https://youtu.be/dQw4w9WgXcQ?t=42s".into()),
                ),
                RichTextSpan::plain("\nAnd https://x.com/jack/status/20"),
            ],
            plain_text: String::new(),
            quotes: Vec::new(),
            media: Vec::new(),
            embeds: Vec::new(),
            spoilers: Vec::new(),
            reaction_summary: None,
        };
        let sess = ForumTabSession {
            thread: Some(ForumThreadState::from_page(ForumThreadPage {
                site_id: "demo".to_string(),
                thread_id: 7,
                slug: "embeds".to_string(),
                title: "Embeds".to_string(),
                prefix: None,
                subforum_id: None,
                subforum_title: None,
                current_page: 1,
                total_pages: 1,
                posts: vec![post],
                fetched_at_unix: 0,
            })),
            ..Default::default()
        };

        // Default ClickToLoad projects 2 interleaved LinkEmbeds.
        let page = project_forum_page_spec(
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
        assert_eq!(embed_count, 2);

        // Off mode suppresses LinkEmbed projection.
        core.link_embeds.set_mode(scry_core::LinkEmbedMode::Off);
        let page_off = project_forum_page_spec(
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

        // AutoLoad schedules background tasks on public tab, but ZERO tasks on PrivateTab.
        core.link_embeds.set_mode(scry_core::LinkEmbedMode::AutoLoad);
        assert!(
            core.schedule_autoload_link_embeds_for_tab(tab_id, true, &sess)
                .is_empty(),
            "PrivateTab must clamp AutoLoad -> ClickToLoad and schedule zero autoload tasks"
        );
        assert!(
            !core
                .schedule_autoload_link_embeds_for_tab(tab_id, false, &sess)
                .is_empty(),
            "Public tab in AutoLoad mode must schedule embed resolution"
        );
    }
}
