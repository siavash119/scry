//! Keyboard navigation and action dispatch (`PluginEvent::KeybindAction`) for [`super::HnCore`].

use scry_core::{
    CatalogGridDir, ListingViewMode, NavAction, ScreenshotCaptureScope, SharedStreamAction,
    StreamJumpEntry, TabId, TimestampDisplayMode,
};
use scry_runtime::plugin::{PluginCore, PluginOutcome, PluginStateRef, PluginUpdateContext};
use scry_runtime::{
    ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, StreamScreenshotIntent, StreamScrollerKind,
};

use crate::model::html::HnLinkTarget;
use crate::model::route::HnRoute;

use super::{HnCore, HnMessage, HnTabSession};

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

        match shared {
            SharedStreamAction::Next => {
                if is_catalog {
                    self.navigate_catalog_grid(
                        tab_id,
                        CatalogGridDir::Down,
                        step,
                        &mut state,
                        &mut out,
                    );
                } else {
                    self.navigate_stream(tab_id, true, step, &mut state, &mut out);
                }
            }
            SharedStreamAction::Prev => {
                if is_catalog {
                    self.navigate_catalog_grid(
                        tab_id,
                        CatalogGridDir::Up,
                        step,
                        &mut state,
                        &mut out,
                    );
                } else {
                    self.navigate_stream(tab_id, false, step, &mut state, &mut out);
                }
            }
            SharedStreamAction::NestParent => {
                if is_catalog {
                    self.navigate_catalog_grid(
                        tab_id,
                        CatalogGridDir::Left,
                        step,
                        &mut state,
                        &mut out,
                    );
                }
            }
            SharedStreamAction::NestChild => {
                if is_catalog {
                    self.navigate_catalog_grid(
                        tab_id,
                        CatalogGridDir::Right,
                        step,
                        &mut state,
                        &mut out,
                    );
                }
            }
            SharedStreamAction::Top => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    sess.stream.focused_idx = 0;
                    sess.load_more_focused = false;
                }
                out.scroll_intents.push(ScrollIntent {
                    tab_id,
                    scroller: if is_catalog {
                        StreamScrollerKind::Catalog
                    } else {
                        StreamScrollerKind::Primary
                    },
                    op: ScrollOp::SnapTop,
                });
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
                let bg =
                    matches!(shared, SharedStreamAction::OpenBackground) || ctx.modifiers.alt;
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
                return self.update(ctx, state, HnMessage::ToggleThreadViewMode(tab_id));
            }
            SharedStreamAction::Refresh => {
                return self.update(ctx, state, HnMessage::RefreshTab(tab_id));
            }
            SharedStreamAction::TogglePostNesting => {
                let cid = state.tab(tab_id).and_then(|sess| {
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    cards
                        .get(sess.stream.focused_idx)
                        .and_then(|(_, spec)| spec.comment_id)
                });
                if let Some(comment_id) = cid {
                    return self.update(
                        ctx,
                        state,
                        HnMessage::ToggleCommentCollapse { tab_id, comment_id },
                    );
                }
            }
            SharedStreamAction::ToggleRootNesting => {
                let any_collapsed = state
                    .tab(tab_id)
                    .is_some_and(|s| !s.collapsed_comments.is_empty());
                if any_collapsed {
                    return self.update(ctx, state, HnMessage::ExpandAllComments(tab_id));
                }
                return self.update(ctx, state, HnMessage::CollapseAllComments(tab_id));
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

    fn navigate_catalog_grid(
        &self,
        tab_id: TabId,
        dir: CatalogGridDir,
        step: usize,
        state: &mut PluginStateRef<'_, HnRoute, HnTabSession>,
        out: &mut PluginOutcome<HnRoute, HnMessage>,
    ) {
        let Some(sess) = state.tab_mut(tab_id) else {
            return;
        };
        let empty = std::collections::HashSet::new();
        let tiles =
            sess.project_catalog_tiles(&self.settings, TimestampDisplayMode::Relative, &empty);
        let story_count = tiles.len();
        let has_more = sess.has_more_listing();
        let total = story_count + usize::from(has_more);
        if total == 0 {
            return;
        }
        let cur_idx = if sess.load_more_focused && has_more {
            story_count
        } else {
            sess.stream.focused_idx.min(total.saturating_sub(1))
        };
        let cols = sess.catalog_cols.max(1);
        let next = scry_core::step_catalog_grid(cur_idx, total, cols, dir, false, step);
        if has_more && next >= story_count {
            sess.load_more_focused = true;
            sess.stream.focused_idx = story_count.saturating_sub(1);
        } else {
            sess.load_more_focused = false;
            sess.stream.focused_idx = next;
        }
        let is_down = matches!(dir, CatalogGridDir::Down | CatalogGridDir::Right);
        if let Some((_, tile)) = tiles.get(next) {
            out.scroll_intents.push(ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Catalog,
                op: ScrollOp::AlignItem {
                    item_key: tile.item_key,
                    sub_path: None,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::FocusStep { is_down },
                },
            });
        }
    }
}
