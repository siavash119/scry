use std::collections::{HashMap, HashSet};

use scry_core::{
    InlineNestedAdapter, NavAction, NestedPath, NestedStreamCommand, ScreenshotCaptureScope,
    SharedStreamAction, StreamCommand, TabId, clamp_stream_item_key,
};
use scry_runtime::{
    ClipboardPayload, CrossUrlMode, PluginCore, PluginOutcome, PluginStateRef, PluginUpdateContext,
    ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, StreamScreenshotIntent,
    StreamScrollerKind, nested_stream_outcome_to_scroll_intent, open_local_folder,
};

use super::{
    ACTION_ACTIVATE_QUOTED, ACTION_LOAD_MORE_FOCAL, ACTION_LOAD_MORE_SELECTED, ACTION_MEDIA_TILE_1,
    ACTION_MEDIA_TILE_2, ACTION_MEDIA_TILE_3, ACTION_MEDIA_TILE_4, ACTION_MEDIA_TILE_NEXT,
    ACTION_MEDIA_TILE_PREV, ACTION_NEXT_SUBTAB, ACTION_OPEN_EXTERNAL_PLAYER, ACTION_PREV_SUBTAB,
    ACTION_TOGGLE_HIDE_BEFORE_OP, ACTION_TOGGLE_HIDE_REPOSTS, ACTION_TOGGLE_LOCATION_PICKER,
    ACTION_TOGGLE_PIN_THREAD, ACTION_TOGGLE_THREAD_MODE, XCore, XMessage, XTabSession, card_spec,
    nested_replies,
};
use crate::model::post::{XNestedPath, XPost, XStreamItem, XSubKey};
use crate::model::route::{ExploreCategory, HomeTimelineMode, SearchTab, UserProfileTab, XRoute};

pub(super) fn x_sub_key_path(sub: XSubKey) -> Option<Vec<u64>> {
    match sub {
        XSubKey::NestedPost { path, .. } if path.len >= 2 => Some(path.as_slice().to_vec()),
        _ => None,
    }
}

struct XInlineNestedAdapter<'a> {
    items: &'a [XStreamItem],
    by_id: &'a HashMap<u64, XPost>,
    backlinks: &'a HashMap<u64, Vec<nested_replies::XReplyBacklink>>,
}

impl InlineNestedAdapter<XSubKey> for XInlineNestedAdapter<'_> {
    fn nested_path<'a>(&self, sub: &'a XSubKey) -> Option<&'a [u64]> {
        match sub {
            XSubKey::NestedPost { path, .. } if path.len >= 2 => Some(path.as_slice()),
            _ => None,
        }
    }

    fn make_nested_sub_key(&self, path: NestedPath) -> Option<XSubKey> {
        XNestedPath::from_slice(&path).map(|p| XSubKey::NestedPost {
            path: p,
            media_tile: None,
        })
    }

    fn can_step_into_child(&self, sub: Option<&XSubKey>) -> bool {
        !matches!(sub, Some(XSubKey::QuotedPost(_)))
    }

    fn lazy_child_targets(&self, _root_idx: usize, parent_slice: &[u64]) -> Vec<u64> {
        let Some(parent_path) = XNestedPath::from_slice(parent_slice) else {
            return Vec::new();
        };
        let Some(parent_post) = self.by_id.get(&parent_path.leaf_id()) else {
            return Vec::new();
        };
        let mut targets = nested_replies::direct_nestable_targets_for_post(
            parent_post,
            &parent_path,
            self.backlinks,
        );
        // At root, an embedded quoted_post is already rendered inline on the
        // root card; exclude it from auto-expanded reply targets unless it is
        // also a direct reply target so quote-only posts fall through to
        // `XSubKey::QuotedPost`.
        if parent_path.len == 1
            && let Some(ref qp) = parent_post.quoted_post
            && parent_post.in_reply_to_status_id != Some(qp.status_id)
            && !self
                .backlinks
                .get(&parent_post.status_id)
                .is_some_and(|bls| bls.iter().any(|b| b.status_id == qp.status_id))
        {
            targets.retain(|&id| id != qp.status_id);
        }
        targets
    }

    fn jump_target_key(&self, root_idx: usize, sub: &XSubKey) -> Option<u64> {
        match sub {
            XSubKey::NestedPost { path, .. } => {
                let sid = path.leaf_id();
                (sid != 0).then_some(sid)
            }
            XSubKey::QuotedPost(quoted_sid) => {
                let sid = if *quoted_sid != 0 {
                    Some(*quoted_sid)
                } else {
                    self.items.get(root_idx).and_then(|it| match it {
                        XStreamItem::Post { post, .. } => {
                            post.quoted_post.as_ref().map(|qp| qp.status_id)
                        }
                        _ => None,
                    })
                };
                sid.filter(|&id| id != 0)
            }
            _ => None,
        }
    }
}

impl XCore {
    pub(super) fn handle_keybind_action(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, XRoute, XTabSession>,
        action_id: &str,
        count: Option<u32>,
    ) -> PluginOutcome<XRoute, XMessage> {
        if let Some(composer_out) = self.handle_composer_or_interaction_keybind(
            action_id,
            ctx.active_tab,
            ctx.is_private,
            &mut state,
        ) {
            return composer_out;
        }
        let Some(tab_id) = ctx.active_tab else {
            return PluginOutcome::none();
        };

        if let Some(shared) = SharedStreamAction::from_action_id(action_id) {
            if let Some(nested_cmd) = shared.as_nested_stream_command() {
                return self.handle_nested_stream_command(ctx, state, tab_id, nested_cmd, count);
            }
            return self.handle_shared_stream_action(ctx, state, tab_id, shared, count);
        }

        self.handle_x_specific_keybind_action(ctx, state, tab_id, action_id)
    }

