//! Keyboard navigation and action dispatch (`PluginEvent::KeybindAction`) for [`super::HnCore`].

use scry_core::{
    ListingViewMode, NavAction, ScreenshotCaptureScope, SharedStreamAction, StreamJumpEntry, TabId,
    TimestampDisplayMode,
};
use scry_plugin_sdk::plugin::{PluginCore, PluginOutcome, PluginStateRef, PluginUpdateContext};
use scry_plugin_sdk::{
    CatalogNavContext, CatalogNavOutcome, ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot,
    StreamScreenshotIntent, StreamScrollerKind, dispatch_catalog_action,
};

use crate::model::html::HnLinkTarget;
use crate::model::route::HnRoute;
use crate::model::settings::HnThreadViewMode;

use super::{HnCore, HnMessage, HnTabSession, hn_card_stream_key};

fn align_card_intent(tab_id: TabId, item_key: u64, mode: ScrollAlignMode) -> ScrollIntent {
    ScrollIntent {
        tab_id,
        scroller: StreamScrollerKind::Primary,
        op: ScrollOp::AlignItem {
            item_key,
            sub_path: None,
            slot: ScrollSlot::Card,
            mode,
        },
    }
}

impl HnCore {
    pub(super) fn handle_keybind_action(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, HnRoute, HnTabSession>,
        action_id: &str,
        count: Option<u32>,
    ) -> PluginOutcome<HnRoute, HnMessage> {
        let mut out = PluginOutcome::none();
        let Some(tab_id) = ctx.active_tab else {
            return out;
        };
        let step = count.unwrap_or(1).max(1) as usize;

        // 1. Plugin-specific HN actions
        match action_id {
            "toggle_thread_mode" => {
                return self.update(ctx, state, HnMessage::ToggleThreadViewMode(tab_id));
            }
            "load_more_listing" => {
                return self.update(ctx, state, HnMessage::LoadMoreListing(tab_id));
            }
            "cycle_sort" => {
                let route_sort = state.tab(tab_id).map(|s| (s.route.clone(), s.thread_sort));
                match route_sort {
                    Some((HnRoute::Item { .. }, cur)) => {
                        return self.update(
                            ctx,
                            state,
                            HnMessage::SelectThreadSort {
                                tab_id,
                                sort: cur.cycle(),
                            },
                        );
                    }
                    Some((HnRoute::Search { sort, .. }, _)) => {
                        return self.update(
                            ctx,
                            state,
                            HnMessage::SelectSearchSort {
                                tab_id,
                                sort: sort.cycle(),
                            },
                        );
                    }
                    _ => {}
                }
                return out;
            }
            "open_external_url" => {
                return self.open_focused_external_url(ctx, state, tab_id);
            }
            _ => {}
        }

        // 2. Canonical SharedStreamAction dispatch
        let Some(shared) = SharedStreamAction::from_action_id(action_id) else {
            return out;
        };

        let is_catalog = state.tab(tab_id).is_some_and(|s| {
            s.route.is_listing()
                && s.effective_listing_view_mode(&self.settings) == ListingViewMode::Catalog
        });

        if is_catalog
            && let Some(sess) = state.tab_mut(tab_id)
        {
            let empty = std::collections::HashSet::new();
            let tiles =
                sess.project_catalog_tiles(&self.settings, TimestampDisplayMode::Relative, &empty);
            let tile_keys: Vec<u64> = tiles.iter().map(|(_, t)| t.item_key).collect();
            let has_more = sess.has_more_listing();
            let default_nav_mode = self
                .settings
                .effective_card_layout(self.global_card_layout)
                .catalog_navigation_mode;
            match dispatch_catalog_action(
                &mut sess.stream,
                &mut sess.load_more_focused,
                &mut sess.listing_view_mode_override,
                &mut sess.catalog_navigation_mode_override,
                shared,
                CatalogNavContext {
                    tab_id,
                    item_keys: &tile_keys,
                    has_more,
                    window_width: ctx.window_size.width,
                    default_nav_mode,
                    fallback_cols: sess.catalog_cols,
                    count,
                },
            ) {
                CatalogNavOutcome::Handled(intent) => {
                    if let Some(i) = intent {
                        out.scroll_intents.push(i);
                    }
                    return out;
                }
                CatalogNavOutcome::Unhandled => {}
            }
        }

        match shared {
            SharedStreamAction::Next => {
                self.navigate_stream(tab_id, true, step, &mut state, &mut out);
            }
            SharedStreamAction::Prev => {
                self.navigate_stream(tab_id, false, step, &mut state, &mut out);
            }
            SharedStreamAction::NestParent => {
                self.focus_parent_comment(tab_id, &mut state, &mut out);
            }
            SharedStreamAction::NestChild => {
                self.focus_or_expand_child_comment(tab_id, &mut state, &mut out);
            }
            SharedStreamAction::ToggleCatalogNavigationMode => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    let next = sess
                        .effective_catalog_navigation_mode(&self.settings, self.global_card_layout)
                        .toggle();
                    sess.catalog_navigation_mode_override = Some(next);
                }
            }
            SharedStreamAction::NestRoot => {
                self.focus_root_comment(tab_id, &mut state, &mut out);
            }
            SharedStreamAction::NestExpandSubtree => {
                self.expand_full_subtree_at_focused(tab_id, &mut state, &mut out);
            }
            SharedStreamAction::NextNested => {
                self.step_nested_sibling(tab_id, true, step, &mut state, &mut out);
            }
            SharedStreamAction::PrevNested => {
                self.step_nested_sibling(tab_id, false, step, &mut state, &mut out);
            }
            SharedStreamAction::CloseNested => {
                self.close_nested_at_focused(tab_id, &mut state, &mut out);
            }
            SharedStreamAction::JumpToNestedPost => {
                let target_cid = state.tab(tab_id).and_then(|sess| {
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    let (_, spec) = cards.get(sess.stream.focused_idx)?;
                    spec.is_inline_nested.then_some(spec.comment_id).flatten()
                });
                if let Some(cid) = target_cid {
                    self.jump_to_comment_in_tab(tab_id, cid, &mut state, &mut out);
                }
            }
            SharedStreamAction::Top => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    let cur_key = cards
                        .get(sess.stream.focused_idx)
                        .map(|(k, _)| *k)
                        .unwrap_or(0);
                    sess.stream.jump_list.record_jump(scry_core::StreamJumpEntry {
                        item_key: cur_key,
                        sub_key: None,
                        scroll_y: sess.stream.scroll_y,
                    });
                    let target_idx = count
                        .map(|c| (c as usize).saturating_sub(1).min(cards.len().saturating_sub(1)))
                        .unwrap_or(0);
                    sess.stream.focused_idx = target_idx;
                    sess.load_more_focused = false;
                    let scroller = if is_catalog {
                        StreamScrollerKind::Catalog
                    } else {
                        StreamScrollerKind::Primary
                    };
                    if let Some((target_key, _)) = (target_idx > 0).then(|| cards.get(target_idx)).flatten() {
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller,
                            op: ScrollOp::AlignItem {
                                item_key: *target_key,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top: true },
                            },
                        });
                    } else {
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller,
                            op: ScrollOp::SnapTop,
                        });
                    }
                }
            }
            SharedStreamAction::Bottom => {
                let len = state
                    .tab(tab_id)
                    .map(|s| {
                        if is_catalog {
                            let empty = std::collections::HashSet::new();
                            s.project_catalog_tiles(
                                &self.settings,
                                TimestampDisplayMode::Relative,
                                &empty,
                            )
                            .len()
                        } else {
                            s.project_cards(
                                &self.settings,
                                self.global_card_layout,
                                TimestampDisplayMode::Relative,
                            )
                            .len()
                        }
                    })
                    .unwrap_or(0);
                if let Some(sess) = state.tab_mut(tab_id) {
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    let cur_key = cards
                        .get(sess.stream.focused_idx)
                        .map(|(k, _)| *k)
                        .unwrap_or(0);
                    sess.stream.jump_list.record_jump(scry_core::StreamJumpEntry {
                        item_key: cur_key,
                        sub_key: None,
                        scroll_y: sess.stream.scroll_y,
                    });
                    if let Some(c) = count {
                        let target_idx = (c as usize).saturating_sub(1).min(len.saturating_sub(1));
                        sess.stream.focused_idx = target_idx;
                        sess.load_more_focused = false;
                        if let Some((target_key, _)) = cards.get(target_idx) {
                            out.scroll_intents.push(ScrollIntent {
                                tab_id,
                                scroller: if is_catalog {
                                    StreamScrollerKind::Catalog
                                } else {
                                    StreamScrollerKind::Primary
                                },
                                op: ScrollOp::AlignItem {
                                    item_key: *target_key,
                                    sub_path: None,
                                    slot: ScrollSlot::Card,
                                    mode: ScrollAlignMode::AlignEdge { align_top: true },
                                },
                            });
                            return out;
                        }
                    }
                    if is_catalog && sess.has_more_listing() {
                        sess.load_more_focused = true;
                        sess.stream.focused_idx = len.saturating_sub(1);
                    } else {
                        sess.load_more_focused = false;
                        sess.stream.focused_idx = len.saturating_sub(1);
                    }
                }
                out.scroll_intents.push(ScrollIntent {
                    tab_id,
                    scroller: if is_catalog {
                        StreamScrollerKind::Catalog
                    } else {
                        StreamScrollerKind::Primary
                    },
                    op: ScrollOp::SnapBottom,
                });
            }
            SharedStreamAction::AlignTop | SharedStreamAction::AlignBottom => {
                let align_top = matches!(shared, SharedStreamAction::AlignTop);
                if let Some(sess) = state.tab(tab_id) {
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    if let Some((key, _)) = cards.get(sess.stream.focused_idx) {
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: if is_catalog {
                                StreamScrollerKind::Catalog
                            } else {
                                StreamScrollerKind::Primary
                            },
                            op: ScrollOp::AlignItem {
                                item_key: *key,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top },
                            },
                        });
                    }
                }
            }
            SharedStreamAction::ScrollDown | SharedStreamAction::PageDown => {
                let vp_h = state
                    .tab(tab_id)
                    .map(|s| s.stream.viewport_height)
                    .unwrap_or(600.0);
                let delta = if matches!(shared, SharedStreamAction::PageDown) {
                    scry_core::stream_page_scroll_delta(vp_h) * (step as f32)
                } else {
                    120.0 * (step as f32)
                };
                out.scroll_intents.push(ScrollIntent {
                    tab_id,
                    scroller: if is_catalog {
                        StreamScrollerKind::Catalog
                    } else {
                        StreamScrollerKind::Primary
                    },
                    op: ScrollOp::ScrollBy(delta),
                });
            }
            SharedStreamAction::ScrollUp | SharedStreamAction::PageUp => {
                let vp_h = state
                    .tab(tab_id)
                    .map(|s| s.stream.viewport_height)
                    .unwrap_or(600.0);
                let delta = if matches!(shared, SharedStreamAction::PageUp) {
                    scry_core::stream_page_scroll_delta(vp_h) * (step as f32)
                } else {
                    120.0 * (step as f32)
                };
                out.scroll_intents.push(ScrollIntent {
                    tab_id,
                    scroller: if is_catalog {
                        StreamScrollerKind::Catalog
                    } else {
                        StreamScrollerKind::Primary
                    },
                    op: ScrollOp::ScrollBy(-delta),
                });
            }
            SharedStreamAction::Activate | SharedStreamAction::OpenBackground => {
                let bg = matches!(shared, SharedStreamAction::OpenBackground);
                if state.tab(tab_id).is_some_and(|s| s.load_more_focused) {
                    return self.update(ctx, state, HnMessage::LoadMoreListing(tab_id));
                }
                let target_route = state.tab(tab_id).and_then(|sess| {
                    if is_catalog {
                        let empty = std::collections::HashSet::new();
                        let tiles = sess.project_catalog_tiles(
                            &self.settings,
                            TimestampDisplayMode::Relative,
                            &empty,
                        );
                        tiles.get(sess.stream.focused_idx).map(|(r, _)| r.clone())
                    } else {
                        let cards = sess.project_cards(
                            &self.settings,
                            self.global_card_layout,
                            TimestampDisplayMode::Relative,
                        );
                        let (_, spec) = cards.get(sess.stream.focused_idx)?;
                        if spec.is_filtered_stub {
                            return None;
                        }
                        spec.story_id.map(|id| HnRoute::Item { id })
                    }
                });
                if let Some(route) = target_route {
                    let title = route.display_title();
                    out.nav_actions.push((
                        Some(tab_id),
                        if bg {
                            NavAction::OpenBackground { route, title }
                        } else {
                            NavAction::OpenNew { route, title }
                        },
                    ));
                }
            }
            SharedStreamAction::OpenInBrowser => {
                return self.open_focused_external_url(ctx, state, tab_id);
            }
            SharedStreamAction::ToggleCatalog => {
                return self.update(ctx, state, HnMessage::ToggleListingViewMode(tab_id));
            }
            SharedStreamAction::Refresh => {
                return self.update(ctx, state, HnMessage::RefreshTab(tab_id));
            }
            SharedStreamAction::TogglePostNesting | SharedStreamAction::ToggleRootNesting => {
                let toggle_root = shared == SharedStreamAction::ToggleRootNesting;
                let is_flat = state.tab(tab_id).is_some_and(|sess| {
                    sess.thread.is_some()
                        && sess.effective_thread_view_mode(&self.settings) == HnThreadViewMode::Flat
                });

                if is_flat {
                    let flat_target = state.tab(tab_id).and_then(|sess| {
                        sess.thread.as_ref()?;
                        if sess.selected_only_filter {
                            return None;
                        }
                        let cards = sess.project_cards(
                            &self.settings,
                            self.global_card_layout,
                            TimestampDisplayMode::Relative,
                        );
                        let (_, spec) = cards.get(sess.stream.focused_idx)?;
                        if spec.is_story_card {
                            Some(None)
                        } else if !spec.flat_path.is_empty() {
                            let target_path = if toggle_root {
                                vec![spec.flat_path[0]]
                            } else {
                                spec.flat_path.clone()
                            };
                            Some(Some(target_path))
                        } else {
                            None
                        }
                    });
                    match flat_target {
                        Some(None) => {
                            if let Some(sess) = state.tab_mut(tab_id) {
                                let expanded_all = sess.toggle_all_flat_replies(&self.settings);
                                if let Some(ref tree) = sess.thread {
                                    let root_key =
                                        hn_card_stream_key(&format!("story:{}", tree.story.id));
                                    let cards = sess.project_cards(
                                        &self.settings,
                                        self.global_card_layout,
                                        TimestampDisplayMode::Relative,
                                    );
                                    if let Some(idx) =
                                        cards.iter().position(|(k, _)| *k == root_key)
                                    {
                                        sess.stream.focused_idx = idx;
                                    }
                                    out.scroll_intents.push(align_card_intent(
                                        tab_id,
                                        root_key,
                                        if expanded_all {
                                            ScrollAlignMode::ExpandedCard
                                        } else {
                                            ScrollAlignMode::CollapsedCard
                                        },
                                    ));
                                }
                            }
                        }
                        Some(Some(path)) => {
                            return self.update(
                                ctx,
                                state,
                                HnMessage::ToggleFlatReplies { tab_id, path },
                            );
                        }
                        None => {}
                    }
                    return out;
                }

                // Threaded mode:
                // `c` on OP toggles collapse of all top-level comments; on a comment toggles that comment.
                // `C` on OP toggles collapse of all top-level comments; on a comment toggles its root comment.
                let threaded_target = state.tab(tab_id).and_then(|sess| {
                    sess.thread.as_ref()?;
                    if sess.selected_only_filter {
                        return None;
                    }
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    let (_, spec) = cards.get(sess.stream.focused_idx)?;
                    if spec.is_story_card {
                        Some(None)
                    } else if toggle_root {
                        spec.root_comment_id.or(spec.comment_id).map(Some)
                    } else {
                        spec.comment_id.map(Some)
                    }
                });
                match threaded_target {
                    Some(None) => {
                        let any_collapsed = state
                            .tab(tab_id)
                            .is_some_and(|s| !s.collapsed_comments.is_empty());
                        if any_collapsed {
                            return self.update(ctx, state, HnMessage::ExpandAllComments(tab_id));
                        }
                        return self.update(ctx, state, HnMessage::CollapseAllComments(tab_id));
                    }
                    Some(Some(comment_id)) => {
                        return self.update(
                            ctx,
                            state,
                            HnMessage::ToggleCommentCollapse { tab_id, comment_id },
                        );
                    }
                    None => {}
                }
            }
            SharedStreamAction::JumpBack => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    let cur = cards
                        .get(sess.stream.focused_idx)
                        .map(|(k, _)| StreamJumpEntry::root(*k, sess.stream.scroll_y))
                        .unwrap_or_else(|| StreamJumpEntry::root(0, sess.stream.scroll_y));
                    if let Some(prev) = sess.stream.jump_list.jump_backward(cur)
                        && let Some(idx) = cards.iter().position(|(k, _)| *k == prev.item_key)
                    {
                        sess.stream.focused_idx = idx;
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: prev.item_key,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top: true },
                            },
                        });
                    }
                }
            }
            SharedStreamAction::JumpForward => {
                if let Some(sess) = state.tab_mut(tab_id)
                    && let Some(next) = sess.stream.jump_list.jump_forward()
                {
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    if let Some(idx) = cards.iter().position(|(k, _)| *k == next.item_key) {
                        sess.stream.focused_idx = idx;
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: next.item_key,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top: true },
                            },
                        });
                    }
                }
            }
            SharedStreamAction::ToggleSelection => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    if let Some((key, _)) = cards.get(sess.stream.focused_idx) {
                        sess.stream.selection.toggle(*key);
                        if sess.stream.selection.is_empty() {
                            sess.selected_only_filter = false;
                        }
                    }
                }
            }
            SharedStreamAction::CopyUrl => {
                if let Some(sess) = state.tab(tab_id) {
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    let url = cards
                        .get(sess.stream.focused_idx)
                        .and_then(|(_, spec)| spec.item_url())
                        .unwrap_or_else(|| sess.route.canonical_url());
                    out.clipboard_write = Some(scry_plugin_sdk::ClipboardPayload::Text(url));
                    out.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::success("Copied link to clipboard"),
                        None,
                    );
                }
            }
            SharedStreamAction::CopyText => {
                if let Some(sess) = state.tab(tab_id) {
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    if let Some((_, spec)) = cards.get(sess.stream.focused_idx) {
                        let text = spec.copyable_text();
                        if !text.is_empty() {
                            out.clipboard_write =
                                Some(scry_plugin_sdk::ClipboardPayload::Text(text));
                            out.push_tab_toast(
                                tab_id,
                                scry_core::TabToast::success("Copied text to clipboard"),
                                None,
                            );
                        }
                    }
                }
            }
            SharedStreamAction::OpenPrivate | SharedStreamAction::OpenPrivateBackground => {
                let background = matches!(shared, SharedStreamAction::OpenPrivateBackground);
                if let Some(sess) = state.tab(tab_id) {
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    if let Some((_, spec)) = cards.get(sess.stream.focused_idx)
                        && let Some(route) = spec.item_route()
                    {
                        let title = self.route_meta(&route).default_title;
                        let nav = if background {
                            scry_core::NavAction::OpenBackground { title, route }
                        } else {
                            scry_core::NavAction::OpenNew { title, route }
                        };
                        return PluginOutcome::none().with_private_nav(Some(tab_id), nav);
                    }
                }
            }
            SharedStreamAction::ClearSelection => {
                return self.update(ctx, state, HnMessage::ClearSelection(tab_id));
            }
            SharedStreamAction::ToggleSelectedOnly => {
                return self.update(ctx, state, HnMessage::ToggleSelectedOnly(tab_id));
            }
            SharedStreamAction::ScreenshotSelected => {
                out.stream_screenshot_intents
                    .push(StreamScreenshotIntent::Capture {
                        tab_id,
                        scope: ScreenshotCaptureScope::SelectedOrFocused,
                    });
            }
            SharedStreamAction::ScreenshotStream => {
                out.stream_screenshot_intents
                    .push(StreamScreenshotIntent::Capture {
                        tab_id,
                        scope: ScreenshotCaptureScope::FullStream,
                    });
            }
            SharedStreamAction::ScreenshotSaveAs => {
                out.stream_screenshot_intents
                    .push(StreamScreenshotIntent::SaveAs { tab_id });
            }
            SharedStreamAction::ToggleArchiveThread => {
                return self.update(ctx, state, HnMessage::ToggleArchiveThread(tab_id));
            }
            _ => {}
        }

        out
    }

    fn open_focused_external_url(
        &mut self,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, HnRoute, HnTabSession>,
        tab_id: TabId,
    ) -> PluginOutcome<HnRoute, HnMessage> {
        let ext = state.tab(tab_id).and_then(|sess| {
            if sess.load_more_focused {
                return None;
            }
            let is_catalog = sess.route.is_listing()
                && sess.effective_listing_view_mode(&self.settings) == ListingViewMode::Catalog;
            if is_catalog {
                let empty = std::collections::HashSet::new();
                let tiles = sess.project_catalog_tiles(
                    &self.settings,
                    TimestampDisplayMode::Relative,
                    &empty,
                );
                let (HnRoute::Item { id }, _) = tiles.get(sess.stream.focused_idx)? else {
                    return None;
                };
                sess.listing
                    .as_ref()?
                    .stories
                    .iter()
                    .find(|s| s.id == *id)
                    .and_then(|s| s.external_url().map(str::to_string))
            } else {
                let cards = sess.project_cards(
                    &self.settings,
                    self.global_card_layout,
                    TimestampDisplayMode::Relative,
                );
                cards
                    .get(sess.stream.focused_idx)
                    .and_then(|(_, spec)| spec.external_url.clone())
            }
        });
        if let Some(url) = ext {
            return self.update(
                ctx,
                state,
                HnMessage::OpenLink {
                    tab_id,
                    target: HnLinkTarget::ExternalUrl(url),
                    background: false,
                    force_external: false,
                },
            );
        }
        PluginOutcome::none()
    }

    fn focus_parent_comment(
        &self,
        tab_id: TabId,
        state: &mut PluginStateRef<'_, HnRoute, HnTabSession>,
        out: &mut PluginOutcome<HnRoute, HnMessage>,
    ) {
        let Some(sess) = state.tab_mut(tab_id) else {
            return;
        };
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        let Some((_, spec)) = cards.get(sess.stream.focused_idx) else {
            return;
        };
        let target_key = if spec.flat_path.len() > 1 {
            let parent_path = &spec.flat_path[..spec.flat_path.len() - 1];
            Some(hn_card_stream_key(&HnTabSession::flat_card_key_for_path(
                parent_path,
            )))
        } else if spec.nesting_depth > 0 {
            // Threaded mode: walk backward to first card with depth < spec.nesting_depth
            let cur_depth = spec.nesting_depth;
            cards[..sess.stream.focused_idx]
                .iter()
                .rev()
                .find(|(_, c)| c.nesting_depth < cur_depth)
                .map(|(k, _)| *k)
        } else {
            None
        };
        if let Some(key) = target_key
            && let Some(idx) = cards.iter().position(|(k, _)| *k == key)
        {
            sess.stream.focused_idx = idx;
            out.scroll_intents.push(ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Primary,
                op: ScrollOp::AlignItem {
                    item_key: key,
                    sub_path: None,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::FocusStep { is_down: false },
                },
            });
        }
    }

    fn focus_or_expand_child_comment(
        &self,
        tab_id: TabId,
        state: &mut PluginStateRef<'_, HnRoute, HnTabSession>,
        out: &mut PluginOutcome<HnRoute, HnMessage>,
    ) {
        let Some(sess) = state.tab_mut(tab_id) else {
            return;
        };
        let is_flat = sess.thread.is_some()
            && sess.effective_thread_view_mode(&self.settings) == HnThreadViewMode::Flat;
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        let Some((_, spec)) = cards.get(sess.stream.focused_idx) else {
            return;
        };
        if is_flat {
            if spec.flat_path.is_empty() || sess.selected_only_filter {
                return;
            }
            let path = spec.flat_path.clone();
            if !sess.flat_expanded_replies.contains(&path)
                && !sess.toggle_flat_replies_at_path(path.clone(), &self.settings)
            {
                return;
            }
            let updated_cards = sess.project_cards(
                &self.settings,
                self.global_card_layout,
                TimestampDisplayMode::Relative,
            );
            let parent_key = hn_card_stream_key(&HnTabSession::flat_card_key_for_path(&path));
            if let Some(p_idx) = updated_cards.iter().position(|(k, _)| *k == parent_key)
                && let Some((child_key, child_spec)) = updated_cards.get(p_idx + 1)
                && child_spec.flat_path.len() == path.len() + 1
                && child_spec.flat_path.starts_with(&path)
            {
                sess.stream.focused_idx = p_idx + 1;
                out.scroll_intents.push(ScrollIntent {
                    tab_id,
                    scroller: StreamScrollerKind::Primary,
                    op: ScrollOp::AlignItem {
                        item_key: *child_key,
                        sub_path: None,
                        slot: ScrollSlot::Card,
                        mode: ScrollAlignMode::FocusStep { is_down: true },
                    },
                });
            }
        } else if !sess.selected_only_filter
            && let Some(cid) = spec.comment_id
        {
            let cur_depth = spec.nesting_depth;
            let uncollapsed = sess.collapsed_comments.remove(&cid);
            let target_cards = if uncollapsed {
                sess.project_cards(
                    &self.settings,
                    self.global_card_layout,
                    TimestampDisplayMode::Relative,
                )
            } else {
                cards
            };
            let cur_idx = sess.stream.focused_idx;
            if let Some((next_key, next_spec)) = target_cards.get(cur_idx + 1)
                && next_spec.nesting_depth > cur_depth
            {
                sess.stream.focused_idx = cur_idx + 1;
                out.scroll_intents.push(align_card_intent(
                    tab_id,
                    *next_key,
                    ScrollAlignMode::FocusStep { is_down: true },
                ));
            }
        }
    }

    fn focus_root_comment(
        &self,
        tab_id: TabId,
        state: &mut PluginStateRef<'_, HnRoute, HnTabSession>,
        out: &mut PluginOutcome<HnRoute, HnMessage>,
    ) {
        let Some(sess) = state.tab_mut(tab_id) else {
            return;
        };
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        let Some((_, spec)) = cards.get(sess.stream.focused_idx) else {
            return;
        };
        let root_id = if !spec.flat_path.is_empty() {
            Some(spec.flat_path[0])
        } else {
            spec.root_comment_id
        };
        if let Some(rid) = root_id {
            let root_key = hn_card_stream_key(&format!("comment:{rid}"));
            if let Some(idx) = cards.iter().position(|(k, _)| *k == root_key) {
                sess.stream.focused_idx = idx;
                out.scroll_intents.push(ScrollIntent {
                    tab_id,
                    scroller: StreamScrollerKind::Primary,
                    op: ScrollOp::AlignItem {
                        item_key: root_key,
                        sub_path: None,
                        slot: ScrollSlot::Card,
                        mode: ScrollAlignMode::FocusStep { is_down: false },
                    },
                });
            }
        }
    }

    fn expand_full_subtree_at_focused(
        &self,
        tab_id: TabId,
        state: &mut PluginStateRef<'_, HnRoute, HnTabSession>,
        out: &mut PluginOutcome<HnRoute, HnMessage>,
    ) {
        let Some(sess) = state.tab_mut(tab_id) else {
            return;
        };
        if sess.selected_only_filter || sess.thread.is_none() {
            return;
        }
        let is_flat = sess.effective_thread_view_mode(&self.settings) == HnThreadViewMode::Flat;
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        let Some((cur_key, spec)) = cards.get(sess.stream.focused_idx) else {
            return;
        };
        let cur_key = *cur_key;
        if is_flat {
            if !spec.flat_path.is_empty() {
                let path = spec.flat_path.clone();
                let expanded = sess.expand_full_flat_subtree_at_path(path, &self.settings);
                if expanded > 0 {
                    out.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::AlignItem {
                            item_key: cur_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::ExpandedCard,
                        },
                    });
                }
            }
        } else if let Some(cid) = spec.comment_id {
            if sess.expand_threaded_subtree(cid) {
                out.scroll_intents.push(align_card_intent(
                    tab_id,
                    cur_key,
                    ScrollAlignMode::ExpandedCard,
                ));
            }
        } else if spec.is_story_card && !sess.collapsed_comments.is_empty() {
            sess.collapsed_comments.clear();
            out.scroll_intents.push(align_card_intent(
                tab_id,
                cur_key,
                ScrollAlignMode::ExpandedCard,
            ));
        }
    }

    fn step_nested_sibling(
        &self,
        tab_id: TabId,
        is_down: bool,
        step: usize,
        state: &mut PluginStateRef<'_, HnRoute, HnTabSession>,
        out: &mut PluginOutcome<HnRoute, HnMessage>,
    ) {
        let Some(sess) = state.tab_mut(tab_id) else {
            return;
        };
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        if cards.is_empty() {
            return;
        }
        let cur = sess.stream.focused_idx.min(cards.len() - 1);
        let nested_indices: Vec<usize> = cards
            .iter()
            .enumerate()
            .filter(|(_, (_, s))| s.is_inline_nested || s.nesting_depth > 0)
            .map(|(i, _)| i)
            .collect();
        if nested_indices.is_empty() {
            return;
        }
        let target_idx = if is_down {
            nested_indices
                .iter()
                .copied()
                .filter(|&i| i > cur)
                .nth(step.saturating_sub(1))
                .or_else(|| nested_indices.last().copied())
        } else {
            nested_indices
                .iter()
                .copied()
                .filter(|&i| i < cur)
                .rev()
                .nth(step.saturating_sub(1))
                .or_else(|| nested_indices.first().copied())
        };
        if let Some(idx) = target_idx {
            sess.stream.focused_idx = idx;
            let key = cards[idx].0;
            out.scroll_intents.push(ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Primary,
                op: ScrollOp::AlignItem {
                    item_key: key,
                    sub_path: None,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::FocusStep { is_down },
                },
            });
        }
    }

    fn close_nested_at_focused(
        &self,
        tab_id: TabId,
        state: &mut PluginStateRef<'_, HnRoute, HnTabSession>,
        out: &mut PluginOutcome<HnRoute, HnMessage>,
    ) {
        let Some(sess) = state.tab_mut(tab_id) else {
            return;
        };
        let is_flat = sess.thread.is_some()
            && sess.effective_thread_view_mode(&self.settings) == HnThreadViewMode::Flat;
        if !is_flat || sess.selected_only_filter {
            return;
        }
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        let Some((_, spec)) = cards.get(sess.stream.focused_idx) else {
            return;
        };
        if spec.flat_path.is_empty() {
            return;
        }
        let close_path = if spec.flat_path.len() > 1 {
            spec.flat_path[..spec.flat_path.len() - 1].to_vec()
        } else if sess.flat_expanded_replies.contains(&spec.flat_path) {
            spec.flat_path.clone()
        } else {
            return;
        };
        let _ = sess.toggle_flat_replies_at_path(close_path.clone(), &self.settings);
        let target_key = hn_card_stream_key(&HnTabSession::flat_card_key_for_path(&close_path));
        let updated = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        if let Some(idx) = updated.iter().position(|(k, _)| *k == target_key) {
            sess.stream.focused_idx = idx;
        }
        out.scroll_intents.push(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: target_key,
                sub_path: None,
                slot: ScrollSlot::Card,
                mode: ScrollAlignMode::CollapsedCard,
            },
        });
    }

    fn navigate_stream(
        &self,
        tab_id: TabId,
        is_down: bool,
        step: usize,
        state: &mut PluginStateRef<'_, HnRoute, HnTabSession>,
        out: &mut PluginOutcome<HnRoute, HnMessage>,
    ) {
        let Some(sess) = state.tab_mut(tab_id) else {
            return;
        };
        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        if cards.is_empty() {
            return;
        }
        let max_idx = cards.len().saturating_sub(1);
        if is_down {
            sess.stream.focused_idx = sess.stream.focused_idx.saturating_add(step).min(max_idx);
        } else {
            sess.stream.focused_idx = sess.stream.focused_idx.saturating_sub(step);
        }
        if let Some((key, _)) = cards.get(sess.stream.focused_idx) {
            out.scroll_intents.push(ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Primary,
                op: ScrollOp::AlignItem {
                    item_key: *key,
                    sub_path: None,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::FocusStep { is_down },
                },
            });
        }
    }
}
