//! Declarative keybinding specifications and action dispatch for `ForumPlugin`.

use std::collections::HashSet;

use scry_core::{
    KeybindScope, ListingViewMode, PluginKeybindSpec,
    ScreenshotCaptureScope, SharedStreamAction, TimestampDisplayMode,
};
use scry_plugin_sdk::plugin::{
    CrossUrlMode, CrossUrlRequest, PluginCore, PluginOutcome, PluginStateRef, PluginUpdateContext,
};
use scry_plugin_sdk::{
    CatalogNavContext, CatalogNavOutcome, LinearNavContext, MediaLightboxItem,
    MediaLightboxRequest, ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot, StreamNavOutcome,
    StreamScreenshotIntent, StreamScrollerKind, dispatch_catalog_action,
    dispatch_linear_stream_action,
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
    let mut specs = vec![
        make(ACTION_NEXT_PAGE, "Next Forum Page", "]"),
        make(ACTION_PREV_PAGE, "Previous Forum Page", "["),
        make(ACTION_ARCHIVE_ALL_PAGES, "Archive All Thread Pages", "gA"),
    ];
    specs.extend(scry_core::spoiler_reveal_keybind_specs(Some("Forums")));
    specs
}

fn resolve_forum_attachment_idx(
    sess: &mut ForumTabSession,
    card_key: u64,
    media_len: usize,
    count: Option<u32>,
) -> usize {
    if let Some(n) = count {
        let target = (n as usize)
            .saturating_sub(1)
            .min(media_len.saturating_sub(1));
        let _ = sess
            .stream
            .set_active_attachment_at_path(vec![card_key], target);
        target
    } else {
        sess.stream.active_root_attachment(card_key, media_len)
    }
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
            scry_core::ACTION_TOGGLE_POST_SPOILERS => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    let cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::SystemTime,
                    );
                    if let Some((_, spec)) = cards.get(sess.stream.focused_idx)
                        && let Some(post_id) = spec.post_id
                    {
                        sess.stream.toggle_spoiler_revealed(post_id);
                        if let Some(ref th) = sess.thread
                            && let Some(post) = th
                                .all_posts()
                                .into_iter()
                                .find(|p| p.post_id == post_id)
                            && !post.spoilers.is_empty()
                        {
                            let all_open = (0..post.spoilers.len())
                                .all(|idx| sess.revealed_spoilers.contains(&(post_id, idx)));
                            for idx in 0..post.spoilers.len() {
                                if all_open {
                                    sess.revealed_spoilers.remove(&(post_id, idx));
                                } else {
                                    sess.revealed_spoilers.insert((post_id, idx));
                                }
                            }
                        }
                    }
                }
                return outcome;
            }
            scry_core::ACTION_TOGGLE_ALL_SPOILERS => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    let reveal = sess.stream.toggle_all_spoilers();
                    if let Some(ref th) = sess.thread {
                        for post in th.all_posts() {
                            for idx in 0..post.spoilers.len() {
                                if reveal {
                                    sess.revealed_spoilers.insert((post.post_id, idx));
                                } else {
                                    sess.revealed_spoilers.remove(&(post.post_id, idx));
                                }
                            }
                        }
                    }
                }
                return outcome;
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
            let tile_keys: Vec<u64> = tiles.iter().map(|(_, t)| t.item_key).collect();
            let default_nav_mode = self
                .settings
                .effective_card_layout(self.global_card_layout)
                .catalog_navigation_mode;
            match dispatch_catalog_action(
                &mut sess.stream,
                &mut sess.load_more_focused,
                &mut sess.listing_view_mode_override,
                &mut sess.catalog_navigation_mode_override,
                action,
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
                        outcome.scroll_intents.push(i);
                    }
                    return outcome;
                }
                CatalogNavOutcome::Unhandled => {}
            }

            match action {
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
                    outcome.clipboard_write = Some(scry_plugin_sdk::ClipboardPayload::Text(url));
                    outcome.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::success("Copied URL"),
                        Some(std::time::Duration::from_secs(2)),
                    );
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
        let card_keys: Vec<u64> = cards.iter().map(|(k, _)| *k).collect();

        if matches!(
            action,
            SharedStreamAction::Next
                | SharedStreamAction::Prev
                | SharedStreamAction::ScrollDown
                | SharedStreamAction::PageDown
                | SharedStreamAction::ScrollUp
                | SharedStreamAction::PageUp
                | SharedStreamAction::Top
                | SharedStreamAction::Bottom
                | SharedStreamAction::AlignTop
                | SharedStreamAction::AlignBottom
                | SharedStreamAction::JumpBack
                | SharedStreamAction::JumpForward
        ) {
            match dispatch_linear_stream_action(
                &mut sess.stream,
                Some(&mut sess.jump_list),
                Some(&mut sess.load_more_focused),
                action,
                LinearNavContext {
                    tab_id,
                    scroller: StreamScrollerKind::Primary,
                    item_keys: &card_keys,
                    count,
                    line_scroll_px: 120.0,
                    allow_selection: false,
                },
            ) {
                StreamNavOutcome::Handled(intent) => {
                    if let Some(i) = intent {
                        outcome.scroll_intents.push(i);
                    }
                    return outcome;
                }
                StreamNavOutcome::Screenshot(intent) => {
                    outcome.stream_screenshot_intents.push(intent);
                    return outcome;
                }
                StreamNavOutcome::Unhandled => {}
            }
        }

        match action {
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
                    let new_cards = sess.project_cards(
                        &self.settings,
                        self.global_card_layout,
                        TimestampDisplayMode::Relative,
                    );
                    sess.stream.focused_idx = if new_cards.is_empty() {
                        0
                    } else {
                        sess.stream.focused_idx.min(new_cards.len() - 1)
                    };
                    outcome.scroll_intents.push(ScrollIntent {
                        tab_id,
                        scroller: StreamScrollerKind::Primary,
                        op: ScrollOp::SnapTop,
                    });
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
                outcome.clipboard_write = Some(scry_plugin_sdk::ClipboardPayload::Text(url));
                outcome.push_tab_toast(
                    tab_id,
                    scry_core::TabToast::success("Copied URL"),
                    Some(std::time::Duration::from_secs(2)),
                );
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
                        outcome.clipboard_write = Some(scry_plugin_sdk::ClipboardPayload::Text(text));
                        outcome.push_tab_toast(
                            tab_id,
                            scry_core::TabToast::success("Copied text"),
                            Some(std::time::Duration::from_secs(2)),
                        );
                    }
                }
            }
            SharedStreamAction::PrevAttachment | SharedStreamAction::NextAttachment => {
                let forward = action == SharedStreamAction::NextAttachment;
                let steps = count.unwrap_or(1).max(1) as usize;
                let focused_idx = sess.stream.focused_idx;
                if let Some((card_key, spec)) = cards.get(focused_idx)
                    && spec.media.len() > 1
                {
                    let att_count = spec.media.len();
                    for _ in 0..(steps % att_count) {
                        let _ = sess.stream.cycle_attachment_at_path(
                            vec![*card_key],
                            att_count,
                            forward,
                        );
                    }
                }
            }
            SharedStreamAction::CopyMedia => {
                let focused_idx = sess.stream.focused_idx;
                if let Some((card_key, spec)) = cards.get(focused_idx)
                    && !spec.media.is_empty()
                {
                    let att_idx =
                        resolve_forum_attachment_idx(sess, *card_key, spec.media.len(), count);
                    if let Some(m) = spec.media.get(att_idx).or_else(|| spec.media.first()) {
                        outcome.clipboard_write =
                            Some(scry_plugin_sdk::ClipboardPayload::Text(m.url.clone()));
                        outcome.push_tab_toast(
                            tab_id,
                            scry_core::TabToast::success("Copied media URL"),
                            Some(std::time::Duration::from_secs(2)),
                        );
                    }
                }
            }
            SharedStreamAction::OpenExternalMedia => {
                let focused_idx = sess.stream.focused_idx;
                if let Some((card_key, spec)) = cards.get(focused_idx) {
                    let ext_url = if !spec.media.is_empty() {
                        let att_idx = resolve_forum_attachment_idx(
                            sess,
                            *card_key,
                            spec.media.len(),
                            count,
                        );
                        spec.media
                            .get(att_idx)
                            .or_else(|| spec.media.first())
                            .map(|m| m.url.clone())
                    } else {
                        spec.embeds.first().map(|e| e.url.clone())
                    };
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
                let focused_idx = sess.stream.focused_idx;
                if let Some((card_key, spec)) = cards.get(focused_idx)
                    && !spec.media.is_empty()
                {
                    let att_idx =
                        resolve_forum_attachment_idx(sess, *card_key, spec.media.len(), count);
                    if let Some(media) = spec.media.get(att_idx).or_else(|| spec.media.first()) {
                        let u = media.url.clone();
                        if !sess.expanded_media_urls.remove(&u) {
                            sess.expanded_media_urls.insert(u);
                        }
                    }
                }
            }
            SharedStreamAction::TogglePostMediaExpand => {
                let focused_idx = sess.stream.focused_idx;
                if let Some((_, spec)) = cards.get(focused_idx)
                    && !spec.media.is_empty()
                {
                    let post_urls: Vec<String> =
                        spec.media.iter().map(|m| m.url.clone()).collect();
                    let all_expanded = post_urls
                        .iter()
                        .all(|u| sess.expanded_media_urls.contains(u));
                    if all_expanded {
                        for u in &post_urls {
                            sess.expanded_media_urls.remove(u);
                        }
                    } else {
                        for u in post_urls {
                            sess.expanded_media_urls.insert(u);
                        }
                    }
                }
            }
            SharedStreamAction::ToggleAllMediaExpand => {
                let all_urls: Vec<String> = cards
                    .iter()
                    .flat_map(|(_, s)| s.media.iter().map(|m| m.url.clone()))
                    .collect();
                if !all_urls.is_empty() {
                    let all_expanded = all_urls
                        .iter()
                        .all(|u| sess.expanded_media_urls.contains(u));
                    if all_expanded {
                        sess.expanded_media_urls.clear();
                    } else {
                        for u in all_urls {
                            sess.expanded_media_urls.insert(u);
                        }
                    }
                }
            }
            SharedStreamAction::OpenLightbox => {
                let focused_idx = sess.stream.focused_idx;
                let mut items: Vec<MediaLightboxItem> = Vec::new();
                let mut initial_index: Option<usize> = None;
                for (card_i, (card_key, spec)) in cards.iter().enumerate() {
                    if spec.media.is_empty() {
                        continue;
                    }
                    let focus_att = if card_i == focused_idx {
                        Some(resolve_forum_attachment_idx(
                            sess,
                            *card_key,
                            spec.media.len(),
                            count,
                        ))
                    } else {
                        None
                    };
                    for (att_i, m) in spec.media.iter().enumerate() {
                        if focus_att == Some(att_i) {
                            initial_index = Some(items.len());
                        }
                        let mut item = self.build_lightbox_item(
                            &m.url,
                            &m.filename,
                            &m.filename,
                            is_private,
                        );
                        item.source_item_key = Some(*card_key);
                        items.push(item);
                    }
                }
                if !items.is_empty() {
                    outcome.open_lightbox = Some(MediaLightboxRequest {
                        items,
                        initial_index: initial_index.unwrap_or(0),
                        is_private,
                    });
                }
            }
            _ => {}
        }

        outcome
    }
}