    fn handle_nested_stream_command(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, XRoute, XTabSession>,
        tab_id: TabId,
        nested_cmd: NestedStreamCommand,
        count: Option<u32>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let settings_snap = self.settings.clone();
        let route_opt = state.route(tab_id).cloned();
        let mut activate_quoted: Option<(u64, u64, String)> = None;
        let mut open_thread_fallback: Option<(u64, Option<String>)> = None;
        let outcome = if let Some(tab) = state.tab_mut(tab_id) {
            let proj = tab.projection(&settings_snap);
            let items = &proj.items;
            // In Catalog grid mode on listing routes, map h/j/k/l and g/G onto Post tile indices.
            if let Some(ref route) = route_opt
                && tab.effective_listing_view_mode(route, &settings_snap)
                    == scry_core::ListingViewMode::Catalog
            {
                let post_indices: Vec<usize> = items
                    .iter()
                    .enumerate()
                    .filter_map(|(i, it)| {
                        matches!(
                            it,
                            XStreamItem::Post { .. } | XStreamItem::LoadMoreTimeline { .. }
                        )
                        .then_some(i)
                    })
                    .collect();
                let grid_nav_2d = tab
                    .effective_catalog_navigation_mode(&settings_snap)
                    .is_2d();
                let target_tile_and_dir: Option<(usize, bool)> = match nested_cmd {
                    NestedStreamCommand::Stream(StreamCommand::Top) => {
                        if post_indices.is_empty() {
                            None
                        } else {
                            let idx = count
                                .map(|c| (c.saturating_sub(1) as usize).min(post_indices.len() - 1))
                                .unwrap_or(0);
                            Some((idx, false))
                        }
                    }
                    NestedStreamCommand::Stream(StreamCommand::Bottom) => {
                        if post_indices.is_empty() {
                            None
                        } else {
                            let idx = count
                                .map(|c| (c.saturating_sub(1) as usize).min(post_indices.len() - 1))
                                .unwrap_or(post_indices.len() - 1);
                            Some((idx, true))
                        }
                    }
                    _ => {
                        let grid_dir = match nested_cmd {
                            NestedStreamCommand::Stream(StreamCommand::Next) => {
                                Some(scry_core::CatalogGridDir::Down)
                            }
                            NestedStreamCommand::Stream(StreamCommand::Prev) => {
                                Some(scry_core::CatalogGridDir::Up)
                            }
                            NestedStreamCommand::NestParent if grid_nav_2d => {
                                Some(scry_core::CatalogGridDir::Left)
                            }
                            NestedStreamCommand::NestChild if grid_nav_2d => {
                                Some(scry_core::CatalogGridDir::Right)
                            }
                            _ => None,
                        };
                        grid_dir.and_then(|dir| {
                            if post_indices.is_empty() {
                                return None;
                            }
                            let vp_w = (tab.stream.viewport_width
                                - 2.0 * scry_core::GRID_VIEWPORT_PADDING)
                                .max(scry_core::CATALOG_CARD_OUTER_WIDTH);
                            let cols = scry_core::compute_uniform_grid_columns(
                                vp_w,
                                scry_core::CATALOG_CARD_OUTER_WIDTH,
                                scry_core::GRID_CARD_GAP,
                            );
                            let cur_tile = post_indices
                                .iter()
                                .position(|&i| i == tab.stream.focused_idx)
                                .unwrap_or_else(|| {
                                    post_indices
                                        .partition_point(|&i| i < tab.stream.focused_idx)
                                        .min(post_indices.len() - 1)
                                });
                            let next_tile = scry_core::step_catalog_grid(
                                cur_tile,
                                post_indices.len(),
                                cols,
                                dir,
                                grid_nav_2d,
                                count.unwrap_or(1).max(1) as usize,
                            );
                            let is_down = matches!(
                                dir,
                                scry_core::CatalogGridDir::Down | scry_core::CatalogGridDir::Right
                            );
                            Some((next_tile, is_down))
                        })
                    }
                };
                if let Some((next_tile, is_down)) = target_tile_and_dir {
                    if let Some(&next_item_idx) = post_indices.get(next_tile) {
                        let _ = tab.stream.set_focus(next_item_idx, None);
                        if let Some(it) = items.get(next_item_idx) {
                            let item_key = if matches!(it, XStreamItem::LoadMoreTimeline { .. }) {
                                scry_core::CATALOG_LOAD_MORE_ITEM_KEY
                            } else {
                                clamp_stream_item_key(it.stream_key())
                            };
                            return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::AlignItem {
                                    item_key,
                                    sub_path: None,
                                    slot: ScrollSlot::Card,
                                    mode: ScrollAlignMode::FocusStep { is_down },
                                },
                            });
                        }
                    }
                    return PluginOutcome::none();
                }
                // In Catalog Linear mode, h/l (NestParent/NestChild) are no-ops rather than
                // falling through to hidden inline-nested / quoted-post handlers.
                if !grid_nav_2d
                    && matches!(
                        nested_cmd,
                        NestedStreamCommand::NestParent | NestedStreamCommand::NestChild
                    )
                {
                    return PluginOutcome::none();
                }
            }
            if nested_cmd == NestedStreamCommand::Stream(StreamCommand::ToggleSelection) {
                if items.is_empty() {
                    return PluginOutcome::none();
                }
                tab.stream.clamp_focus_index(items.len());
                if matches!(
                    items.get(tab.stream.focused_idx),
                    Some(
                        XStreamItem::ShowMoreReplies { .. } | XStreamItem::LoadMoreTimeline { .. }
                    ) | None
                ) {
                    return PluginOutcome::none();
                }
            }
            let item_keys: Vec<u64> = items.iter().map(XStreamItem::stream_key).collect();
            let adapter = XInlineNestedAdapter {
                items,
                by_id: &proj.by_id,
                backlinks: &proj.backlinks,
            };
            let res = tab.stream.execute_inline_nested_command_with_count(
                nested_cmd,
                count,
                &item_keys,
                &adapter,
                80.0,
            );
            if res.expanded_children {
                tab.bump_content_revision();
            }

