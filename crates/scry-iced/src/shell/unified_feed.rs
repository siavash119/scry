use std::borrow::Cow;

use iced::Task;
use scry_core::{
    ContainerViewMode, FeedItem, MediaExpansionMode, StreamScrollTarget, TabId, TabTree,
};
use scry_runtime::{ScrollAlignMode, ScrollOp, ScrollSlot, matching_feed_item_indices};

use crate::default_views::{
    DefaultViewMessage, unified_feed_card_id, unified_feed_scroller_id,
};
use crate::media::stream_media_id;
use crate::plugin::PluginRoute;
use crate::scroll_ops::scroll_expanded_media_into_view_animated;
use crate::search_bar::SearchStatus;
use crate::virtual_stream::VirtualStreamController;

use super::{BrowserShell, ShellMessage};

impl BrowserShell {
    pub(super) fn sync_feed_ui_from_core(&mut self) {
        let scroll_prefs = self.core.settings().scroll_prefs();
        self.empty_unified_feed.set_scroll_prefs(scroll_prefs);

        let retained_closed = self.core.workspace().retained_closed_tab_ids();
        let priv_live = self.core.workspace().all_private_live_tab_ids();

        let existing_live: Vec<TabId> = self.feed_ui.iter_live().map(|(id, _)| id).collect();
        for tid in existing_live {
            if !self.core.unified_feeds().contains_live(tid) {
                if self.core.unified_feeds().contains_stashed(tid) {
                    let is_priv = self.core.unified_feeds().is_tab_private(tid);
                    self.feed_ui.stash_tab(tid, is_priv);
                } else {
                    self.feed_ui.remove(tid);
                }
            }
        }

        let core_live: Vec<(TabId, scry_core::VirtualStream<u8>)> = self
            .core
            .unified_feeds()
            .iter_live()
            .map(|(tid, st)| (tid, st.clone()))
            .collect();
        for (cid, core_stream) in core_live {
            let is_priv = priv_live.contains(&cid);
            let ctrl = self.feed_ui.activate_or_open(cid, is_priv, false);
            ctrl.set_scroll_prefs(scroll_prefs);
            ctrl.stream.focused_idx = core_stream.focused_idx;
            ctrl.stream.sub_focus = core_stream.sub_focus;
            ctrl.stream.selection = core_stream.selection;
            ctrl.stream.expanded_media = core_stream.expanded_media;
            ctrl.stream.zoomed_media = core_stream.zoomed_media;
            ctrl.stream.revealed_sensitive_media = core_stream.revealed_sensitive_media;
            ctrl.stream.expanded_bodies = core_stream.expanded_bodies;
            ctrl.stream.expanded_filter_stubs = core_stream.expanded_filter_stubs;
            ctrl.stream.jump_list = core_stream.jump_list;
            if core_stream.suppress_next_scroll_focus_clamp {
                ctrl.stream.scroll_y = core_stream.scroll_y;
                ctrl.stream.viewport_index_band = core_stream.viewport_index_band;
                ctrl.stream.suppress_next_scroll_focus_clamp = true;
            } else if ctrl.stream.viewport_index_band.is_none() {
                ctrl.stream.viewport_index_band = core_stream.viewport_index_band;
            }
            if core_stream.viewport_width > 0.0 {
                ctrl.stream.viewport_width = core_stream.viewport_width;
            }
            if core_stream.viewport_height > 0.0 {
                ctrl.stream.viewport_height = core_stream.viewport_height;
            }
        }

        self.feed_ui.sync_live_private_tabs(&priv_live);
        self.feed_ui.prune_closed(&retained_closed);
    }

    // --- UnifiedFeed & Container Helpers ---

