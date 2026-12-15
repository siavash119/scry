//! Declarative keybinding specifications and action dispatch for `ForumPlugin`.

use std::collections::HashSet;

use scry_core::{
    CardMediaTileKind, CatalogGridDir, KeybindScope, ListingViewMode, MediaKey, PluginKeybindSpec,
    ScreenshotCaptureScope, SharedStreamAction, TimestampDisplayMode,
};
use scry_runtime::plugin::{
    CrossUrlMode, CrossUrlRequest, PluginCore, PluginOutcome, PluginStateRef, PluginUpdateContext,
};
use scry_runtime::{
    MediaLightboxItem, MediaLightboxRequest, ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot,
    StreamScreenshotIntent, StreamScrollerKind,
};

use super::{ForumCore, ForumMessage, ForumTabSession};
use crate::model::route::ForumRoute;

pub const ACTION_NEXT_PAGE: &str = "forum_next_page";
pub const ACTION_PREV_PAGE: &str = "forum_prev_page";
pub const ACTION_ARCHIVE_ALL_PAGES: &str = "forum_archive_all_pages";

pub fn default_forum_keybind_specs() -> Vec<PluginKeybindSpec> {
    let make = |action_id: &str, label: &str, seq: &str| PluginKeybindSpec {
        action_id: action_id.to_string(),
        label: label.to_string(),
        default_sequences: vec![seq.to_string()],
        allow_while_input_focused: false,
        category: Some("Forums".to_string()),
        scope: KeybindScope::Tab,
    };
    vec![
        make(ACTION_NEXT_PAGE, "Next Forum Page", "]"),
        make(ACTION_PREV_PAGE, "Previous Forum Page", "["),
        make(ACTION_ARCHIVE_ALL_PAGES, "Archive All Thread Pages", "gA"),
    ]
}