            if !res.handled {
                match nested_cmd {
                    NestedStreamCommand::NestChild => {
                        if !matches!(
                            tab.stream.sub_focus,
                            Some(XSubKey::NestedPost { .. } | XSubKey::QuotedPost(_))
                        ) && let Some(XStreamItem::Post { post, .. }) =
                            items.get(tab.stream.focused_idx)
                            && let Some(ref qp) = post.quoted_post
                            && qp.status_id != 0
                        {
                            tab.stream.sub_focus = Some(XSubKey::QuotedPost(qp.status_id));
                            return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::AlignItem {
                                    item_key: clamp_stream_item_key(post.status_id),
                                    sub_path: None,
                                    slot: ScrollSlot::Body,
                                    mode: ScrollAlignMode::FocusStep { is_down: true },
                                },
                            });
                        }
                        return PluginOutcome::none();
                    }
                    NestedStreamCommand::NestParent | NestedStreamCommand::NestRoot => {
                        if matches!(tab.stream.sub_focus, Some(XSubKey::QuotedPost(_)))
                            && let Some(XStreamItem::Post { post, .. }) =
                                items.get(tab.stream.focused_idx)
                        {
                            tab.stream.sub_focus = None;
                            return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::AlignItem {
                                    item_key: clamp_stream_item_key(post.status_id),
                                    sub_path: None,
                                    slot: ScrollSlot::Body,
                                    mode: ScrollAlignMode::FocusStep { is_down: false },
                                },
                            });
                        }
                        return PluginOutcome::none();
                    }
                    NestedStreamCommand::NestExpandSubtree => {
                        return PluginOutcome::none();
                    }
                    NestedStreamCommand::NextNested => {
                        if let Some(XStreamItem::Post { post, .. }) =
                            items.get(tab.stream.focused_idx)
                            && let Some(ref qp) = post.quoted_post
                        {
                            activate_quoted = Some((
                                post.status_id,
                                qp.status_id,
                                qp.author.handle.clone(),
                            ));
                        }
                    }
                    NestedStreamCommand::PrevNested => {
                        tab.stream.sub_focus = None;
                        return PluginOutcome::none();
                    }
                    NestedStreamCommand::JumpToNestedPost => {
                        if let Some(target_sid) = res.jump_target_not_local {
                            let hint = tab
                                .find_post(target_sid)
                                .map(|p| p.author.handle.clone())
                                .or_else(|| {
                                    items.get(tab.stream.focused_idx).and_then(|it| match it {
                                        XStreamItem::Post { post, .. } => post
                                            .quoted_post
                                            .as_ref()
                                            .filter(|qp| qp.status_id == target_sid)
                                            .map(|qp| qp.author.handle.clone()),
                                        _ => None,
                                    })
                                });
                            open_thread_fallback = Some((target_sid, hint));
                        }
                    }
                    _ => {}
                }
                None
            } else if matches!(
                nested_cmd,
                NestedStreamCommand::Stream(
                    StreamCommand::ToggleSelection
                        | StreamCommand::ClearSelection
                        | StreamCommand::ToggleSelectedOnly
                )
            ) {
                if res.selection_changed {
                    self.clamp_tab_focus_after_filter_change(tab);
                }
                Some(PluginOutcome::none())
            } else {
                let in_catalog_mode = route_opt.as_ref().is_some_and(|r| {
                    tab.effective_listing_view_mode(r, &settings_snap)
                        == scry_core::ListingViewMode::Catalog
                });
                if res.scroll_to_y.is_none() && res.scroll_delta.is_some() && !in_catalog_mode {
                    let vp_w = tab.stream.viewport_width.max(320.0);
                    let vp_h = tab.stream.viewport_height.max(240.0);
                    let empty_own = HashSet::new();
                    let est_heights: Vec<f32> = items
                        .iter()
                        .map(|it| {
                            let spec = card_spec::build_stream_item_card_spec_with_index(
                                it,
                                tab,
                                &settings_snap,
                                1.0,
                                false,
                                scry_core::TimestampDisplayMode::SystemTime,
                                &proj.by_id,
                                &proj.backlinks,
                                &empty_own,
                                ctx.is_private,
                                &|_| false,
                            );
                            scry_core::compute_universal_card_geometry(
                                &spec,
                                settings_snap.card_width_mode,
                                settings_snap.max_card_width as f32,
                                vp_w,
                                vp_h,
                                32.0,
                                false,
                                None,
                            )
                            .2
                            .max(24.0)
                        })
                        .collect();
                    let _ = tab.stream.clamp_focus_to_viewport(
                        &est_heights,
                        scry_core::VIRTUAL_STREAM_CARD_SPACING,
                        16.0,
                    );
                }
                Some(
                    nested_stream_outcome_to_scroll_intent(
                        tab_id,
                        StreamScrollerKind::Primary,
                        &res,
                        |idx| items.get(idx).map(XStreamItem::stream_key),
                        x_sub_key_path,
                    )
                    .map_or_else(PluginOutcome::none, |intent| {
                        PluginOutcome::none().with_scroll_intent(intent)
                    }),
                )
            }
        } else {
            Some(PluginOutcome::none())
        };
        if let Some(out) = outcome {
            return out;
        }
        if let Some((origin_sid, quoted_sid, q_handle)) = activate_quoted {
            return self.update(
                ctx,
                state,
                XMessage::ActivateQuotedPost {
                    tab_id,
                    origin_status_id: origin_sid,
                    quoted_status_id: quoted_sid,
                    quoted_author_handle: q_handle,
                },
            );
        }
        if let Some((target_status_id, author_hint)) = open_thread_fallback {
            let hint = author_hint.filter(|h| !h.trim().is_empty() && h != "unknown");
            let route = XRoute::ConversationThread {
                status_id: target_status_id,
                author_hint: hint,
            };
            let title = route.default_title();
            return PluginOutcome::none().with_nav(Some(tab_id), NavAction::OpenNew { title, route });
        }
        PluginOutcome::none()
    }

    fn handle_shared_stream_action(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, XRoute, XTabSession>,
        tab_id: TabId,
        action: SharedStreamAction,
        count: Option<u32>,
    ) -> PluginOutcome<XRoute, XMessage> {
        match action {
            SharedStreamAction::Activate
            | SharedStreamAction::OpenBackground
            | SharedStreamAction::OpenPrivate
            | SharedStreamAction::OpenPrivateBackground => {
                let is_plain_activate = action == SharedStreamAction::Activate;
                let in_background = matches!(
                    action,
                    SharedStreamAction::OpenBackground | SharedStreamAction::OpenPrivateBackground
                );
                let force_private = matches!(
                    action,
                    SharedStreamAction::OpenPrivate | SharedStreamAction::OpenPrivateBackground
                );
                let make_nav_outcome =
                    |title: String, route: XRoute| -> PluginOutcome<XRoute, XMessage> {
                        let nav = if in_background {
                            NavAction::OpenBackground { title, route }
                        } else {
                            NavAction::OpenNew { title, route }
                        };
                        if force_private {
                            PluginOutcome::none().with_private_nav(Some(tab_id), nav)
                        } else {
                            PluginOutcome::none().with_nav(Some(tab_id), nav)
                        }
                    };
                if is_plain_activate {
                    if let Some(sid) = state.tab(tab_id).and_then(|t| t.pending_repost_confirm) {
                        return self.update(
                            ctx,
                            state,
                            XMessage::ConfirmRepost {
                                tab_id,
                                status_id: sid,
                            },
                        );
                    }
                    if let Some(sid) = state.tab(tab_id).and_then(|t| t.pending_delete_confirm) {
                        return self.update(
                            ctx,
                            state,
                            XMessage::ConfirmDeletePost {
                                tab_id,
                                status_id: sid,
                            },
                        );
                    }
                }
                if let Some(nested_post) = state.tab(tab_id).and_then(|t| {
                    let Some(XSubKey::NestedPost { path, .. }) = t.stream.sub_focus else {
                        return None;
                    };
                    t.find_post(path.leaf_id()).cloned()
                }) {
                    let route = XRoute::ConversationThread {
                        status_id: nested_post.status_id,
                        author_hint: Some(nested_post.author.handle),
                    };
                    let title = route.default_title();
                    return make_nav_outcome(title, route);
                }
                let item_opt = state.tab(tab_id).and_then(|t| {
                    let items = self.projected_items_for_tab(t);
                    items.get(t.stream.focused_idx).cloned()
                });
                match item_opt {
                    Some(XStreamItem::CollapsedFilterStub { post, .. }) if is_plain_activate => {
                        self.update(
                            ctx,
                            state,
                            XMessage::ToggleFilterStubExpanded {
                                tab_id,
                                status_id: post.status_id,
                            },
                        )
                    }
                    Some(XStreamItem::ShowMoreReplies { cursor_item }) if is_plain_activate => {
                        self.update(
                            ctx,
                            state,
                            XMessage::ExpandReplyCursor {
                                tab_id,
                                cursor: cursor_item.cursor,
                            },
                        )
                    }
                    Some(XStreamItem::LoadMoreTimeline { .. }) if is_plain_activate => {
                        self.update(ctx, state, XMessage::LoadNextTimelinePage(tab_id))
                    }
                    Some(XStreamItem::Trend { trend }) => {
                        if is_plain_activate {
                            self.update(
                                ctx,
                                state,
                                XMessage::ActivateTrend {
                                    tab_id,
                                    query: trend.query,
                                },
                            )
                        } else {
                            let route = XRoute::Search {
                                query: trend.query,
                                tab: Default::default(),
                            };
                            let title = route.default_title();
                            make_nav_outcome(title, route)
                        }
                    }
                    Some(XStreamItem::Post { post, is_focal, .. })
                        if !is_focal || force_private =>
                    {
                        let route = XRoute::ConversationThread {
                            status_id: post.status_id,
                            author_hint: Some(post.author.handle.clone()),
                        };
                        let title = route.default_title();
                        make_nav_outcome(title, route)
                    }
                    _ => PluginOutcome::none(),
                }
            }
            SharedStreamAction::ZoomMedia => {
                if let Some((path, tile_idx)) = state.tab_mut(tab_id).and_then(|t| {
                    let Some(XSubKey::NestedPost { path, media_tile }) = t.stream.sub_focus else {
                        return None;
                    };
                    let media_len = t.find_post(path.leaf_id()).map_or(1, |p| p.media.len());
                    let ti = if let Some(n) = count {
                        let target = (n as usize)
                            .saturating_sub(1)
                            .min(media_len.saturating_sub(1))
                            .min(u8::MAX as usize) as u8;
                        t.stream.sub_focus = Some(XSubKey::NestedPost {
                            path,
                            media_tile: Some(target),
                        });
                        target
                    } else {
                        t.active_tile_for_nested_path(path, media_tile, media_len)
                    };
                    Some((path, ti))
                }) {
                    return self.handle_nested_media_zoom_toggle(
                        tab_id,
                        path,
                        tile_idx,
                        &mut state,
                    );
                }
                let target_opt = state.tab_mut(tab_id).and_then(|t| {
                    let items = self.projected_items_for_tab(t);
                    let XStreamItem::Post { post, .. } = items.get(t.stream.focused_idx)? else {
                        return None;
                    };
                    let tile_idx = if let Some(n) = count {
                        let target = (n as usize)
                            .saturating_sub(1)
                            .min(post.media.len().saturating_sub(1))
                            .min(u8::MAX as usize) as u8;
                        t.stream.sub_focus = Some(XSubKey::MediaTile(target));
                        target
                    } else {
                        t.active_tile_for_root_post(post.status_id, post.media.len())
                    };
                    Some((post.status_id, tile_idx))
                });
                if let Some((status_id, tile_idx)) = target_opt {
                    return self.handle_media_zoom_toggle(tab_id, status_id, tile_idx, &mut state);
                }
                PluginOutcome::none()
            }
            SharedStreamAction::OpenLightbox => {
                let is_private = state.is_tab_private(tab_id);
                if let Some(n) = count
                    && let Some(t) = state.tab_mut(tab_id)
                {
                    if let Some(XSubKey::NestedPost { path, .. }) = t.stream.sub_focus {
                        let media_len = t.find_post(path.leaf_id()).map_or(1, |p| p.media.len());
                        let target = (n as usize)
                            .saturating_sub(1)
                            .min(media_len.saturating_sub(1))
                            .min(u8::MAX as usize) as u8;
                        t.stream.sub_focus = Some(XSubKey::NestedPost {
                            path,
                            media_tile: Some(target),
                        });
                    } else {
                        let media_len = self
                            .projected_items_for_tab(t)
                            .get(t.stream.focused_idx)
                            .and_then(|it| match it {
                                XStreamItem::Post { post, .. } => Some(post.media.len()),
                                _ => None,
                            })
                            .unwrap_or(0);
                        if media_len > 0 {
                            let target = (n as usize)
                                .saturating_sub(1)
                                .min(media_len.saturating_sub(1))
                                .min(u8::MAX as usize) as u8;
                            t.stream.sub_focus = Some(XSubKey::MediaTile(target));
                        }
                    }
                }
                let req_opt = state
                    .tab(tab_id)
                    .and_then(|t| self.build_lightbox_request(t, is_private));
                if let Some(req) = req_opt {
                    PluginOutcome::none().with_open_lightbox(req)
                } else {
                    PluginOutcome::none()
                }
            }
            SharedStreamAction::PrevAttachment | SharedStreamAction::NextAttachment => {
                let forward = action == SharedStreamAction::NextAttachment;
                let media_len = self
                    .focused_post_in_tab(&state, tab_id)
                    .map_or(0, |p| p.media.len());
                if media_len <= 1 {
                    return PluginOutcome::none();
                }
                let steps = (count.unwrap_or(1).max(1) as usize) % media_len;
                let mut out = PluginOutcome::none();
                for _ in 0..steps {
                    out = self.cycle_focused_media_tile(tab_id, forward, &mut state);
                }
                out
            }
            SharedStreamAction::TogglePostMediaExpand => {
                self.handle_toggle_post_media_expand(tab_id, &mut state)
            }
            SharedStreamAction::ToggleAllMediaExpand => {
                self.handle_toggle_all_media_expand(tab_id, &mut state)
            }
            SharedStreamAction::CopyText => {
                if let Some(post) = self.focused_post_in_tab(&state, tab_id) {
                    let text = if !post.text.trim().is_empty() {
                        post.text
                    } else {
                        self.canonical_post_url(&post)
                    };
                    if !text.is_empty() {
                        return PluginOutcome::none().with_clipboard(ClipboardPayload::Text(text));
                    }
                } else if let Some(trend_txt) = state.tab(tab_id).and_then(|t| {
                    let items = self.projected_items_for_tab(t);
                    match items.get(t.stream.focused_idx)? {
                        XStreamItem::Trend { trend } => Some(trend.name.clone()),
                        _ => None,
                    }
                }) && !trend_txt.is_empty()
                {
                    return PluginOutcome::none().with_clipboard(ClipboardPayload::Text(trend_txt));
                }
                PluginOutcome::none()
            }
            SharedStreamAction::CopyUrl => {
                if let Some(post) = self.focused_post_in_tab(&state, tab_id) {
                    let url = self.canonical_post_url(&post);
                    if !url.is_empty() {
                        return PluginOutcome::none().with_clipboard(ClipboardPayload::Text(url));
                    }
                } else if let Some(route) = state.route(tab_id) {
                    let url = route.canonical_url();
                    if !url.is_empty() {
                        return PluginOutcome::none().with_clipboard(ClipboardPayload::Text(url));
                    }
                }
                PluginOutcome::none()
            }
            SharedStreamAction::CopyMedia => {
                if let Some((status_id, att_idx)) = self.focused_post_media_target(&state, tab_id)
                    && let Some(post) = state.tab(tab_id).and_then(|t| t.find_post(status_id))
                    && let Some(att) = post.media.get(att_idx).or_else(|| post.media.first())
                {
                    let media_url = att
                        .full_urls
                        .first()
                        .map(|s| s.trim())
                        .unwrap_or("");
                    let url = if !media_url.is_empty() {
                        media_url
                    } else {
                        att.thumb_url.trim()
                    };
                    if !url.is_empty() {
                        return PluginOutcome::none()
                            .with_clipboard(ClipboardPayload::Text(url.to_string()));
                    }
                }
                PluginOutcome::none()
            }
            SharedStreamAction::ToggleInlineExpand => {
                if let Some((path, tile_idx)) = state.tab_mut(tab_id).and_then(|t| {
                    let Some(XSubKey::NestedPost { path, media_tile }) = t.stream.sub_focus else {
                        return None;
                    };
                    let post = t.find_post(path.leaf_id())?;
                    if post.media.is_empty() {
                        return None;
                    }
                    let ti = if let Some(n) = count {
                        let target = (n as usize)
                            .saturating_sub(1)
                            .min(post.media.len().saturating_sub(1))
                            .min(u8::MAX as usize) as u8;
                        t.stream.sub_focus = Some(XSubKey::NestedPost {
                            path,
                            media_tile: Some(target),
                        });
                        target
                    } else {
                        t.active_tile_for_nested_path(path, media_tile, post.media.len())
                    };
                    Some((path, ti))
                }) {
                    return self.handle_nested_media_tile_activation(
                        tab_id,
                        path,
                        tile_idx,
                        &mut state,
                    );
                }
                let item_opt = state.tab_mut(tab_id).and_then(|t| {
                    let items = self.projected_items_for_tab(t);
                    let it = items.get(t.stream.focused_idx)?.clone();
                    let tile_idx = match &it {
                        XStreamItem::Post { post, .. } => {
                            if let Some(n) = count
                                && !post.media.is_empty()
                            {
                                let target = (n as usize)
                                    .saturating_sub(1)
                                    .min(post.media.len().saturating_sub(1))
                                    .min(u8::MAX as usize) as u8;
                                t.stream.sub_focus = Some(XSubKey::MediaTile(target));
                                target
                            } else {
                                t.active_tile_for_root_post(post.status_id, post.media.len())
                            }
                        }
                        _ => 0,
                    };
                    Some((it, tile_idx))
                });
                match item_opt {
                    Some((XStreamItem::CollapsedFilterStub { post, .. }, _)) => self.update(
                        ctx,
                        state,
                        XMessage::ToggleFilterStubExpanded {
                            tab_id,
                            status_id: post.status_id,
                        },
                    ),
                    Some((XStreamItem::ShowMoreReplies { cursor_item }, _)) => self.update(
                        ctx,
                        state,
                        XMessage::ExpandReplyCursor {
                            tab_id,
                            cursor: cursor_item.cursor,
                        },
                    ),
                    Some((XStreamItem::LoadMoreTimeline { .. }, _)) => {
                        self.update(ctx, state, XMessage::LoadNextTimelinePage(tab_id))
                    }
                    Some((XStreamItem::Post { post, .. }, tile_idx)) if !post.media.is_empty() => {
                        self.handle_media_tile_activation(tab_id, post.status_id, tile_idx, &mut state)
                    }
                    Some((XStreamItem::Post { post, .. }, _))
                        if state
                            .tab(tab_id)
                            .is_some_and(|t| t.stream.is_filter_stub_expanded(post.status_id)) =>
                    {
                        self.update(
                            ctx,
                            state,
                            XMessage::ToggleFilterStubExpanded {
                                tab_id,
                                status_id: post.status_id,
                            },
                        )
                    }
                    _ => PluginOutcome::none(),
                }
            }
            SharedStreamAction::TogglePostNesting | SharedStreamAction::ToggleRootNesting => {
                // `c` (`TogglePostNesting`): toggle inline replies on the currently focused post
                // (nested reply if focused, otherwise root post).
                // `C` (`ToggleRootNesting` / `Shift+c`): always toggle inline replies on the root post.
                let toggle_root = action == SharedStreamAction::ToggleRootNesting;
                let target_path = state.tab(tab_id).and_then(|t| {
                    if !toggle_root
                        && let Some(XSubKey::NestedPost { path, .. }) = t.stream.sub_focus
                    {
                        return Some(path);
                    }
                    let items = self.projected_items_for_tab(t);
                    match items.get(t.stream.focused_idx)? {
                        XStreamItem::Post { post, .. } => Some(XNestedPath::root(post.status_id)),
                        _ => None,
                    }
                });
                if let Some(path) = target_path {
                    return self.update(
                        ctx,
                        state,
                        XMessage::ExpandAllRepliesInline {
                            tab_id,
                            parent_path: path,
                        },
                    );
                }
                PluginOutcome::none()
            }
            SharedStreamAction::CloseNested => {
                let focused_path = state.tab(tab_id).and_then(|t| match t.stream.sub_focus {
                    Some(XSubKey::NestedPost { path, .. }) if path.len >= 2 => Some(path),
                    _ => None,
                });
                if let Some(path) = focused_path {
                    return self.update(ctx, state, XMessage::UnnestPath { tab_id, path });
                }
                PluginOutcome::none()
            }
            SharedStreamAction::OpenExternalMedia => {
                if let Some(post) = self.focused_post_in_tab(&state, tab_id) {
                    if let Some(n) = count
                        && !post.media.is_empty()
                        && let Some(tab) = state.tab_mut(tab_id)
                    {
                        let target_tile = (n as usize)
                            .saturating_sub(1)
                            .min(post.media.len().saturating_sub(1));
                        let target_u8 = target_tile as u8;
                        if let Some(XSubKey::NestedPost { path, .. }) = tab.stream.sub_focus {
                            let _ = tab
                                .stream
                                .set_active_attachment_at_path(path.as_slice().to_vec(), target_tile);
                            tab.stream.sub_focus = Some(XSubKey::NestedPost {
                                path,
                                media_tile: Some(target_u8),
                            });
                        } else {
                            let _ = tab
                                .stream
                                .set_active_attachment_at_path(vec![post.status_id], target_tile);
                            tab.stream.sub_focus = Some(XSubKey::MediaTile(target_u8));
                        }
                    }
                    return self.update(
                        ctx,
                        state,
                        XMessage::OpenPostInPlayer {
                            tab_id,
                            status_id: post.status_id,
                        },
                    );
                }
                PluginOutcome::none()
            }
            SharedStreamAction::OpenInBrowser => {
                if let Some(post) = self.focused_post_in_tab(&state, tab_id) {
                    return self.update(
                        ctx,
                        state,
                        XMessage::OpenPostInBrowser {
                            tab_id,
                            status_id: post.status_id,
                        },
                    );
                }
                if let Some(route) = state.route(tab_id).cloned() {
                    return PluginOutcome::none().with_cross_url(
                        Some(tab_id),
                        route.canonical_url(),
                        CrossUrlMode::ForceExternal,
                    );
                }
                PluginOutcome::none()
            }
            SharedStreamAction::ToggleMediaOnly => {
                self.update(ctx, state, XMessage::ToggleMediaOnly(tab_id))
            }
            SharedStreamAction::ToggleAutoRefresh => {
                self.update(ctx, state, XMessage::ToggleAutoRefresh(tab_id))
            }
            SharedStreamAction::Refresh => self.update(ctx, state, XMessage::RefreshTab(tab_id)),
            SharedStreamAction::ToggleArchiveThread => {
                self.update(ctx, state, XMessage::TogglePinThread(tab_id))
            }
            SharedStreamAction::ArchiveThreadFullMedia => {
                self.update(ctx, state, XMessage::ArchiveThreadFullMedia(tab_id))
            }
            SharedStreamAction::ScreenshotSelected => PluginOutcome::none().with_stream_screenshot(
                StreamScreenshotIntent::Capture {
                    tab_id,
                    scope: ScreenshotCaptureScope::SelectedOrFocused,
                },
            ),
            SharedStreamAction::ScreenshotStream => PluginOutcome::none().with_stream_screenshot(
                StreamScreenshotIntent::Capture {
                    tab_id,
                    scope: ScreenshotCaptureScope::FullStream,
                },
            ),
            SharedStreamAction::ScreenshotSaveAs => PluginOutcome::none()
                .with_stream_screenshot(StreamScreenshotIntent::SaveAs { tab_id }),
            SharedStreamAction::OpenFileExplorer => {
                if ctx.is_private || state.is_tab_private(tab_id) {
                    return PluginOutcome::none();
                }
                let tab_is_archived = state.tab(tab_id).is_some_and(|t| t.is_archived());
                let target =
                    self.resolve_file_explorer_target_dir(state.route(tab_id), tab_is_archived);
                if target.as_os_str().is_empty() {
                    return PluginOutcome::none();
                }
                self.opened_folders.push(target.clone());
                if !self.is_sandboxed {
                    let _ = open_local_folder(&target);
                }
                PluginOutcome::none()
            }
            SharedStreamAction::SaveFocusedMedia => {
                if let Some((status_id, attachment_idx)) =
                    self.focused_post_media_target(&state, tab_id)
                {
                    return self.update(
                        ctx,
                        state,
                        XMessage::SavePostMedia {
                            tab_id,
                            status_id,
                            attachment_idx,
                            save_as: false,
                        },
                    );
                }
                PluginOutcome::none()
            }
            SharedStreamAction::SaveFocusedMediaAs => {
                if let Some((status_id, attachment_idx)) =
                    self.focused_post_media_target(&state, tab_id)
                {
                    return self.update(
                        ctx,
                        state,
                        XMessage::SavePostMedia {
                            tab_id,
                            status_id,
                            attachment_idx,
                            save_as: true,
                        },
                    );
                }
                PluginOutcome::none()
            }
            SharedStreamAction::ToggleCatalog => {
                self.update(ctx, state, XMessage::ToggleListingViewMode(tab_id))
            }
            SharedStreamAction::ToggleCatalogNavigationMode => {
                let settings_snap = self.settings.clone();
                if let Some(tab) = state.tab_mut(tab_id) {
                    let next = tab
                        .effective_catalog_navigation_mode(&settings_snap)
                        .toggle();
                    tab.catalog_navigation_mode_override = Some(next);
                }
                PluginOutcome::none()
            }
            _ => PluginOutcome::none(),
        }
    }

    fn handle_x_specific_keybind_action(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, XRoute, XTabSession>,
        tab_id: TabId,
        action_id: &str,
    ) -> PluginOutcome<XRoute, XMessage> {
        match action_id {
            ACTION_MEDIA_TILE_1 | ACTION_MEDIA_TILE_2 | ACTION_MEDIA_TILE_3
            | ACTION_MEDIA_TILE_4 => {
                let tile_idx: u8 = match action_id {
                    ACTION_MEDIA_TILE_1 => 0,
                    ACTION_MEDIA_TILE_2 => 1,
                    ACTION_MEDIA_TILE_3 => 2,
                    _ => 3,
                };
                if let Some(path) = state.tab(tab_id).and_then(|t| match t.stream.sub_focus {
                    Some(XSubKey::NestedPost { path, .. }) => Some(path),
                    _ => None,
                }) {
                    return self.handle_nested_media_tile_activation(
                        tab_id,
                        path,
                        tile_idx,
                        &mut state,
                    );
                }
                let status_opt = state.tab(tab_id).and_then(|t| {
                    let items = self.projected_items_for_tab(t);
                    match items.get(t.stream.focused_idx)? {
                        XStreamItem::Post { post, .. } => Some(post.status_id),
                        _ => None,
                    }
                });
                if let Some(sid) = status_opt {
                    return self.handle_media_tile_activation(tab_id, sid, tile_idx, &mut state);
                }
                PluginOutcome::none()
            }
            ACTION_MEDIA_TILE_PREV => self.handle_shared_stream_action(
                ctx,
                state,
                tab_id,
                SharedStreamAction::PrevAttachment,
                None,
            ),
            ACTION_MEDIA_TILE_NEXT => self.handle_shared_stream_action(
                ctx,
                state,
                tab_id,
                SharedStreamAction::NextAttachment,
                None,
            ),
            ACTION_OPEN_EXTERNAL_PLAYER => self.handle_shared_stream_action(
                ctx,
                state,
                tab_id,
                SharedStreamAction::OpenExternalMedia,
                None,
            ),
            ACTION_TOGGLE_PIN_THREAD => self.handle_shared_stream_action(
                ctx,
                state,
                tab_id,
                SharedStreamAction::ToggleArchiveThread,
                None,
            ),
            ACTION_ACTIVATE_QUOTED => {
                let quoted_target = self.focused_post_in_tab(&state, tab_id).and_then(|p| {
                    let qp = p.quoted_post.as_ref()?;
                    Some((p.status_id, qp.status_id, qp.author.handle.clone()))
                });
                if let Some((origin_sid, quoted_sid, q_handle)) = quoted_target {
                    return self.update(
                        ctx,
                        state,
                        XMessage::ActivateQuotedPost {
                            tab_id,
                            origin_status_id: origin_sid,
                            quoted_status_id: quoted_sid,
                            quoted_author_handle: q_handle,
                        },
                    );
                }
                PluginOutcome::none()
            }
            ACTION_TOGGLE_HIDE_REPOSTS => {
                self.update(ctx, state, XMessage::ToggleHideReposts(tab_id))
            }
            ACTION_TOGGLE_THREAD_MODE => {
                self.update(ctx, state, XMessage::ToggleConversationMode(tab_id))
            }
            ACTION_LOAD_MORE_FOCAL => self.update(ctx, state, XMessage::LoadMoreFocal(tab_id)),
            ACTION_LOAD_MORE_SELECTED => {
                let selected = state.tab(tab_id).and_then(|t| {
                    if let Some(XSubKey::NestedPost { path, .. }) = t.stream.sub_focus {
                        return Some((path.leaf_id(), Some(path)));
                    }
                    let items = self.projected_items_for_tab(t);
                    match items.get(t.stream.focused_idx)? {
                        XStreamItem::Post { post, .. } => {
                            Some((post.status_id, Some(XNestedPath::root(post.status_id))))
                        }
                        XStreamItem::ShowMoreReplies { cursor_item } => {
                            cursor_item.parent_status_id.map(|pid| (pid, None))
                        }
                        _ => None,
                    }
                });
                if let Some(cursor) = state.tab(tab_id).and_then(|t| {
                    let items = self.projected_items_for_tab(t);
                    match items.get(t.stream.focused_idx)? {
                        XStreamItem::ShowMoreReplies { cursor_item } => {
                            Some(cursor_item.cursor.clone())
                        }
                        _ => None,
                    }
                }) {
                    return self.update(
                        ctx,
                        state,
                        XMessage::ExpandReplyCursor { tab_id, cursor },
                    );
                }
                if let Some((sid, p_opt)) = selected {
                    return self.update(
                        ctx,
                        state,
                        XMessage::LoadMoreForPost {
                            tab_id,
                            status_id: sid,
                            parent_path: p_opt,
                        },
                    );
                }
                PluginOutcome::none()
            }
            ACTION_TOGGLE_HIDE_BEFORE_OP => self.update(
                ctx,
                state,
                XMessage::ToggleHidePostsBeforeOp(!self.settings.hide_posts_before_op),
            ),
            ACTION_PREV_SUBTAB => self.cycle_route_subtab(ctx, state, tab_id, false),
            ACTION_NEXT_SUBTAB => self.cycle_route_subtab(ctx, state, tab_id, true),
            super::ACTION_TOGGLE_PIN_POST => {
                if let Some(post) = self.focused_post_in_tab(&state, tab_id) {
                    return self.update(
                        ctx,
                        state,
                        XMessage::TogglePinPost {
                            tab_id,
                            status_id: post.status_id,
                        },
                    );
                }
                PluginOutcome::none()
            }
            ACTION_TOGGLE_LOCATION_PICKER => {
                if matches!(
                    state.route(tab_id),
                    Some(XRoute::Trends {
                        explore_tab: None,
                        ..
                    })
                ) {
                    return self.update(ctx, state, XMessage::ToggleTrendLocationPicker(tab_id));
                }
                PluginOutcome::none()
            }
            _ => PluginOutcome::none(),
        }
    }

    fn cycle_route_subtab(
        &mut self,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, XRoute, XTabSession>,
        tab_id: TabId,
        forward: bool,
    ) -> PluginOutcome<XRoute, XMessage> {
        let Some(route) = state.route(tab_id).cloned() else {
            return PluginOutcome::none();
        };
        match route {
            XRoute::HomeTimeline { mode } => {
                let next_mode = match mode {
                    HomeTimelineMode::Following => HomeTimelineMode::ForYou,
                    HomeTimelineMode::ForYou => HomeTimelineMode::Following,
                };
                self.update(
                    ctx,
                    state,
                    XMessage::SwitchHomeMode {
                        tab_id,
                        mode: next_mode,
                    },
                )
            }
            XRoute::UserProfile { tab, .. } => {
                let order = [
                    UserProfileTab::Posts,
                    UserProfileTab::Replies,
                    UserProfileTab::Media,
                ];
                let idx = order.iter().position(|&t| t == tab).unwrap_or(0);
                let next_idx = if forward {
                    (idx + 1) % order.len()
                } else {
                    (idx + order.len() - 1) % order.len()
                };
                self.update(
                    ctx,
                    state,
                    XMessage::SwitchUserProfileTab {
                        tab_id,
                        tab: order[next_idx],
                    },
                )
            }
            XRoute::Search { tab, .. } => {
                let order = [SearchTab::Top, SearchTab::Latest, SearchTab::Media];
                let idx = order.iter().position(|&t| t == tab).unwrap_or(0);
                let next_idx = if forward {
                    (idx + 1) % order.len()
                } else {
                    (idx + order.len() - 1) % order.len()
                };
                self.update(
                    ctx,
                    state,
                    XMessage::SwitchSearchTab {
                        tab_id,
                        tab: order[next_idx],
                    },
                )
            }
            XRoute::Trends { explore_tab, .. } => {
                let mut order: Vec<Option<ExploreCategory>> = vec![None];
                for cat in ExploreCategory::ALL {
                    order.push(Some(cat));
                }
                let idx = order.iter().position(|&c| c == explore_tab).unwrap_or(0);
                let next_idx = if forward {
                    (idx + 1) % order.len()
                } else {
                    (idx + order.len() - 1) % order.len()
                };
                self.update(
                    ctx,
                    state,
                    XMessage::SwitchExploreCategory {
                        tab_id,
                        category: order[next_idx],
                    },
                )
            }
            XRoute::ConversationThread { .. } | XRoute::Bookmarks | XRoute::List { .. } => {
                PluginOutcome::none()
            }
        }
    }
}