    pub fn active_plugin_for_tree<'a>(
        &self,
        tab_tree: &'a TabTree<PluginRoute>,
    ) -> Option<&'a str> {
        self.core.active_plugin_for_tree(tab_tree)
    }

    pub fn resolved_container_view_mode(
        &self,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Option<ContainerViewMode> {
        self.core.resolved_container_view_mode(tab_tree, container_id)
    }

    pub(super) fn collect_sorted_unified_feed_items(
        &self,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Vec<FeedItem> {
        self.core
            .collect_sorted_unified_feed_items_for_tree(tab_tree, container_id)
    }

    pub(super) fn execute_unified_feed_scroll_op(
        &mut self,
        container_id: TabId,
        op: ScrollOp,
    ) -> Task<ShellMessage> {
        let Some(wid) = self.core.workspace().window_containing_tab(container_id) else {
            return Task::none();
        };
        let Some((feed_items, is_priv)) = self.core.workspace().window(wid).map(|win| {
            let tree = win.tab_tree();
            let priv_flag = tree.is_private_window
                || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
            (
                self.collect_sorted_unified_feed_items(tree, container_id),
                priv_flag,
            )
        }) else {
            return Task::none();
        };
        let len = feed_items.len();
        if len == 0 {
            return Task::none();
        }
        let scroller = unified_feed_scroller_id(container_id);
        let card_id_fn = move |idx: usize, _: Option<&u8>| unified_feed_card_id(container_id, idx);
        let map_msg_fn = move |m| {
            ShellMessage::DefaultView(DefaultViewMessage::UnifiedFeedStream {
                container_id,
                message: m,
            })
        };
        let smooth_kb = self.core.settings().smooth_keyboard_scrolling;
        let ctrl = self.feed_ui.entry_or_default(container_id, is_priv);
        let task = match op {
            ScrollOp::SnapTop => ctrl.scroll_to_target(
                StreamScrollTarget::SnapStart,
                scroller,
                card_id_fn,
                map_msg_fn,
            ),
            ScrollOp::SnapBottom => ctrl.scroll_to_target(
                StreamScrollTarget::SnapEnd,
                scroller,
                card_id_fn,
                map_msg_fn,
            ),
            ScrollOp::ScrollBy(delta) => iced::widget::operation::scrollable::scroll_by(
                scroller,
                iced::widget::operation::scrollable::AbsoluteOffset { x: 0.0, y: delta },
                crate::scroll_ops::scroll_animation(smooth_kb),
            ),
            ScrollOp::ScrollToY(y) => {
                let y = y.max(0.0);
                ctrl.stream.scroll_y = y;
                ctrl.stream.pending_scroll_realign = None;
                if y > 0.0 {
                    ctrl.stream.suppress_next_scroll_focus_clamp = true;
                }
                iced::widget::operation::scrollable::scroll_to(
                    scroller,
                    iced::widget::operation::scrollable::AbsoluteOffset {
                        x: None,
                        y: Some(y),
                    },
                    crate::scroll_ops::scroll_animation(false),
                )
            }
            ScrollOp::AlignItem {
                item_key,
                sub_path,
                slot: slot @ (ScrollSlot::Media | ScrollSlot::MediaAttachment(_)),
                mode,
            } => {
                let index = feed_items
                    .iter()
                    .position(|it| it.stable_u64_key() == item_key)
                    .unwrap_or_else(|| ctrl.stream.focused_idx.min(len - 1));
                let is_grid = feed_items
                    .get(index)
                    .is_some_and(|it| it.media_layout == scry_core::FeedMediaLayout::PostBodyGrid);
                let tile_idx = sub_path
                    .as_deref()
                    .and_then(|p| p.first().copied())
                    .map(|v| v as usize)
                    .unwrap_or_else(|| slot.media_attachment_index());
                let media_widget_id = if is_grid {
                    crate::media_grid::stream_media_tile_id(item_key, tile_idx)
                } else if tile_idx == 0 {
                    stream_media_id(item_key)
                } else {
                    iced::widget::Id::from(format!(
                        "vs_media_{}_{}",
                        scry_core::clamp_stream_item_key(item_key),
                        tile_idx
                    ))
                };
                let (is_expanded, is_selected) = match mode {
                    ScrollAlignMode::ExpandedMedia {
                        is_expanded,
                        is_selected,
                    } => (is_expanded, is_selected),
                    _ => (true, true),
                };
                scroll_expanded_media_into_view_animated(
                    scroller,
                    media_widget_id,
                    Some(unified_feed_card_id(container_id, index)),
                    is_expanded,
                    is_selected,
                    smooth_kb,
                )
            }
            ScrollOp::AlignItem {
                item_key, mode, ..
            } => {
                let index = feed_items
                    .iter()
                    .position(|it| it.stable_u64_key() == item_key)
                    .unwrap_or_else(|| ctrl.stream.focused_idx.min(len - 1));
                let target = match mode {
                    ScrollAlignMode::AlignEdge { align_top } => StreamScrollTarget::AlignEdge {
                        index,
                        sub_key: None,
                        align_top,
                    },
                    ScrollAlignMode::FocusStep { is_down } => StreamScrollTarget::FocusStep {
                        index,
                        sub_key: None,
                        is_down,
                    },
                    ScrollAlignMode::ExpandedCard
                    | ScrollAlignMode::CollapsedCard
                    | ScrollAlignMode::ExpandedMedia { .. } => StreamScrollTarget::FocusStep {
                        index,
                        sub_key: None,
                        is_down: true,
                    },
                };
                ctrl.scroll_to_target(target, scroller, card_id_fn, map_msg_fn)
            }
        };
        ctrl.hydrate_bodies(len, |idx| {
            feed_items
                .get(idx)
                .map(|it| (it.stable_u64_key(), Cow::Borrowed(it.body_summary.as_str())))
        });
        task
    }

    pub(super) fn execute_archive_scroll_op(&mut self, op: ScrollOp) -> Task<ShellMessage> {
        let len = self.core.archive_explorer().active_item_count();
        if len == 0 {
            return Task::none();
        }
        let scroller = crate::archive_explorer::archive_explorer_scroller_id();
        let card_id_fn =
            |idx: usize, _: Option<&()>| crate::archive_explorer::archive_explorer_card_id(idx);
        let smooth_kb = self.core.settings().smooth_keyboard_scrolling;
        match op {
            ScrollOp::SnapTop => self.archive_stream.scroll_to_target(
                StreamScrollTarget::SnapStart,
                scroller,
                card_id_fn,
                ShellMessage::ArchiveExplorerStream,
            ),
            ScrollOp::SnapBottom => self.archive_stream.scroll_to_target(
                StreamScrollTarget::SnapEnd,
                scroller,
                card_id_fn,
                ShellMessage::ArchiveExplorerStream,
            ),
            ScrollOp::ScrollBy(delta) => iced::widget::operation::scrollable::scroll_by(
                scroller,
                iced::widget::operation::scrollable::AbsoluteOffset { x: 0.0, y: delta },
                crate::scroll_ops::scroll_animation(smooth_kb),
            ),
            ScrollOp::ScrollToY(y) => {
                let y = y.max(0.0);
                self.archive_stream.stream.scroll_y = y;
                self.archive_stream.stream.pending_scroll_realign = None;
                if y > 0.0 {
                    self.archive_stream.stream.suppress_next_scroll_focus_clamp = true;
                }
                iced::widget::operation::scrollable::scroll_to(
                    scroller,
                    iced::widget::operation::scrollable::AbsoluteOffset {
                        x: None,
                        y: Some(y),
                    },
                    crate::scroll_ops::scroll_animation(false),
                )
            }
            ScrollOp::AlignItem {
                item_key, mode, ..
            } => {
                let index = (0..len)
                    .find(|&idx| self.core.archive_explorer().item_key_at(idx) == Some(item_key))
                    .unwrap_or_else(|| self.core.archive_explorer().focused_idx().min(len - 1));
                let target = match mode {
                    ScrollAlignMode::AlignEdge { align_top } => StreamScrollTarget::AlignEdge {
                        index,
                        sub_key: None,
                        align_top,
                    },
                    ScrollAlignMode::FocusStep { is_down } => StreamScrollTarget::FocusStep {
                        index,
                        sub_key: None,
                        is_down,
                    },
                    ScrollAlignMode::ExpandedCard
                    | ScrollAlignMode::CollapsedCard
                    | ScrollAlignMode::ExpandedMedia { .. } => StreamScrollTarget::FocusStep {
                        index,
                        sub_key: None,
                        is_down: true,
                    },
                };
                self.archive_stream.scroll_to_target(
                    target,
                    scroller,
                    card_id_fn,
                    ShellMessage::ArchiveExplorerStream,
                )
            }
        }
    }

    pub(super) fn hydrate_unified_feed_for_container(&mut self, container_id: TabId) {
        let Some(wid) = self.core.workspace().window_containing_tab(container_id) else {
            return;
        };
        let Some((feed_items, is_priv)) = self.core.workspace().window(wid).and_then(|win| {
            let tree = win.tab_tree();
            (self.resolved_container_view_mode(tree, container_id)
                == Some(ContainerViewMode::UnifiedFeed))
                .then(|| {
                    let priv_flag = tree.is_private_window
                        || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
                    (
                        self.collect_sorted_unified_feed_items(tree, container_id),
                        priv_flag,
                    )
                })
        }) else {
            return;
        };
        let _ = self.core.unified_feed_stream_mut(container_id, is_priv);
        let scroll_prefs = self.core.settings().scroll_prefs();
        let ctrl = self.feed_ui.entry_or_default(container_id, is_priv);
        ctrl.set_scroll_prefs(scroll_prefs);
        ctrl.hydrate_bodies(feed_items.len(), |idx| {
            feed_items
                .get(idx)
                .map(|it| (it.stable_u64_key(), Cow::Borrowed(it.body_summary.as_str())))
        });
    }

    pub(super) fn sync_active_unified_feed_bodies(&mut self) {
        let active_cids: Vec<TabId> = self
            .core
            .workspace()
            .window_ids()
            .iter()
            .filter_map(|&wid| {
                let win = self.core.workspace().window(wid)?;
                let tid = win.active_tab_id()?;
                (self.resolved_container_view_mode(win.tab_tree(), tid)
                    == Some(ContainerViewMode::UnifiedFeed))
                    .then_some(tid)
            })
            .collect();
        for cid in active_cids {
            self.hydrate_unified_feed_for_container(cid);
        }
    }

    pub(super) fn unified_feed_search_status_for_tree(
        &self,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
        query: &str,
    ) -> SearchStatus {
        if query.trim().is_empty() {
            return SearchStatus::default();
        }
        let feed_items = self.collect_sorted_unified_feed_items(tab_tree, container_id);
        let matches = matching_feed_item_indices(&feed_items, query);
        let focused_idx = self
            .unified_feed_focused_idx(container_id)
            .unwrap_or(0)
            .min(feed_items.len().saturating_sub(1));
        let current_match_idx = matches.iter().position(|&idx| idx == focused_idx);
        SearchStatus {
            match_count: matches.len(),
            current_match_idx,
        }
    }

    pub fn unified_feed_search_status(&self, container_id: TabId) -> SearchStatus {
        let Some(query) = self.core.search_state(container_id).map(|s| s.query.as_str()) else {
            return SearchStatus::default();
        };
        let Some(wid) = self.core.workspace().window_containing_tab(container_id) else {
            return SearchStatus::default();
        };
        let Some(win) = self.core.workspace().window(wid) else {
            return SearchStatus::default();
        };
        self.unified_feed_search_status_for_tree(win.tab_tree(), container_id, query)
    }

    pub fn unified_feed_focused_idx(&self, container_id: TabId) -> Option<usize> {
        self.core
            .unified_feed_stream(container_id)
            .map(|s| s.focused_idx)
            .or_else(|| {
                self.feed_ui
                    .get(container_id)
                    .map(VirtualStreamController::focused_idx)
            })
    }

    pub fn unified_feed_scroll_y(&self, container_id: TabId) -> Option<f32> {
        self.feed_ui.get(container_id).map(|c| c.stream.scroll_y)
    }

    pub fn has_unified_feed_state(&self, container_id: TabId) -> bool {
        self.core.unified_feeds().contains_live(container_id)
            || self.core.unified_feeds().contains_stashed(container_id)
            || self.feed_ui.contains_live(container_id)
            || self.feed_ui.contains_stashed(container_id)
    }

    pub fn unified_feed_media_expansion_mode(
        &self,
        container_id: TabId,
        item_key: u64,
    ) -> Option<MediaExpansionMode> {
        self.core
            .unified_feed_stream(container_id)
            .map(|c| c.root_media_expansion_mode(item_key))
            .or_else(|| {
                self.feed_ui
                    .get(container_id)
                    .map(|c| c.stream.root_media_expansion_mode(item_key))
            })
    }

    pub fn unified_feed_hydrated_body_count(&self, container_id: TabId) -> Option<usize> {
        self.feed_ui
            .get(container_id)
            .map(|c| c.body_pool.len())
    }
}