impl ForumCore {
    pub fn handle_keybind_action(
        &mut self,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, ForumRoute, ForumTabSession>,
        action_id: &str,
        count: Option<u32>,
    ) -> PluginOutcome<ForumRoute, ForumMessage> {
        let mut outcome = PluginOutcome::none();
        let Some(tab_id) = ctx.active_tab else {
            return outcome;
        };
        let step = count.unwrap_or(1).max(1) as usize;

        match action_id {
            ACTION_NEXT_PAGE => {
                return self.update(ctx, state, ForumMessage::LoadNextPage(tab_id));
            }
            ACTION_PREV_PAGE => {
                return self.update(ctx, state, ForumMessage::LoadPrevPage(tab_id));
            }
            ACTION_ARCHIVE_ALL_PAGES => {
                return self.update(ctx, state, ForumMessage::ArchiveAllPages(tab_id));
            }
            _ => {}
        }

        let Some(action) = SharedStreamAction::from_action_id(action_id) else {
            return outcome;
        };

        let is_private = state.topology.is_tab_private(tab_id);
        let Some(sess) = state.tabs.get_mut(tab_id) else {
            return outcome;
        };

        let is_catalog = sess.route.is_listing()
            && sess.effective_listing_view_mode(&self.settings) == ListingViewMode::Catalog;
        if is_catalog {
            let empty = HashSet::new();
            let tiles = sess.project_catalog_tiles(
                &self.settings,
                TimestampDisplayMode::Relative,
                &empty,
            );
            let has_more = sess.has_more_listing();
            let total = tiles.len().saturating_add(usize::from(has_more));
            let grid_nav_2d = sess
                .effective_catalog_navigation_mode(&self.settings, self.global_card_layout)
                .is_2d();
            let raw_vp_w = if sess.stream.viewport_width >= 200.0 {
                sess.stream.viewport_width
            } else {
                ctx.window_size.width
            };
            let cols = if raw_vp_w >= 200.0 {
                let grid_w = (raw_vp_w - 2.0 * scry_core::GRID_VIEWPORT_PADDING)
                    .max(scry_core::CATALOG_CARD_OUTER_WIDTH);
                scry_core::compute_uniform_grid_columns(
                    grid_w,
                    scry_core::CATALOG_CARD_OUTER_WIDTH,
                    scry_core::GRID_CARD_GAP,
                )
            } else {
                sess.catalog_cols.max(1)
            };
            let step_grid = |dir: CatalogGridDir,
                             sess: &mut ForumTabSession,
                             outcome: &mut PluginOutcome<ForumRoute, ForumMessage>| {
                if total == 0 {
                    return;
                }
                let cur = if sess.load_more_focused && has_more {
                    tiles.len()
                } else {
                    sess.stream.focused_idx.min(tiles.len().saturating_sub(1))
                };
                let next = scry_core::step_catalog_grid(cur, total, cols, dir, grid_nav_2d, step);
                sess.load_more_focused = has_more && next == tiles.len();
                if !sess.load_more_focused {
                    sess.stream.focused_idx = next;
                }
                if sess.load_more_focused {
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Catalog,
                        op: ScrollOp::SnapBottom,
                    });
                } else if let Some((_, tile)) = tiles.get(sess.stream.focused_idx) {
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Catalog,
                        op: ScrollOp::AlignItem {
                            item_key: tile.item_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::FocusStep {
                                is_down: matches!(
                                    dir,
                                    CatalogGridDir::Down | CatalogGridDir::Right
                                ),
                            },
                        },
                    });
                }
            };

            match action {
                SharedStreamAction::Next => step_grid(CatalogGridDir::Down, sess, &mut outcome),
                SharedStreamAction::Prev => step_grid(CatalogGridDir::Up, sess, &mut outcome),
                SharedStreamAction::NestParent if grid_nav_2d => {
                    step_grid(CatalogGridDir::Left, sess, &mut outcome)
                }
                SharedStreamAction::NestChild if grid_nav_2d => {
                    step_grid(CatalogGridDir::Right, sess, &mut outcome)
                }
                SharedStreamAction::ToggleCatalogNavigationMode => {
                    let next = sess
                        .effective_catalog_navigation_mode(&self.settings, self.global_card_layout)
                        .toggle();
                    sess.catalog_navigation_mode_override = Some(next);
                }
                SharedStreamAction::Top if total > 0 => {
                    sess.stream.focused_idx = 0;
                    sess.load_more_focused = false;
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Catalog,
                        op: ScrollOp::SnapTop,
                    });
                }
                SharedStreamAction::Bottom if total > 0 => {
                    sess.load_more_focused = has_more;
                    sess.stream.focused_idx = tiles.len().saturating_sub(1);
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Catalog,
                        op: ScrollOp::SnapBottom,
                    });
                }
                SharedStreamAction::ScrollDown | SharedStreamAction::PageDown => {
                    let vp_h = sess.stream.viewport_height.max(240.0);
                    let delta = if action == SharedStreamAction::PageDown {
                        scry_core::stream_page_scroll_delta(vp_h) * (step as f32)
                    } else {
                        120.0 * (step as f32)
                    };
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Catalog,
                        op: ScrollOp::ScrollBy(delta),
                    });
                }
                SharedStreamAction::ScrollUp | SharedStreamAction::PageUp => {
                    let vp_h = sess.stream.viewport_height.max(240.0);
                    let delta = if action == SharedStreamAction::PageUp {
                        scry_core::stream_page_scroll_delta(vp_h) * (step as f32)
                    } else {
                        120.0 * (step as f32)
                    };
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Catalog,
                        op: ScrollOp::ScrollBy(-delta),
                    });
                }
                SharedStreamAction::Activate
                | SharedStreamAction::OpenBackground
                | SharedStreamAction::OpenPrivate
                | SharedStreamAction::OpenPrivateBackground
                | SharedStreamAction::OpenInBrowser => {
                    if sess.load_more_focused && has_more {
                        return self.update(ctx, state, ForumMessage::LoadNextPage(tab_id));
                    } else if let Some((route, _)) = tiles.get(sess.stream.focused_idx) {
                        let url = if action == SharedStreamAction::OpenInBrowser {
                            self.canonical_url_for_tab(Some(sess), route)
                        } else {
                            self.nav_url_for_tab(Some(sess), route)
                        };
                        let mode = match action {
                            SharedStreamAction::OpenBackground => CrossUrlMode::OpenChildBackground,
                            SharedStreamAction::OpenPrivate => CrossUrlMode::OpenPrivateChild,
                            SharedStreamAction::OpenPrivateBackground => {
                                CrossUrlMode::OpenPrivateChildBackground
                            }
                            SharedStreamAction::OpenInBrowser => CrossUrlMode::ForceExternal,
                            _ => CrossUrlMode::OpenChild,
                        };
                        outcome.cross_url_actions.push(CrossUrlRequest {
                            source_tab: Some(tab_id),
                            url,
                            mode,
                        });
                    }
                }
                SharedStreamAction::ToggleCatalog => {
                    sess.listing_view_mode_override = Some(ListingViewMode::Stream);
                    sess.load_more_focused = false;
                }
                SharedStreamAction::Refresh => {
                    let route = sess.route.clone();
                    let probed = sess.probed_site.clone();
                    sess.is_loading = true;
                    if let Some(task) = self.spawn_fetch_for_route(
                        tab_id,
                        &route,
                        probed.as_ref(),
                        is_private,
                        false,
                    ) {
                        outcome.tasks = task;
                    }
                }
                SharedStreamAction::CopyUrl => {
                    let url = if !sess.load_more_focused
                        && let Some((route, _)) = tiles.get(sess.stream.focused_idx)
                    {
                        self.canonical_url_for_tab(Some(sess), route)
                    } else {
                        self.canonical_url_for_tab(Some(sess), &sess.route)
                    };
                    outcome.clipboard_write = Some(scry_runtime::ClipboardPayload::Text(url));
                }
                _ => {}
            }
            return outcome;
        }

        let cards = sess.project_cards(
            &self.settings,
            self.global_card_layout,
            TimestampDisplayMode::Relative,
        );
        let len = cards.len();

        match action {
            SharedStreamAction::Next if len > 0 => {
                sess.stream.focused_idx = sess
                    .stream
                    .focused_idx
                    .saturating_add(step)
                    .min(len.saturating_sub(1));
                if let Some((key, _)) = cards.get(sess.stream.focused_idx) {
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::AlignItem {
                            item_key: *key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::FocusStep { is_down: true },
                        },
                    });
                }
            }
            SharedStreamAction::Prev if len > 0 => {
                sess.stream.focused_idx = sess.stream.focused_idx.saturating_sub(step);
                if let Some((key, _)) = cards.get(sess.stream.focused_idx) {
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::AlignItem {
                            item_key: *key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::FocusStep { is_down: false },
                        },
                    });
                }
            }
            SharedStreamAction::ScrollDown | SharedStreamAction::PageDown => {
                let vp_h = sess.stream.viewport_height.max(240.0);
                let delta = if action == SharedStreamAction::PageDown {
                    scry_core::stream_page_scroll_delta(vp_h) * (step as f32)
                } else {
                    120.0 * (step as f32)
                };
                outcome.scroll_intents.push(ScrollIntent {
                    tab_id,
                    scroller: StreamScrollerKind::Primary,
                    op: ScrollOp::ScrollBy(delta),
                });
            }
            SharedStreamAction::ScrollUp | SharedStreamAction::PageUp => {
                let vp_h = sess.stream.viewport_height.max(240.0);
                let delta = if action == SharedStreamAction::PageUp {
                    scry_core::stream_page_scroll_delta(vp_h) * (step as f32)
                } else {
                    120.0 * (step as f32)
                };
                outcome.scroll_intents.push(ScrollIntent {
                    tab_id,
                    scroller: StreamScrollerKind::Primary,
                    op: ScrollOp::ScrollBy(-delta),
                });
            }
            SharedStreamAction::Top if len > 0 => {
                if let Some(n) = count {
                    let target_idx = (n.saturating_sub(1) as usize).min(len.saturating_sub(1));
                    sess.stream.focused_idx = target_idx;
                    if let Some((key, _)) = cards.get(target_idx) {
                        outcome.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: *key,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top: true },
                            },
                        });
                    }
                } else {
                    sess.stream.focused_idx = 0;
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::SnapTop,
                    });
                }
            }
            SharedStreamAction::Bottom if len > 0 => {
                if let Some(n) = count {
                    let target_idx = (n.saturating_sub(1) as usize).min(len.saturating_sub(1));
                    sess.stream.focused_idx = target_idx;
                    if let Some((key, _)) = cards.get(target_idx) {
                        outcome.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: *key,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top: true },
                            },
                        });
                    }
                } else {
                    sess.stream.focused_idx = len.saturating_sub(1);
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::SnapBottom,
                    });
                }
            }
            SharedStreamAction::AlignTop if len > 0 => {
                if let Some((key, _)) = cards.get(sess.stream.focused_idx) {
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::AlignItem {
                            item_key: *key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::AlignEdge { align_top: true },
                        },
                    });
                }
            }
            SharedStreamAction::AlignBottom if len > 0 => {
                if let Some((key, _)) = cards.get(sess.stream.focused_idx) {
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::AlignItem {
                            item_key: *key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::AlignEdge { align_top: false },
                        },
                    });
                }
            }
            SharedStreamAction::Activate
            | SharedStreamAction::OpenBackground
            | SharedStreamAction::OpenPrivate
            | SharedStreamAction::OpenPrivateBackground
            | SharedStreamAction::OpenInBrowser => {
                if let Some((_, spec)) = cards.get(sess.stream.focused_idx)
                    && !spec.is_filtered_stub
                {
                    let url_opt = spec
                        .thread_route
                        .as_ref()
                        .or(spec.subforum_route.as_ref())
                        .map(|r| {
                            if action == SharedStreamAction::OpenInBrowser {
                                self.canonical_url_for_tab(Some(sess), r)
                            } else {
                                self.nav_url_for_tab(Some(sess), r)
                            }
                        })
                        .or_else(|| {
                            (action == SharedStreamAction::OpenInBrowser)
                                .then(|| self.canonical_url_for_tab(Some(sess), &sess.route))
                        });
                    if let Some(url) = url_opt {
                        let mode = match action {
                            SharedStreamAction::OpenBackground => CrossUrlMode::OpenChildBackground,
                            SharedStreamAction::OpenPrivate => CrossUrlMode::OpenPrivateChild,
                            SharedStreamAction::OpenPrivateBackground => {
                                CrossUrlMode::OpenPrivateChildBackground
                            }
                            SharedStreamAction::OpenInBrowser => CrossUrlMode::ForceExternal,
                            _ => CrossUrlMode::OpenChild,
                        };
                        outcome.cross_url_actions.push(CrossUrlRequest {
                            source_tab: Some(tab_id),
                            url,
                            mode,
                        });
                    }
                }
            }
            SharedStreamAction::ToggleCatalog if sess.route.is_listing() => {
                let cur = sess.effective_listing_view_mode(&self.settings);
                sess.listing_view_mode_override = Some(if cur == ListingViewMode::Catalog {
                    ListingViewMode::Stream
                } else {
                    ListingViewMode::Catalog
                });
            }
            SharedStreamAction::ToggleCatalogNavigationMode => {
                let next = sess
                    .effective_catalog_navigation_mode(&self.settings, self.global_card_layout)
                    .toggle();
                sess.catalog_navigation_mode_override = Some(next);
            }
            SharedStreamAction::TogglePostNesting if !sess.selected_only_filter => {
                if let Some((_, spec)) = cards.get(sess.stream.focused_idx) {
                    if !spec.flat_path.is_empty() {
                        let toggled = sess.toggle_flat_replies_at_path(spec.flat_path.clone());
                        // On OP with no direct quote-replies, fall back to toggling all replies
                        if !toggled && spec.is_op && !spec.is_inline_nested {
                            sess.toggle_all_flat_replies();
                        }
                    } else if spec.is_op {
                        sess.toggle_all_flat_replies();
                    }
                }
            }
            SharedStreamAction::NextNested if len > 0 => {
                if let Some((_, cur)) = cards.get(sess.stream.focused_idx) {
                    let cur_depth = cur.flat_path.len();
                    let cur_parent = if cur_depth > 1 {
                        Some(&cur.flat_path[..cur_depth.saturating_sub(1)])
                    } else {
                        None
                    };
                    let mut remaining = step;
                    let mut target = None;
                    for (i, (_, c)) in cards
                        .iter()
                        .enumerate()
                        .skip(sess.stream.focused_idx.saturating_add(1))
                    {
                        let same_level = c.flat_path.len() == cur_depth
                            && match cur_parent {
                                Some(p) => c.flat_path.starts_with(p),
                                None => !c.is_inline_nested,
                            };
                        if same_level {
                            target = Some(i);
                            remaining = remaining.saturating_sub(1);
                            if remaining == 0 {
                                break;
                            }
                        }
                    }
                    if let Some(idx) = target {
                        sess.stream.focused_idx = idx;
                        if let Some((key, _)) = cards.get(idx) {
                            outcome.scroll_intents.push(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::AlignItem {
                                    item_key: *key,
                                    sub_path: None,
                                    slot: ScrollSlot::Card,
                                    mode: ScrollAlignMode::FocusStep { is_down: true },
                                },
                            });
                        }
                    }
                }
            }
            SharedStreamAction::PrevNested if len > 0 => {
                if let Some((_, cur)) = cards.get(sess.stream.focused_idx) {
                    let cur_depth = cur.flat_path.len();
                    let cur_parent = if cur_depth > 1 {
                        Some(&cur.flat_path[..cur_depth.saturating_sub(1)])
                    } else {
                        None
                    };
                    let mut remaining = step;
                    let mut target = None;
                    for i in (0..sess.stream.focused_idx).rev() {
                        let c = &cards[i].1;
                        let same_level = c.flat_path.len() == cur_depth
                            && match cur_parent {
                                Some(p) => c.flat_path.starts_with(p),
                                None => !c.is_inline_nested,
                            };
                        if same_level {
                            target = Some(i);
                            remaining = remaining.saturating_sub(1);
                            if remaining == 0 {
                                break;
                            }
                        }
                    }
                    if let Some(idx) = target {
                        sess.stream.focused_idx = idx;
                        if let Some((key, _)) = cards.get(idx) {
                            outcome.scroll_intents.push(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::AlignItem {
                                    item_key: *key,
                                    sub_path: None,
                                    slot: ScrollSlot::Card,
                                    mode: ScrollAlignMode::FocusStep { is_down: false },
                                },
                            });
                        }
                    }
                }
            }
            SharedStreamAction::ToggleRootNesting if !sess.selected_only_filter => {
                if let Some((_, spec)) = cards.get(sess.stream.focused_idx)
                    && let Some(&root_id) = spec.flat_path.first()
                {
                    let root_path = vec![root_id];
                    let was_open = sess.flat_expanded_replies.contains(&root_path);
                    sess.toggle_flat_replies_at_path(root_path);
                    if was_open
                        && let Some((root_idx, (root_key, _))) = cards
                            .iter()
                            .enumerate()
                            .find(|(_, (_, c))| c.post_id == Some(root_id) && !c.is_inline_nested)
                    {
                        sess.stream.focused_idx = root_idx;
                        outcome.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: *root_key,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::FocusStep { is_down: false },
                            },
                        });
                    }
                }
            }
            SharedStreamAction::NestChild if !sess.selected_only_filter => {
                if let Some((_, spec)) = cards.get(sess.stream.focused_idx)
                    && !spec.flat_path.is_empty()
                {
                    if !sess.flat_expanded_replies.contains(&spec.flat_path) {
                        sess.toggle_flat_replies_at_path(spec.flat_path.clone());
                    }
                    let updated = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    if let Some(next_idx) = (sess.stream.focused_idx.saturating_add(1)
                        ..updated.len())
                        .find(|&i| {
                            updated[i].1.flat_path.len() == spec.flat_path.len().saturating_add(1)
                                && updated[i].1.flat_path.starts_with(&spec.flat_path)
                        })
                    {
                        sess.stream.focused_idx = next_idx;
                        outcome.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: updated[next_idx].0,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::FocusStep { is_down: true },
                            },
                        });
                    }
                }
            }
            SharedStreamAction::NestParent if !sess.selected_only_filter => {
                if let Some((_, spec)) = cards.get(sess.stream.focused_idx)
                    && spec.flat_path.len() > 1
                {
                    let parent_path = spec.flat_path[..spec.flat_path.len() - 1].to_vec();
                    if let Some((p_idx, (p_key, _))) = cards
                        .iter()
                        .enumerate()
                        .find(|(_, (_, c))| c.flat_path == parent_path)
                    {
                        sess.stream.focused_idx = p_idx;
                        outcome.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: *p_key,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::FocusStep { is_down: false },
                            },
                        });
                    }
                }
            }
            SharedStreamAction::NestRoot if !sess.selected_only_filter => {
                if let Some((_, spec)) = cards.get(sess.stream.focused_idx)
                    && let Some(&root_id) = spec.flat_path.first()
                    && let Some((r_idx, (r_key, _))) = cards
                        .iter()
                        .enumerate()
                        .find(|(_, (_, c))| c.post_id == Some(root_id) && !c.is_inline_nested)
                {
                    sess.stream.focused_idx = r_idx;
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::AlignItem {
                            item_key: *r_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode: ScrollAlignMode::FocusStep { is_down: false },
                        },
                    });
                }
            }
            SharedStreamAction::NestExpandSubtree if !sess.selected_only_filter => {
                if let Some((_, spec)) = cards.get(sess.stream.focused_idx)
                    && !spec.flat_path.is_empty()
                {
                    sess.expand_full_flat_subtree_at_path(spec.flat_path.clone());
                }
            }
            SharedStreamAction::CloseNested if !sess.selected_only_filter => {
                if let Some((_, spec)) = cards.get(sess.stream.focused_idx)
                    && spec.flat_path.len() > 1
                {
                    let parent_path = spec.flat_path[..spec.flat_path.len() - 1].to_vec();
                    sess.toggle_flat_replies_at_path(parent_path.clone());
                    if let Some((p_idx, (p_key, _))) = cards
                        .iter()
                        .enumerate()
                        .find(|(_, (_, c))| c.flat_path == parent_path)
                    {
                        sess.stream.focused_idx = p_idx;
                        outcome.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: *p_key,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::FocusStep { is_down: false },
                            },
                        });
                    }
                }
            }
            SharedStreamAction::JumpToNestedPost => {
                if let Some((_, spec)) = cards.get(sess.stream.focused_idx)
                    && spec.is_inline_nested
                    && let Some(pid) = spec.post_id
                {
                    let _ = self.jump_to_post_in_tab(tab_id, sess, pid, &mut outcome);
                }
            }
            SharedStreamAction::JumpBack => {
                let cur_key = cards
                    .get(sess.stream.focused_idx)
                    .map(|(k, _)| *k)
                    .unwrap_or(0);
                if let Some(prev) = sess.jump_list.jump_backward(scry_core::StreamJumpEntry {
                    item_key: cur_key,
                    sub_key: None,
                    scroll_y: sess.stream.scroll_y,
                }) {
                    if let Some(idx) = cards.iter().position(|(k, _)| *k == prev.item_key) {
                        sess.stream.focused_idx = idx;
                    }
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::ScrollToY(prev.scroll_y),
                    });
                }
            }
            SharedStreamAction::JumpForward => {
                if let Some(next) = sess.jump_list.jump_forward() {
                    if let Some(idx) = cards.iter().position(|(k, _)| *k == next.item_key) {
                        sess.stream.focused_idx = idx;
                    }
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::ScrollToY(next.scroll_y),
                    });
                }
            }
            SharedStreamAction::ToggleSelection => {
                if let Some((key, _)) = cards.get(sess.stream.focused_idx) {
                    sess.stream.selection.toggle(*key);
                    if sess.stream.selection.is_empty() {
                        sess.selected_only_filter = false;
                    }
                }
            }
            SharedStreamAction::ClearSelection => {
                sess.stream.selection.clear();
                sess.selected_only_filter = false;
            }
            SharedStreamAction::ToggleSelectedOnly => {
                if !sess.stream.selection.is_empty() {
                    sess.selected_only_filter = !sess.selected_only_filter;
                }
            }
            SharedStreamAction::ScreenshotSelected => {
                outcome
                    .stream_screenshot_intents
                    .push(StreamScreenshotIntent::Capture {
                        tab_id,
                        scope: ScreenshotCaptureScope::SelectedOrFocused,
                    });
            }
            SharedStreamAction::ScreenshotStream => {
                outcome
                    .stream_screenshot_intents
                    .push(StreamScreenshotIntent::Capture {
                        tab_id,
                        scope: ScreenshotCaptureScope::FullStream,
                    });
            }
            SharedStreamAction::ScreenshotSaveAs => {
                outcome
                    .stream_screenshot_intents
                    .push(StreamScreenshotIntent::SaveAs { tab_id });
            }
            SharedStreamAction::Refresh => {
                let route = sess.route.clone();
                let probed = sess.probed_site.clone();
                sess.is_loading = true;
                if let Some(task) = self.spawn_fetch_for_route(
                    tab_id,
                    &route,
                    probed.as_ref(),
                    is_private,
                    false,
                ) {
                    outcome.tasks = task;
                }
            }
            SharedStreamAction::CopyUrl => {
                let url = self.canonical_url_for_tab(Some(sess), &sess.route);
                outcome.clipboard_write = Some(scry_runtime::ClipboardPayload::Text(url));
            }
            SharedStreamAction::CopyText => {
                if let Some((_, spec)) = cards.get(sess.stream.focused_idx) {
                    let body: String = spec.body_spans.iter().map(|s| s.text.as_str()).collect();
                    let text = if body.trim().is_empty() {
                        spec.header_chips
                            .iter()
                            .map(|c| c.text.as_str())
                            .collect::<Vec<_>>()
                            .join(" ")
                    } else {
                        body
                    };
                    if !text.is_empty() {
                        outcome.clipboard_write = Some(scry_runtime::ClipboardPayload::Text(text));
                    }
                }
            }
            SharedStreamAction::OpenExternalMedia => {
                if let Some((_, spec)) = cards.get(sess.stream.focused_idx) {
                    let ext_url = spec
                        .media
                        .first()
                        .map(|m| m.url.clone())
                        .or_else(|| spec.embeds.first().map(|e| e.url.clone()));
                    if let Some(url) = ext_url {
                        outcome.cross_url_actions.push(CrossUrlRequest {
                            source_tab: Some(tab_id),
                            url,
                            mode: CrossUrlMode::ForceExternal,
                        });
                    }
                }
            }
            SharedStreamAction::ToggleArchiveThread => {
                return self.update(ctx, state, ForumMessage::ToggleArchiveThread(tab_id));
            }
            SharedStreamAction::ToggleInlineExpand => {
                if let Some((_, spec)) = cards.get(sess.stream.focused_idx)
                    && let Some(first_media) = spec.media.first()
                {
                    let u = first_media.url.clone();
                    if !sess.expanded_media_urls.remove(&u) {
                        sess.expanded_media_urls.insert(u);
                    }
                }
            }
            SharedStreamAction::ToggleAllMediaExpand => {
                let all_urls: Vec<String> = cards
                    .iter()
                    .flat_map(|(_, s)| s.media.iter().map(|m| m.url.clone()))
                    .collect();
                if !all_urls.is_empty() {
                    let any_open = all_urls
                        .iter()
                        .any(|u| sess.expanded_media_urls.contains(u));
                    if any_open {
                        sess.expanded_media_urls.clear();
                    } else {
                        for u in all_urls {
                            sess.expanded_media_urls.insert(u);
                        }
                    }
                }
            }
            SharedStreamAction::OpenLightbox => {
                if let Some((_, spec)) = cards.get(sess.stream.focused_idx)
                    && !spec.media.is_empty()
                {
                    let items: Vec<MediaLightboxItem> = spec
                        .media
                        .iter()
                        .map(|m| {
                            let filename = m
                                .url
                                .rsplit('/')
                                .next()
                                .and_then(|s| s.split('?').next())
                                .filter(|s| !s.is_empty())
                                .unwrap_or("image.jpg")
                                .to_string();
                            MediaLightboxItem {
                                media_key: MediaKey::ephemeral(m.url.clone()),
                                fallback_thumbnail: None,
                                kind: CardMediaTileKind::Image,
                                title: if m.filename.is_empty() {
                                    filename.clone()
                                } else {
                                    m.filename.clone()
                                },
                                subtitle: m.url.clone(),
                                suggested_filename: filename,
                                external_url: Some(m.url.clone()),
                                natural_dims: None,
                                original_fetcher: None,
                            }
                        })
                        .collect();
                    outcome.open_lightbox = Some(MediaLightboxRequest {
                        items,
                        initial_index: 0,
                        is_private,
                    });
                }
            }
            _ => {}
        }

        outcome
    }
}
