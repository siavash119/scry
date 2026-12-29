use std::collections::{HashMap, HashSet};

use scry_core::{
    ContainerViewMode, FeedItem, MediaKey, PluginTabStore, STREAM_ACTION_REFRESH,
    ScreenshotCaptureScope, SharedStreamAction, StreamCommand, TabId, TabTree, VirtualStream,
    sort_feed_items_chronologically,
};

use crate::plugin::{
    ClipboardPayload, CrossUrlMode, CrossUrlRequest, PluginEvent, ScrollAlignMode, ScrollOp,
    ScrollSlot,
};
use crate::route::{PluginRoute, SYSTEM_PLUGIN_ID};
use crate::router::RuntimeRouter;
use crate::workspace::RuntimeWindowId;

use super::{HostEffects, ShellCore, resolve_target_window};

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + crate::settings_controller::SettingsPluginHost,
{
    pub fn play_unified_feed_external_media(&mut self, target: &str, is_file: bool) -> bool {
        let trimmed = target.trim();
        if trimmed.is_empty() {
            return false;
        }
        let is_sandboxed = self.settings.profile().is_sandboxed;
        let player = self.external_media_player();
        let ok = if is_file {
            player.play(trimmed, is_sandboxed).is_ok()
        } else {
            player.play_url(trimmed, is_sandboxed).is_ok()
        };
        if ok {
            self.recorded_external_media.push(trimmed.to_string());
        }
        ok
    }

    pub fn unified_feed_stream(&self, container_id: TabId) -> Option<&VirtualStream<u8>> {
        self.unified_feeds.get(container_id)
    }

    /// Focuses and scrolls to `item_key` inside a multi-plugin `UnifiedFeed` container tab.
    pub(super) fn focus_unified_feed_item_in_container(
        &mut self,
        window_id: RuntimeWindowId,
        container_id: TabId,
        item_key: u64,
    ) -> HostEffects {
        let Some((feed_items, is_priv)) = self.workspace.window(window_id).map(|w| {
            let tree = w.tab_tree();
            let is_priv = tree.is_private_window
                || tree
                    .nodes
                    .get(&container_id)
                    .is_some_and(|n| n.is_private);
            let items = self.collect_sorted_unified_feed_items(tree, container_id);
            (items, is_priv)
        }) else {
            return HostEffects::none();
        };
        let Some(pos) = feed_items
            .iter()
            .position(|it| it.stable_u64_key() == item_key)
        else {
            return HostEffects::none();
        };
        let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
        let _ = uf.set_focus(pos, None);
        let mut fx = HostEffects::none();
        fx.unified_feed_scroll_ops.push((
            container_id,
            scry_plugin_sdk::ScrollOp::AlignItem {
                item_key,
                sub_path: None,
                slot: scry_plugin_sdk::ScrollSlot::Card,
                mode: scry_plugin_sdk::ScrollAlignMode::AlignEdge { align_top: true },
            },
        ));
        fx
    }

    pub(crate) fn scrub_unified_feed_to_ratio(
        &mut self,
        wid: RuntimeWindowId,
        container_id: TabId,
        ratio: f32,
    ) -> HostEffects {
        let Some((total, is_priv)) = self.workspace.window(wid).map(|w| {
            let tree = w.tab_tree();
            let items = self.collect_sorted_unified_feed_items(tree, container_id);
            let is_priv = tree.is_private_context(Some(container_id));
            (items.len(), is_priv)
        }) else {
            return HostEffects::none();
        };
        if total == 0 {
            return HostEffects::none();
        }
        let clamped = if ratio.is_finite() {
            ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let target_idx = ((clamped * total.saturating_sub(1) as f32).round() as usize)
            .min(total.saturating_sub(1));
        let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
        let _ = uf.set_focus(target_idx, None);
        let target_y = uf.scroll_y_for_minimap_ratio(clamped, total, 140.0);
        let mut fx = HostEffects::none();
        fx.unified_feed_scroll_ops
            .push((container_id, scry_plugin_sdk::ScrollOp::ScrollToY(target_y)));
        fx
    }

    pub fn sync_unified_feed_media_residency(&self, container_id: TabId, feed_items: &[FeedItem]) {
        let Some(uf) = self.unified_feeds.get(container_id) else {
            self.media.demote_tab_expanded(container_id);
            return;
        };
        if uf.expanded_media.is_empty() {
            self.media.demote_tab_expanded(container_id);
            return;
        }
        let mut expanded_keys = HashSet::new();
        for item in feed_items {
            if !item.has_media() {
                continue;
            }
            let ik = item.stable_u64_key();
            for (ti, att) in item.effective_media().iter().enumerate().take(u8::MAX as usize) {
                let sub = (ti > 0).then_some(ti as u8);
                if uf.media_expansion_mode(ik, sub.as_ref()).is_expanded()
                    && let Some(ref fk) = att.full_media
                {
                    expanded_keys.insert(fk.clone());
                }
            }
        }
        self.media.sync_tab_expanded_keys(container_id, expanded_keys);
    }

    pub fn unified_feed_stream_mut(
        &mut self,
        container_id: TabId,
        is_private: bool,
    ) -> &mut VirtualStream<u8> {
        self.unified_feeds.entry_or_default(container_id, is_private)
    }

    pub fn unified_feeds(&self) -> &PluginTabStore<VirtualStream<u8>> {
        &self.unified_feeds
    }

    pub fn unified_feeds_mut(&mut self) -> &mut PluginTabStore<VirtualStream<u8>> {
        &mut self.unified_feeds
    }

    pub fn unified_feed_jump_list(
        &self,
        container_id: TabId,
    ) -> Option<&scry_core::StreamJumpList<u8>> {
        self.unified_feeds.get(container_id).map(|uf| &uf.jump_list)
    }

    pub fn unified_feed_jump_list_mut(
        &mut self,
        container_id: TabId,
        is_private: bool,
    ) -> &mut scry_core::StreamJumpList<u8> {
        &mut self
            .unified_feeds
            .entry_or_default(container_id, is_private)
            .jump_list
    }

    pub fn unified_feed_filter_query(&self, container_id: TabId) -> &str {
        self.unified_feed_filters
            .get(container_id)
            .map_or("", |(q, _)| q.as_str())
    }

    /// Computes in-page search match indices on a `Container`'s projected `UnifiedFeed` items
    /// using [`crate::text_matcher::CompiledTextMatcher`] (`/regex/i` + Unicode case-folding).
    pub fn unified_feed_search_matches(
        &self,
        window_id: Option<RuntimeWindowId>,
        container_id: TabId,
        query: &str,
    ) -> Vec<usize> {
        let Some(wid) = resolve_target_window(&self.workspace, window_id) else {
            return Vec::new();
        };
        let Some(win) = self.workspace.window(wid) else {
            return Vec::new();
        };
        let items = self.collect_sorted_unified_feed_items(win.tab_tree(), container_id);
        crate::text_matcher::matching_feed_item_indices(&items, query)
    }

    /// Resolves the effective `(CardWidthMode, max_card_width_px)` for a `Container`'s
    /// `UnifiedFeed`, honoring an explicit `ShellSettings::unified_feed_card_width_mode` override
    /// when set, or inheriting the preferred card width of participating plugins in `Auto` mode.
    pub fn effective_unified_feed_card_width(
        &self,
        wid: RuntimeWindowId,
        container_id: TabId,
    ) -> (scry_core::CardWidthMode, f32) {
        let Some(win) = self.workspace.window(wid) else {
            return (
                self.settings
                    .unified_feed_card_width_mode
                    .unwrap_or(self.settings.card_layout.card_width_mode),
                if self.settings.unified_feed_card_width_mode.is_some() {
                    self.settings.unified_feed_max_card_width.clamp(320, 2400) as f32
                } else {
                    self.settings.card_layout.max_card_width as f32
                },
            );
        };
        self.effective_unified_feed_card_width_for_tree(win.tab_tree(), container_id)
    }

    pub fn effective_unified_feed_card_width_for_tree(
        &self,
        tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> (scry_core::CardWidthMode, f32) {
        if let Some(explicit) = self.settings.unified_feed_card_width_mode {
            return (
                explicit,
                self.settings.unified_feed_max_card_width.clamp(320, 2400) as f32,
            );
        }
        let is_standalone = self.settings.profile().is_standalone;
        let reg_ids = self.router.as_ref().registered_ids();
        let ordered = self.settings.effective_plugin_order(&reg_ids);

        let mut descendants = Vec::new();
        crate::router::collect_view_descendants(tree, container_id, &mut descendants);
        for pid in &ordered {
            if !self
                .router
                .as_ref()
                .is_plugin_enabled(pid, &self.settings, is_standalone)
            {
                continue;
            }
            if descendants.iter().any(|(_, r)| r.plugin_id == *pid)
                && let Some((mode, max_w)) = self.router.as_ref().plugin_preferred_card_width(pid)
            {
                return (mode, max_w);
            }
        }
        for pid in &ordered {
            if !self
                .router
                .as_ref()
                .is_plugin_enabled(pid, &self.settings, is_standalone)
            {
                continue;
            }
            if let Some((mode, max_w)) = self.router.as_ref().plugin_preferred_card_width(pid) {
                return (mode, max_w);
            }
        }
        (
            self.settings.card_layout.card_width_mode,
            self.settings.card_layout.max_card_width as f32,
        )
    }

    pub fn folder_overview_scroll(&self, container_id: TabId) -> f32 {
        self.folder_overview_scrolls
            .get(container_id)
            .copied()
            .unwrap_or(0.0)
    }

    // --- Search & UnifiedFeed Stream Navigation ---

    pub(super) fn active_unified_feed_container(&self, window_id: Option<RuntimeWindowId>) -> Option<TabId> {
        let wid = resolve_target_window(&self.workspace, window_id)?;
        let win = self.workspace.window(wid)?;
        let tree = win.tab_tree();
        let active_id = tree.active_tab_id?;
        (self.resolved_container_view_mode(tree, active_id) == Some(ContainerViewMode::UnifiedFeed))
            .then_some(active_id)
    }

    pub(super) fn apply_unified_feed_filters_and_stubs(
        &self,
        items: &mut Vec<FeedItem>,
        container_id: TabId,
    ) -> HashMap<u64, String> {
        let mut collapsed_stub_reasons = HashMap::new();
        if let Some((_, quick_matcher)) = self.unified_feed_filters.get(container_id)
            && !quick_matcher.is_empty()
        {
            items.retain(|it| crate::text_matcher::feed_item_matches_matcher(it, quick_matcher));
        }

        let rules = self.settings.compiled_unified_feed_filter_rules();
        if rules.is_empty() {
            return collapsed_stub_reasons;
        }

        items.retain(|it| {
            let mut first_stub: Option<&str> = None;
            for (rule, matcher) in rules {
                if !rule.enabled || matcher.is_empty() {
                    continue;
                }
                if !crate::text_matcher::feed_item_matches_matcher(it, matcher) {
                    continue;
                }
                match rule.action {
                    scry_core::FeedFilterAction::Hide => return false,
                    scry_core::FeedFilterAction::CollapseStub => {
                        if first_stub.is_none() {
                            first_stub = Some(rule.pattern.as_str());
                        }
                    }
                }
            }
            if let Some(pat) = first_stub {
                collapsed_stub_reasons.insert(it.stable_u64_key(), pat.to_string());
            }
            true
        });
        collapsed_stub_reasons
    }

    pub(super) fn unified_feed_item_is_collapsed_stub(&self, item: &FeedItem) -> bool {
        let rules = self.settings.compiled_unified_feed_filter_rules();
        for (rule, matcher) in rules {
            if !rule.enabled || matcher.is_empty() {
                continue;
            }
            if crate::text_matcher::feed_item_matches_matcher(item, matcher) {
                return rule.action == scry_core::FeedFilterAction::CollapseStub;
            }
        }
        false
    }

    pub fn collect_sorted_unified_feed_items_for_tree(
        &self,
        tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Vec<FeedItem> {
        self.collect_sorted_unified_feed_items(tree, container_id)
    }

    pub fn collect_sorted_unified_feed_items_with_stubs_for_tree(
        &self,
        tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> (Vec<FeedItem>, HashMap<u64, String>) {
        let (mut items, mut stubs) =
            self.collect_unfiltered_sorted_unified_feed_items_with_stubs(tree, container_id);
        if let Some(uf) = self.unified_feeds.get(container_id)
            && uf.is_selected_only()
        {
            items.retain(|it| uf.is_card_selected(it.stable_u64_key()));
            stubs.retain(|k, _| uf.is_card_selected(*k));
        }
        (items, stubs)
    }

    pub(super) fn collect_sorted_unified_feed_items(
        &self,
        tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Vec<FeedItem> {
        self.collect_sorted_unified_feed_items_with_stubs_for_tree(tree, container_id)
            .0
    }

    pub(super) fn collect_unfiltered_sorted_unified_feed_items(
        &self,
        tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Vec<FeedItem> {
        self.collect_unfiltered_sorted_unified_feed_items_with_stubs(tree, container_id)
            .0
    }

    pub(super) fn collect_unfiltered_sorted_unified_feed_items_with_stubs(
        &self,
        tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> (Vec<FeedItem>, HashMap<u64, String>) {
        let (mut items, _) = self.router.as_ref().collect_feed_items(
            &self.workspace,
            tree,
            container_id,
            &self.media,
            &self.settings,
            self.settings.profile().is_standalone,
        );
        let mut collapsed_stub_reasons =
            self.apply_unified_feed_filters_and_stubs(&mut items, container_id);
        if self.settings.unified_feed_media_only {
            items.retain(FeedItem::has_media);
            collapsed_stub_reasons
                .retain(|k, _| items.iter().any(|it| it.stable_u64_key() == *k));
        }
        sort_feed_items_chronologically(&mut items, self.settings.unified_feed_newest_first);
        (items, collapsed_stub_reasons)
    }

    /// Returns the aggregated manual [`scry_core::RefreshWave`] across all enabled descendant tabs
    /// of a UnifiedFeed container.
    pub fn unified_feed_refresh_wave(&self, container_id: TabId) -> scry_core::RefreshWave {
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return scry_core::RefreshWave::default();
        };
        let Some(win) = self.workspace.window(wid) else {
            return scry_core::RefreshWave::default();
        };
        self.router.as_ref().collect_refresh_wave(
            &self.workspace,
            win.tab_tree(),
            container_id,
            &self.media,
            &self.settings,
            self.settings.profile().is_standalone,
        )
    }

    pub(super) fn handle_unified_feed_stream_action_internal(
        &mut self,
        container_id: TabId,
        action_id: &str,
    ) -> HostEffects {
        self.handle_unified_feed_stream_action_with_count_internal(container_id, action_id, None)
    }

    pub(super) fn handle_unified_feed_stream_action_with_count_internal(
        &mut self,
        container_id: TabId,
        action_id: &str,
        count: Option<u32>,
    ) -> HostEffects {
        const fn uf_tile_sub(tile_idx: u8) -> Option<u8> {
            if tile_idx == 0 { None } else { Some(tile_idx) }
        }

        fn resolve_unified_feed_tile(
            uf: &mut scry_core::VirtualStream<u8>,
            item_key: u64,
            media_len: usize,
            count: Option<u32>,
        ) -> u8 {
            if media_len == 0 {
                return 0;
            }
            if let Some(n) = count {
                let target = (n as usize)
                    .saturating_sub(1)
                    .min(media_len.saturating_sub(1))
                    .min(u8::MAX as usize) as u8;
                uf.sub_focus = Some(target);
                let _ = uf.set_active_attachment_at_path(vec![item_key], usize::from(target));
                target
            } else {
                uf.active_root_attachment(item_key, media_len)
                    .min(u8::MAX as usize) as u8
            }
        }

        let mut fx = HostEffects::none();
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return fx;
        };

        let Some(action) = SharedStreamAction::from_action_id(action_id) else {
            return fx;
        };

        if action == SharedStreamAction::ToggleMediaOnly {
            let _ = self.settings.toggle_feed_media_only();
            if let Some((feed_items, is_priv)) = self.workspace.window(wid).map(|win| {
                let tree = win.tab_tree();
                let priv_flag = tree.is_private_window
                    || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
                (
                    self.collect_sorted_unified_feed_items(tree, container_id),
                    priv_flag,
                )
            }) {
                let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
                uf.clamp_focus_index(feed_items.len());
            }
            return fx;
        }

        if action == SharedStreamAction::Refresh {
            let is_standalone = self.settings.profile().is_standalone;
            let descendants: Vec<(TabId, PluginRoute, bool)> = self
                .workspace
                .container_descendants(container_id)
                .into_iter()
                .map(|(tid, r, _, child_priv)| (tid, r.clone(), child_priv))
                .collect();
            for (child_tid, child_route, child_priv) in descendants {
                let pid = child_route.plugin_id.as_str();
                if pid == SYSTEM_PLUGIN_ID
                    || !self
                        .router
                        .as_ref()
                        .is_plugin_enabled(pid, &self.settings, is_standalone)
                {
                    continue;
                }
                let mut child_ctx = self.make_plugin_update_ctx(Some(wid));
                child_ctx.active_tab = Some(child_tid);
                child_ctx.is_private = child_priv;
                fx.merge(self.dispatch_plugin_event_and_record(
                    pid,
                    child_ctx,
                    PluginEvent::KeybindAction(STREAM_ACTION_REFRESH.to_string()),
                ));
            }
            return fx;
        }

        if let Some(stream_cmd) = action.as_stream_command() {
            if matches!(
                stream_cmd,
                StreamCommand::ToggleSelection
                    | StreamCommand::ClearSelection
                    | StreamCommand::ToggleSelectedOnly
            ) {
                let Some((all_items, is_priv)) = self.workspace.window(wid).map(|win| {
                    let tree = win.tab_tree();
                    let priv_flag = tree.is_private_window
                        || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
                    (
                        self.collect_unfiltered_sorted_unified_feed_items(tree, container_id),
                        priv_flag,
                    )
                }) else {
                    return fx;
                };
                let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
                let vis_keys: Vec<u64> = if uf.is_selected_only() {
                    all_items
                        .iter()
                        .map(FeedItem::stable_u64_key)
                        .filter(|&k| uf.is_card_selected(k))
                        .collect()
                } else {
                    all_items.iter().map(FeedItem::stable_u64_key).collect()
                };
                let prev_key = vis_keys.get(uf.focused_idx).copied();
                let res = uf.execute_command(stream_cmd, &vis_keys, 80.0);
                if res.selection_changed {
                    let new_vis_keys: Vec<u64> = if uf.is_selected_only() {
                        all_items
                            .iter()
                            .map(FeedItem::stable_u64_key)
                            .filter(|&k| uf.is_card_selected(k))
                            .collect()
                    } else {
                        all_items.iter().map(FeedItem::stable_u64_key).collect()
                    };
                    if let Some(pk) = prev_key
                        && let Some(pos) = new_vis_keys.iter().position(|&k| k == pk)
                    {
                        uf.focused_idx = pos;
                    } else {
                        uf.clamp_focus_index(new_vis_keys.len());
                    }
                }
                return fx;
            }

            let Some((feed_items, is_priv)) = self.workspace.window(wid).map(|win| {
                let tree = win.tab_tree();
                let priv_flag = tree.is_private_window
                    || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
                (
                    self.collect_sorted_unified_feed_items(tree, container_id),
                    priv_flag,
                )
            }) else {
                return fx;
            };
            if feed_items.is_empty() {
                return fx;
            }
            let item_keys: Vec<u64> = feed_items.iter().map(FeedItem::stable_u64_key).collect();
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            let res = uf.execute_command_with_count(stream_cmd, count, &item_keys, 80.0);
            if let Some(op) = super::stream_command_result_to_scroll_op(&res, &item_keys) {
                fx.unified_feed_scroll_ops.push((container_id, op));
            }
            return fx;
        }

        match action {
            SharedStreamAction::ScreenshotSelected => {
                return self.start_tab_screenshot_internal(
                    container_id,
                    ScreenshotCaptureScope::SelectedOrFocused,
                    None,
                    None,
                );
            }
            SharedStreamAction::ScreenshotStream => {
                return self.start_tab_screenshot_internal(
                    container_id,
                    ScreenshotCaptureScope::FullStream,
                    None,
                    None,
                );
            }
            SharedStreamAction::ScreenshotSaveAs => {
                return self.start_save_screenshot_as_internal(container_id, None);
            }
            _ => {}
        }

        let Some((feed_items, is_priv)) = self.workspace.window(wid).map(|win| {
            let tree = win.tab_tree();
            let priv_flag = tree.is_private_window
                || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
            (
                self.collect_sorted_unified_feed_items(tree, container_id),
                priv_flag,
            )
        }) else {
            return fx;
        };
        let len = feed_items.len();
        if len == 0 {
            return fx;
        }

        if matches!(
            action,
            SharedStreamAction::Activate
                | SharedStreamAction::OpenBackground
                | SharedStreamAction::OpenPrivate
                | SharedStreamAction::OpenPrivateBackground
        ) {
            if action == SharedStreamAction::Activate {
                let candidate = {
                    let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
                    uf.clamp_focus_index(len);
                    feed_items.get(uf.focused_idx).map(|it| {
                        let key = it.stable_u64_key();
                        (it, key, uf.is_filter_stub_expanded(key))
                    })
                };
                if let Some((it, stub_key, is_exp)) = candidate
                    && !is_exp
                    && self.unified_feed_item_is_collapsed_stub(it)
                {
                    self.unified_feeds
                        .entry_or_default(container_id, is_priv)
                        .toggle_filter_stub_expanded(stub_key);
                    return fx;
                }
            }
            let mode = match action {
                SharedStreamAction::OpenBackground => CrossUrlMode::OpenChildBackground,
                SharedStreamAction::OpenPrivate => CrossUrlMode::OpenPrivateChild,
                SharedStreamAction::OpenPrivateBackground => {
                    CrossUrlMode::OpenPrivateChildBackground
                }
                _ => CrossUrlMode::OpenChild,
            };
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx) {
                return self.handle_cross_url_internal(CrossUrlRequest {
                    source_tab: Some(item.source_tab_id),
                    url: item.target_url.clone(),
                    mode,
                });
            }
            return fx;
        }

        if action == SharedStreamAction::OpenInBrowser {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items
                .get(uf.focused_idx)
                .filter(|it| !it.target_url.trim().is_empty())
            {
                return self.handle_cross_url_internal(CrossUrlRequest {
                    source_tab: Some(item.source_tab_id),
                    url: item.target_url.clone(),
                    mode: CrossUrlMode::ForceExternal,
                });
            }
            return fx;
        }

        if action == SharedStreamAction::OpenExternalMedia {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx) {
                let is_sandboxed = self.settings.profile().is_sandboxed;
                let media_list = item.effective_media();
                let active_idx = usize::from(resolve_unified_feed_tile(
                    uf,
                    item.stable_u64_key(),
                    media_list.len(),
                    count,
                ));
                let chosen = media_list.get(active_idx);
                let key_candidate = chosen
                    .and_then(|m| m.full_media.as_ref().or(m.thumbnail.as_ref()))
                    .or(item.thumbnail_path.as_ref());
                let disk_candidate = key_candidate
                    .and_then(MediaKey::as_disk_path)
                    .filter(|p| p.is_file())
                    .map(|p| p.to_string_lossy().into_owned());
                let ephem_candidate = key_candidate
                    .filter(|k| k.is_ephemeral())
                    .and_then(|k| self.media.get_private_bytes(k).map(|b| (b, k.extension())));
                let ext_url_candidate = chosen
                    .and_then(|m| m.external_url.as_deref())
                    .map(str::trim)
                    .filter(|u| !u.is_empty())
                    .map(str::to_string);
                if let Some(path_str) = disk_candidate {
                    let _ = self.play_unified_feed_external_media(&path_str, true);
                } else if let Some((bytes, ext)) = ephem_candidate {
                    let player = self.external_media_player();
                    if let Ok(staged) = crate::player::open_ephemeral_media_player_with(
                        &player,
                        &bytes,
                        ext,
                        is_sandboxed,
                    ) {
                        self.recorded_external_media
                            .push(staged.to_string_lossy().into_owned());
                    }
                } else if let Some(ext_url) = ext_url_candidate {
                    let _ = self.play_unified_feed_external_media(&ext_url, false);
                } else if !item.target_url.trim().is_empty() {
                    let target = item.target_url.trim().to_string();
                    let _ = self.play_unified_feed_external_media(&target, false);
                }
            }
            return fx;
        }

        if action == SharedStreamAction::CopyText {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx) {
                let text = if !item.body_summary.trim().is_empty() {
                    item.body_summary.clone()
                } else {
                    item.target_url.clone()
                };
                if !text.is_empty() {
                    let payload = ClipboardPayload::Text(text);
                    self.sandbox_clipboard = Some(payload.clone());
                    fx.clipboard_writes.push(payload);
                    self.push_tab_toast(
                        container_id,
                        scry_core::TabToast::success("Copied text"),
                        Some(std::time::Duration::from_secs(2)),
                    );
                }
            }
            return fx;
        }

        if action == SharedStreamAction::CopyUrl {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx)
                && !item.target_url.trim().is_empty()
            {
                let payload = ClipboardPayload::Text(item.target_url.trim().to_string());
                self.sandbox_clipboard = Some(payload.clone());
                fx.clipboard_writes.push(payload);
                self.push_tab_toast(
                    container_id,
                    scry_core::TabToast::success("Copied URL"),
                    Some(std::time::Duration::from_secs(2)),
                );
            }
            return fx;
        }

        if action == SharedStreamAction::CopyMedia {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx) {
                let media_list = item.effective_media();
                let tile_idx = usize::from(resolve_unified_feed_tile(
                    uf,
                    item.stable_u64_key(),
                    media_list.len(),
                    count,
                ));
                if let Some(att) = media_list.get(tile_idx) {
                    let key_candidate = att.full_media.as_ref().or(att.thumbnail.as_ref());
                    if let Some(path) = key_candidate
                        .and_then(MediaKey::as_disk_path)
                        .filter(|p| p.is_file())
                    {
                        let payload = ClipboardPayload::Files(vec![path.to_path_buf()]);
                        self.sandbox_clipboard = Some(payload.clone());
                        fx.clipboard_writes.push(payload);
                        self.push_tab_toast(
                            container_id,
                            scry_core::TabToast::success("Copied media"),
                            Some(std::time::Duration::from_secs(2)),
                        );
                    } else if let Some(ext_url) = att
                        .external_url
                        .as_deref()
                        .map(str::trim)
                        .filter(|u| !u.is_empty())
                    {
                        let payload = ClipboardPayload::Text(ext_url.to_string());
                        self.sandbox_clipboard = Some(payload.clone());
                        fx.clipboard_writes.push(payload);
                        self.push_tab_toast(
                            container_id,
                            scry_core::TabToast::success("Copied media URL"),
                            Some(std::time::Duration::from_secs(2)),
                        );
                    }
                }
            }
            return fx;
        }

        if matches!(
            action,
            SharedStreamAction::PrevAttachment | SharedStreamAction::NextAttachment
        ) {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx) {
                let att_count = item.media_count().min(u8::MAX as usize);
                if att_count > 1 {
                    let forward = action == SharedStreamAction::NextAttachment;
                    let steps = (count.unwrap_or(1).max(1) as usize) % att_count;
                    let item_key = item.stable_u64_key();
                    let cur = uf.active_root_attachment(item_key, att_count);
                    let next_tile = if steps == 0 {
                        cur as u8
                    } else if forward {
                        ((cur + steps) % att_count) as u8
                    } else {
                        ((cur + att_count - steps) % att_count) as u8
                    };
                    uf.sub_focus = Some(next_tile);
                    let _ = uf
                        .set_active_attachment_at_path(vec![item_key], usize::from(next_tile));
                    if uf.is_media_expanded(item_key, uf_tile_sub(next_tile).as_ref()) {
                        fx.unified_feed_scroll_ops.push((
                            container_id,
                            ScrollOp::AlignItem {
                                item_key,
                                sub_path: (next_tile > 0).then(|| vec![u64::from(next_tile)]),
                                slot: ScrollSlot::for_media_attachment(usize::from(next_tile)),
                                mode: ScrollAlignMode::ExpandedMedia {
                                    is_expanded: true,
                                    is_selected: true,
                                },
                            },
                        ));
                    }
                }
            }
            return fx;
        }

        if action == SharedStreamAction::ToggleInlineExpand {
            let candidate = {
                let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
                uf.clamp_focus_index(len);
                feed_items.get(uf.focused_idx).map(|it| {
                    let key = it.stable_u64_key();
                    (it, key, uf.is_filter_stub_expanded(key))
                })
            };
            if let Some((it, stub_key, is_exp)) = candidate
                && self.unified_feed_item_is_collapsed_stub(it)
                && (!is_exp || !it.has_media())
            {
                self.unified_feeds
                    .entry_or_default(container_id, is_priv)
                    .toggle_filter_stub_expanded(stub_key);
                return fx;
            }
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx).filter(|it| it.has_media()) {
                let item_key = item.stable_u64_key();
                let media_list = item.effective_media();
                let tile_idx = resolve_unified_feed_tile(uf, item_key, media_list.len(), count);
                if let Some(att) = media_list.get(usize::from(tile_idx)) {
                    if att.sensitive_blurred
                        && !uf.is_sensitive_revealed(item_key, Some(&tile_idx))
                    {
                        uf.reveal_sensitive_media(item_key, Some(tile_idx));
                        return fx;
                    }
                    if att.kind == scry_core::CardMediaTileKind::Video {
                        let target_opt = att
                            .full_media
                            .as_ref()
                            .and_then(MediaKey::as_disk_path)
                            .filter(|p| p.is_file())
                            .map(|p| (true, p.to_string_lossy().into_owned()))
                            .or_else(|| {
                                att.external_url
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|u| !u.is_empty())
                                    .map(|u| (false, u.to_string()))
                            });
                        if let Some((is_file, target_str)) = target_opt {
                            let _ = self.play_unified_feed_external_media(&target_str, is_file);
                            return fx;
                        }
                    }
                }
                let is_expanded = uf.toggle_media_expanded(item_key, uf_tile_sub(tile_idx));
                self.sync_unified_feed_media_residency(container_id, &feed_items);
                fx.unified_feed_scroll_ops.push((
                    container_id,
                    ScrollOp::AlignItem {
                        item_key,
                        sub_path: (tile_idx > 0).then(|| vec![u64::from(tile_idx)]),
                        slot: ScrollSlot::for_media_attachment(usize::from(tile_idx)),
                        mode: ScrollAlignMode::ExpandedMedia {
                            is_expanded,
                            is_selected: true,
                        },
                    },
                ));
            }
            return fx;
        }

        if action == SharedStreamAction::TogglePostMediaExpand {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx).filter(|it| it.has_media()) {
                let item_key = item.stable_u64_key();
                let media_list = item.effective_media();
                let expandable: Vec<u8> = media_list
                    .iter()
                    .enumerate()
                    .take(u8::MAX as usize)
                    .filter(|(_, m)| m.kind != scry_core::CardMediaTileKind::Video)
                    .map(|(i, _)| i as u8)
                    .collect();
                if !expandable.is_empty() {
                    let all_exp = expandable
                        .iter()
                        .all(|&ti| uf.is_media_expanded(item_key, uf_tile_sub(ti).as_ref()));
                    let target = !all_exp;
                    for &ti in &expandable {
                        if target {
                            uf.reveal_sensitive_media(item_key, Some(ti));
                        }
                        uf.set_media_expanded(item_key, uf_tile_sub(ti), target);
                    }
                    let active_ti = uf
                        .active_root_attachment(item_key, media_list.len())
                        .min(u8::MAX as usize) as u8;
                    let target_tile = if expandable.contains(&active_ti) {
                        active_ti
                    } else {
                        expandable.first().copied().unwrap_or(0)
                    };
                    self.sync_unified_feed_media_residency(container_id, &feed_items);
                    fx.unified_feed_scroll_ops.push((
                        container_id,
                        ScrollOp::AlignItem {
                            item_key,
                            sub_path: (target_tile > 0).then(|| vec![u64::from(target_tile)]),
                            slot: ScrollSlot::for_media_attachment(usize::from(target_tile)),
                            mode: ScrollAlignMode::ExpandedMedia {
                                is_expanded: target,
                                is_selected: true,
                            },
                        },
                    ));
                }
            }
            return fx;
        }

        if action == SharedStreamAction::ToggleAllMediaExpand {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            let mut expandable_pairs: Vec<(u64, u8)> = Vec::new();
            for it in &feed_items {
                if !it.has_media() {
                    continue;
                }
                let ik = it.stable_u64_key();
                for (ti, m) in it.effective_media().iter().enumerate().take(u8::MAX as usize) {
                    if m.kind != scry_core::CardMediaTileKind::Video {
                        expandable_pairs.push((ik, ti as u8));
                    }
                }
            }
            if !expandable_pairs.is_empty() {
                let all_expanded = expandable_pairs
                    .iter()
                    .all(|&(ik, ti)| uf.is_media_expanded(ik, uf_tile_sub(ti).as_ref()));
                let target_expanded = !all_expanded;
                for &(ik, ti) in &expandable_pairs {
                    if target_expanded {
                        uf.reveal_sensitive_media(ik, Some(ti));
                    }
                    uf.set_media_expanded(ik, uf_tile_sub(ti), target_expanded);
                }
                let focused_key = feed_items
                    .get(uf.focused_idx)
                    .map_or(uf.focused_idx as u64, FeedItem::stable_u64_key);
                self.sync_unified_feed_media_residency(container_id, &feed_items);
                fx.unified_feed_scroll_ops.push((
                    container_id,
                    ScrollOp::AlignItem {
                        item_key: focused_key,
                        sub_path: None,
                        slot: ScrollSlot::Card,
                        mode: ScrollAlignMode::AlignEdge { align_top: true },
                    },
                ));
            }
            return fx;
        }

        if action == SharedStreamAction::OpenLightbox {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            let focused_idx = uf.focused_idx;
            let focused_tile = feed_items.get(focused_idx).map_or(0, |it| {
                usize::from(resolve_unified_feed_tile(
                    uf,
                    it.stable_u64_key(),
                    it.effective_media().len(),
                    count,
                ))
            });
            let mut lb_items = Vec::new();
            let mut initial_index: Option<usize> = None;
            for (item_i, item) in feed_items.iter().enumerate() {
                let media_list = item.effective_media();
                for (att_i, att) in media_list.iter().enumerate() {
                    let Some(primary_key) = att
                        .full_media
                        .clone()
                        .or_else(|| att.thumbnail.clone())
                    else {
                        continue;
                    };
                    if item_i == focused_idx
                        && att_i == focused_tile.min(media_list.len().saturating_sub(1))
                    {
                        initial_index = Some(lb_items.len());
                    }
                    let suggested = att
                        .file_info
                        .as_deref()
                        .and_then(|s| s.split(" • ").next())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            let ext = match att.kind {
                                scry_core::CardMediaTileKind::Video => "mp4",
                                scry_core::CardMediaTileKind::Gif => "gif",
                                scry_core::CardMediaTileKind::Image => "png",
                            };
                            format!("feed_{}_{}.{}", item.stable_u64_key(), att_i + 1, ext)
                        });
                    lb_items.push(crate::shell_core::MediaLightboxItem {
                        media_key: primary_key,
                        fallback_thumbnail: att.thumbnail.clone(),
                        kind: att.kind,
                        title: item
                            .title
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .or_else(|| {
                                item.author
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                            })
                            .unwrap_or(&item.source_label)
                            .to_string(),
                        subtitle: att.file_info.clone().unwrap_or_else(|| item.source_label.clone()),
                        suggested_filename: suggested,
                        external_url: att.external_url.clone().or_else(|| {
                            (!item.target_url.trim().is_empty()).then(|| item.target_url.clone())
                        }),
                        natural_dims: att.natural_dims.or(att.thumb_dims),
                        original_fetcher: None,
                        source_item_key: Some(item.stable_u64_key()),
                    });
                }
            }
            if let Some(init_idx) = initial_index {
                let req = crate::shell_core::MediaLightboxRequest {
                    items: lb_items,
                    initial_index: init_idx,
                    is_private: is_priv,
                };
                fx.merge(self.open_media_lightbox_internal(Some(wid), req));
            }
            return fx;
        }

        if action == SharedStreamAction::FocusFilter {
            fx.focus_requests
                .push(crate::ShellFocusRequest::FilterPostsInput(container_id));
            return fx;
        }

        if action == SharedStreamAction::ZoomMedia {
            let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
            uf.clamp_focus_index(len);
            if let Some(item) = feed_items.get(uf.focused_idx).filter(|it| it.has_media()) {
                let item_key = item.stable_u64_key();
                let media_list = item.effective_media();
                let tile_idx = resolve_unified_feed_tile(uf, item_key, media_list.len(), count);
                if media_list.get(usize::from(tile_idx)).is_some_and(|m| {
                    matches!(
                        m.kind,
                        scry_core::CardMediaTileKind::Video | scry_core::CardMediaTileKind::Gif
                    )
                }) {
                    return fx;
                }
                uf.reveal_sensitive_media(item_key, Some(tile_idx));
                let mode = uf.toggle_media_zoom(item_key, uf_tile_sub(tile_idx));
                self.sync_unified_feed_media_residency(container_id, &feed_items);
                fx.unified_feed_scroll_ops.push((
                    container_id,
                    ScrollOp::AlignItem {
                        item_key,
                        sub_path: (tile_idx > 0).then(|| vec![u64::from(tile_idx)]),
                        slot: ScrollSlot::for_media_attachment(usize::from(tile_idx)),
                        mode: ScrollAlignMode::ExpandedMedia {
                            is_expanded: mode.is_expanded(),
                            is_selected: true,
                        },
                    },
                ));
            }
            return fx;
        }

        if matches!(
            action,
            SharedStreamAction::SaveFocusedMedia | SharedStreamAction::SaveFocusedMediaAs
        ) {
            let save_as = action == SharedStreamAction::SaveFocusedMediaAs;
            let export_req = {
                let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
                uf.clamp_focus_index(len);
                feed_items.get(uf.focused_idx).and_then(|item| {
                    let media_list = item.effective_media();
                    if media_list.is_empty() {
                        return None;
                    }
                    let tile_idx = usize::from(resolve_unified_feed_tile(
                        uf,
                        item.stable_u64_key(),
                        media_list.len(),
                        count,
                    ));
                    let att = media_list.get(tile_idx)?;
                    let cached_key = att.full_media.clone();
                    let fallback_key = att.thumbnail.clone();
                    if cached_key.is_none() && fallback_key.is_none() {
                        return None;
                    }
                    let mut disk_candidates = Vec::new();
                    if !is_priv {
                        if let Some(p) = cached_key
                            .as_ref()
                            .and_then(MediaKey::as_disk_path)
                            .filter(|p| p.is_file())
                        {
                            disk_candidates.push(p.to_path_buf());
                        }
                        if let Some(p) = fallback_key
                            .as_ref()
                            .and_then(MediaKey::as_disk_path)
                            .filter(|p| p.is_file())
                            && !disk_candidates.iter().any(|existing| existing == p)
                        {
                            disk_candidates.push(p.to_path_buf());
                        }
                    }
                    let suggested_filename = att
                        .file_info
                        .as_deref()
                        .and_then(|s| s.split(" • ").next())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            let ext = match att.kind {
                                scry_core::CardMediaTileKind::Video => "mp4",
                                scry_core::CardMediaTileKind::Gif => "gif",
                                scry_core::CardMediaTileKind::Image => "png",
                            };
                            format!("feed_{}_{}.{}", item.stable_u64_key(), tile_idx + 1, ext)
                        });
                    Some(crate::shell_core::SavedMediaExportRequest {
                        tab_id: Some(container_id),
                        cached_key,
                        fallback_key,
                        disk_candidates,
                        remote_fetcher: None,
                        suggested_filename,
                        save_as,
                        from_lightbox: false,
                    })
                })
            };
            if let Some(req) = export_req {
                fx.merge(self.start_saved_media_export_internal(req));
            }
            return fx;
        }

        fx
    }

    // --- Unified Stream Selection & Offscreen Screenshot Orchestration ---

    pub(super) fn toggle_unified_feed_card_selection_internal(&mut self, container_id: TabId, item_key: u64) {
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return;
        };
        let Some((all_items, is_priv)) = self.workspace.window(wid).map(|win| {
            let tree = win.tab_tree();
            let priv_flag = tree.is_private_window
                || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
            (
                self.collect_unfiltered_sorted_unified_feed_items(tree, container_id),
                priv_flag,
            )
        }) else {
            return;
        };
        let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
        let prev_key = if uf.is_selected_only() {
            let vis: Vec<&FeedItem> = all_items
                .iter()
                .filter(|it| uf.is_card_selected(it.stable_u64_key()))
                .collect();
            vis.get(uf.focused_idx).map(|it| it.stable_u64_key())
        } else {
            all_items.get(uf.focused_idx).map(FeedItem::stable_u64_key)
        };
        let _ = uf.toggle_card_selected(item_key);
        let new_vis_keys: Vec<u64> = if uf.is_selected_only() {
            all_items
                .iter()
                .map(FeedItem::stable_u64_key)
                .filter(|&k| uf.is_card_selected(k))
                .collect()
        } else {
            all_items.iter().map(FeedItem::stable_u64_key).collect()
        };
        if let Some(pk) = prev_key
            && let Some(pos) = new_vis_keys.iter().position(|&k| k == pk)
        {
            uf.focused_idx = pos;
        } else {
            uf.clamp_focus_index(new_vis_keys.len());
        }
    }

    pub(super) fn clear_unified_feed_selection_internal(&mut self, container_id: TabId) {
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return;
        };
        let Some((all_items, is_priv)) = self.workspace.window(wid).map(|win| {
            let tree = win.tab_tree();
            let priv_flag = tree.is_private_window
                || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
            (
                self.collect_unfiltered_sorted_unified_feed_items(tree, container_id),
                priv_flag,
            )
        }) else {
            return;
        };
        let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
        let focused_key = if uf.is_selected_only() {
            let vis: Vec<&FeedItem> = all_items
                .iter()
                .filter(|it| uf.is_card_selected(it.stable_u64_key()))
                .collect();
            vis.get(uf.focused_idx).map(|it| it.stable_u64_key())
        } else {
            all_items.get(uf.focused_idx).map(FeedItem::stable_u64_key)
        };
        let _ = uf.clear_selection();
        if let Some(fk) = focused_key
            && let Some(pos) = all_items.iter().position(|it| it.stable_u64_key() == fk)
        {
            uf.focused_idx = pos;
        } else {
            uf.clamp_focus_index(all_items.len());
        }
    }

    pub(super) fn toggle_unified_feed_selected_only_internal(&mut self, container_id: TabId) {
        let Some(wid) = self.workspace.window_containing_tab(container_id) else {
            return;
        };
        let Some((all_items, is_priv)) = self.workspace.window(wid).map(|win| {
            let tree = win.tab_tree();
            let priv_flag = tree.is_private_window
                || tree.nodes.get(&container_id).is_some_and(|n| n.is_private);
            (
                self.collect_unfiltered_sorted_unified_feed_items(tree, container_id),
                priv_flag,
            )
        }) else {
            return;
        };
        let uf = self.unified_feeds.entry_or_default(container_id, is_priv);
        if !uf.is_selected_only() && uf.selected_count() == 0 {
            return;
        }
        let prev_key = if uf.is_selected_only() {
            let vis: Vec<&FeedItem> = all_items
                .iter()
                .filter(|it| uf.is_card_selected(it.stable_u64_key()))
                .collect();
            vis.get(uf.focused_idx).map(|it| it.stable_u64_key())
        } else {
            all_items.get(uf.focused_idx).map(FeedItem::stable_u64_key)
        };
        let now_sel_only = uf.toggle_selected_only();
        let new_vis_keys: Vec<u64> = if now_sel_only {
            all_items
                .iter()
                .map(FeedItem::stable_u64_key)
                .filter(|&k| uf.is_card_selected(k))
                .collect()
        } else {
            all_items.iter().map(FeedItem::stable_u64_key).collect()
        };
        if let Some(pk) = prev_key
            && let Some(pos) = new_vis_keys.iter().position(|&k| k == pk)
        {
            uf.focused_idx = pos;
        } else {
            uf.clamp_focus_index(new_vis_keys.len());
        }
    }
}
