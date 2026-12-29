//! Keybind dispatch (`PluginEvent::KeybindAction`) for [`super::RedditCore`].

use scry_core::{
    CardMediaTileKind, FlatNestedTree, FlatTreeNeighbors, MediaKey, NavAction, NestedStreamCommand,
    NestedStreamOutcome, ScreenshotCaptureScope, SharedStreamAction, StreamCommand,
    TimestampDisplayMode,
};
use scry_plugin_sdk::plugin::{PluginCore, PluginOutcome, PluginStateRef, PluginUpdateContext};
use scry_plugin_sdk::{
    LightboxOriginalFetcher, MediaLightboxItem, MediaLightboxRequest, ScrollAlignMode,
    ScrollIntent, ScrollOp, ScrollSlot, StreamScreenshotIntent, StreamScrollerKind,
    nested_stream_outcome_to_scroll_intent, open_local_folder,
};

use crate::model::route::{
    RedditCommentSort, RedditListingSort, RedditRoute, RedditSearchSort, RedditTimeRange,
    RedditUserTab,
};
use crate::model::settings::RedditThreadViewMode;

use super::card_spec::RedditLinkTarget;
use super::{
    RedditCore, RedditMessage, RedditTabSession, find_comment_in_nodes, reddit_card_stream_key,
    suggested_media_filename,
};

struct InlineMediaTarget {
    item_key: u64,
    tile_idx: usize,
    url: String,
}

fn collect_inline_media_targets(
    item_key: u64,
    grid: &super::card_spec::RedditMediaGrid,
) -> impl Iterator<Item = InlineMediaTarget> + '_ {
    grid.tiles
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.is_video && !t.is_external_link)
        .map(move |(tile_idx, t)| InlineMediaTarget {
            item_key,
            tile_idx,
            url: t
                .full_key
                .clone()
                .unwrap_or_else(|| t.thumb_key.clone()),
        })
}

impl RedditCore {
    /// Resolves an inline media toggle on the currently focused card.
    /// Returns `Some(None)` if it revealed a sensitive/NSFW blur in-place,
    /// `Some(Some(msg))` if it should dispatch [`RedditMessage::ActivateMediaTile`],
    /// or `None` if the focused card has no media tiles.
    fn resolve_focused_media_inline_action(
        &self,
        state: &mut PluginStateRef<'_, RedditRoute, RedditTabSession>,
        tab_id: scry_core::TabId,
        tile_count: Option<u32>,
    ) -> Option<Option<RedditMessage>> {
        let mut revealed_sub: Option<String> = None;
        let media_target = state.tab_mut(tab_id).and_then(|sess| {
            let cards = sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
            let focused_idx = sess.stream.focused_idx;
            let (_, spec) = cards.get(focused_idx)?;
            let grid = spec.media_grid.as_ref()?;
            if grid.tiles.is_empty() {
                return None;
            }
            if grid.sensitive_blurred && !grid.submission_id.is_empty() {
                revealed_sub = Some(grid.submission_id.clone());
                return None;
            }
            let tile_idx = if let Some(n) = tile_count {
                let target = (n as usize)
                    .saturating_sub(1)
                    .min(grid.tiles.len().saturating_sub(1));
                sess.stream
                    .set_active_attachment_at_path(vec![focused_idx as u64], target);
                target
            } else {
                sess.stream
                    .active_root_attachment(focused_idx as u64, grid.tiles.len())
            };
            let tile = grid.tiles.get(tile_idx).or_else(|| grid.tiles.first())?;
            let full_url = tile
                .full_key
                .clone()
                .unwrap_or_else(|| tile.thumb_key.clone());
            Some((
                focused_idx as u64,
                tile_idx,
                full_url,
                tile.is_video,
                tile.is_external_link,
            ))
        });
        if let Some(sub_id) = revealed_sub {
            if let Some(sess) = state.tab_mut(tab_id) {
                sess.revealed_sensitive.insert(sub_id);
            }
            return Some(None);
        }
        let (item_key, attachment_idx, full_url, is_video, is_external_link) = media_target?;
        if is_external_link {
            return Some(Some(RedditMessage::OpenLink {
                tab_id,
                target: RedditLinkTarget::ExternalUrl(full_url),
            }));
        }
        Some(Some(RedditMessage::ActivateMediaTile {
            tab_id,
            item_key,
            attachment_idx,
            full_url,
            is_video,
        }))
    }

    /// Toggles all inline-expandable media attachments in `targets` to `Fit` if any are collapsed
    /// (`Thumbnail`), or collapses all of them back to `Thumbnail`, pinning cached originals /
    /// queueing missing downloads / notifying `MediaStore` on collapse.
    /// Returns the applied [`scry_core::MediaExpansionMode`] when `targets` is non-empty.
    fn toggle_inline_media_targets(
        &self,
        tab_id: scry_core::TabId,
        sess: &mut RedditTabSession,
        media_ref: &scry_plugin_sdk::MediaStore,
        targets: &[InlineMediaTarget],
        out: &mut PluginOutcome<RedditRoute, RedditMessage>,
    ) -> Option<scry_core::MediaExpansionMode> {
        if targets.is_empty() {
            return None;
        }
        let any_collapsed = targets.iter().any(|t| {
            sess.stream
                .root_attachment_expansion_mode(t.item_key, t.tile_idx)
                == scry_core::MediaExpansionMode::Thumbnail
        });
        let target_mode = if any_collapsed {
            scry_core::MediaExpansionMode::Fit
        } else {
            scry_core::MediaExpansionMode::Thumbnail
        };
        let mut to_download = Vec::new();
        for t in targets {
            sess.stream
                .set_attachment_expansion_mode(t.item_key, None, t.tile_idx, target_mode);
            if !t.url.is_empty() {
                if target_mode != scry_core::MediaExpansionMode::Thumbnail {
                    if let Some(k) = sess.downloaded_media.get(&t.url) {
                        media_ref.pin_tab_expanded(tab_id, k);
                    } else {
                        to_download.push(t.url.clone());
                    }
                } else if let Some(k) = sess.downloaded_media.get(&t.url) {
                    media_ref.notify_media_collapsed(Some(tab_id), k);
                }
            }
        }
        if !to_download.is_empty() {
            out.tasks = self.spawn_media_downloads(tab_id, sess, to_download, true);
        }
        Some(target_mode)
    }

    pub(super) fn handle_keybind_action(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, RedditRoute, RedditTabSession>,
        action_id: &str,
        count: Option<u32>,
    ) -> PluginOutcome<RedditRoute, RedditMessage> {
        let mut out = PluginOutcome::none();
        let Some(tab_id) = ctx.active_tab else {
            return out;
        };

        match action_id {
            "toggle_thread_mode" => {
                return self.update(ctx, state, RedditMessage::ToggleThreadViewMode(tab_id));
            }
            "load_more_listing" => {
                return self.update(ctx, state, RedditMessage::LoadMoreListing(tab_id));
            }
            "cycle_sort" => {
                let route_opt = state.tab(tab_id).map(|s| s.route.clone());
                match route_opt {
                    Some(RedditRoute::Subreddit { sort, .. }) => {
                        let idx = RedditListingSort::ALL
                            .iter()
                            .position(|&s| s == sort)
                            .unwrap_or(0);
                        let next = RedditListingSort::ALL[(idx + 1) % RedditListingSort::ALL.len()];
                        return self.update(
                            ctx,
                            state,
                            RedditMessage::SelectListingSort { tab_id, sort: next },
                        );
                    }
                    Some(RedditRoute::Thread { sort, .. }) => {
                        let cur = sort.unwrap_or_default();
                        let idx = RedditCommentSort::ALL
                            .iter()
                            .position(|&s| s == cur)
                            .unwrap_or(0);
                        let next = RedditCommentSort::ALL[(idx + 1) % RedditCommentSort::ALL.len()];
                        return self.update(
                            ctx,
                            state,
                            RedditMessage::SelectCommentSort { tab_id, sort: next },
                        );
                    }
                    Some(RedditRoute::Search { sort, .. }) => {
                        let idx = RedditSearchSort::ALL
                            .iter()
                            .position(|&s| s == sort)
                            .unwrap_or(0);
                        let next = RedditSearchSort::ALL[(idx + 1) % RedditSearchSort::ALL.len()];
                        return self.update(
                            ctx,
                            state,
                            RedditMessage::SelectSearchSort { tab_id, sort: next },
                        );
                    }
                    Some(RedditRoute::User { sort, .. }) => {
                        let idx = RedditListingSort::ALL
                            .iter()
                            .position(|&s| s == sort)
                            .unwrap_or(0);
                        let next = RedditListingSort::ALL[(idx + 1) % RedditListingSort::ALL.len()];
                        return self.update(
                            ctx,
                            state,
                            RedditMessage::SelectListingSort { tab_id, sort: next },
                        );
                    }
                    None => {}
                }
                return out;
            }
            "cycle_time_range" => {
                let cur_time = state.tab(tab_id).and_then(|s| match &s.route {
                    RedditRoute::Subreddit { time, .. }
                    | RedditRoute::User { time, .. }
                    | RedditRoute::Search { time, .. } => Some(time.unwrap_or_default()),
                    RedditRoute::Thread { .. } => None,
                });
                if let Some(cur) = cur_time {
                    let idx = RedditTimeRange::ALL
                        .iter()
                        .position(|&t| t == cur)
                        .unwrap_or(0);
                    let next = RedditTimeRange::ALL[(idx + 1) % RedditTimeRange::ALL.len()];
                    return self.update(
                        ctx,
                        state,
                        RedditMessage::SelectTimeRange { tab_id, time: next },
                    );
                }
                return out;
            }
            "prev_subtab" | "next_subtab" => {
                let forward = action_id == "next_subtab";
                if let Some(RedditRoute::User { tab, .. }) =
                    state.tab(tab_id).map(|s| s.route.clone())
                {
                    let len = RedditUserTab::ALL.len();
                    let idx = RedditUserTab::ALL
                        .iter()
                        .position(|&t| t == tab)
                        .unwrap_or(0);
                    let next = if forward {
                        RedditUserTab::ALL[(idx + 1) % len]
                    } else {
                        RedditUserTab::ALL[(idx + len - 1) % len]
                    };
                    return self.update(
                        ctx,
                        state,
                        RedditMessage::SelectUserTab { tab_id, tab: next },
                    );
                }
                return out;
            }
            scry_core::ACTION_TOGGLE_POST_SPOILERS => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    let cards = sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    if let Some((key, _)) = cards.get(sess.stream.focused_idx) {
                        let sk = reddit_card_stream_key(key);
                        let revealed = sess.stream.toggle_spoiler_revealed(sk);
                        if let Some(sub_id) = key.strip_prefix("sub:") {
                            if revealed {
                                sess.revealed_sensitive.insert(sub_id.to_string());
                            } else {
                                sess.revealed_sensitive.remove(sub_id);
                            }
                        }
                    }
                }
                return out;
            }
            scry_core::ACTION_TOGGLE_ALL_SPOILERS => {
                if let Some(sess) = state.tabs.get_mut(tab_id) {
                    sess.stream.toggle_all_spoilers();
                }
                return out;
            }
            _ => {}
        }

        let Some(action) = SharedStreamAction::from_action_id(action_id) else {
            return out;
        };

        match action {
            SharedStreamAction::ToggleCatalog => {
                return self.update(ctx, state, RedditMessage::ToggleListingViewMode(tab_id));
            }
            SharedStreamAction::ToggleCatalogNavigationMode => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    let next = sess
                        .effective_catalog_navigation_mode(&self.settings)
                        .toggle();
                    sess.catalog_navigation_mode_override = Some(next);
                }
                return out;
            }
            SharedStreamAction::ToggleMediaOnly => {
                return self.update(ctx, state, RedditMessage::ToggleMediaOnly(tab_id));
            }
            SharedStreamAction::ToggleArchiveThread => {
                return self.update(ctx, state, RedditMessage::ToggleArchiveThread(tab_id));
            }
            SharedStreamAction::ArchiveThreadFullMedia => {
                return self.update(ctx, state, RedditMessage::ArchiveThreadFullMedia(tab_id));
            }
            SharedStreamAction::OpenFileExplorer => {
                let is_priv = state.is_tab_private(tab_id);
                if let Some(target) = self.resolve_file_explorer_target(state.tab(tab_id), is_priv)
                    && !self.is_sandboxed
                {
                    let _ = open_local_folder(&target);
                }
            }
            SharedStreamAction::SaveFocusedMedia | SharedStreamAction::SaveFocusedMediaAs => {
                let save_as = action == SharedStreamAction::SaveFocusedMediaAs;
                let target = state.tab(tab_id).and_then(|sess| {
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let focused_idx = sess.stream.focused_idx;
                    let (_, spec) = cards.get(focused_idx)?;
                    let grid = spec.media_grid.as_ref()?;
                    if grid.tiles.is_empty() {
                        return None;
                    }
                    let active_idx = sess
                        .stream
                        .active_root_attachment(focused_idx as u64, grid.tiles.len());
                    let tile = grid.tiles.get(active_idx).or_else(|| grid.tiles.first())?;
                    let url = tile
                        .full_key
                        .clone()
                        .unwrap_or_else(|| tile.thumb_key.clone());
                    let suggested_name = suggested_media_filename(
                        &grid.subreddit,
                        &grid.submission_id,
                        active_idx,
                        &url,
                    );
                    Some((url, suggested_name))
                });
                if let Some((url, suggested_name)) = target {
                    return self.update(
                        ctx,
                        state,
                        RedditMessage::SaveMedia {
                            tab_id,
                            url,
                            suggested_name,
                            save_as,
                        },
                    );
                }
            }
            SharedStreamAction::NextAttachment | SharedStreamAction::PrevAttachment => {
                let forward = action == SharedStreamAction::NextAttachment;
                let steps = count.unwrap_or(1).max(1);
                if let Some(sess) = state.tab_mut(tab_id) {
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let focused_idx = sess.stream.focused_idx;
                    if let Some(att_count) = cards
                        .get(focused_idx)
                        .and_then(|(_, spec)| spec.media_grid.as_ref().map(|g| g.tiles.len()))
                        && att_count > 1
                    {
                        let mut next_att = None;
                        for _ in 0..(steps as usize % att_count) {
                            next_att = sess.stream.cycle_attachment_at_path(
                                vec![focused_idx as u64],
                                att_count,
                                forward,
                            );
                        }
                        if let Some(att_idx) = next_att
                            && sess
                                .stream
                                .root_attachment_expansion_mode(focused_idx as u64, att_idx)
                                != scry_core::MediaExpansionMode::Thumbnail
                        {
                            out.scroll_intents.push(super::expanded_media_scroll_intent(
                                tab_id,
                                focused_idx as u64,
                                true,
                            ));
                        }
                    }
                }
            }
            SharedStreamAction::ToggleInlineExpand => {
                if let Some(msg_opt) =
                    self.resolve_focused_media_inline_action(&mut state, tab_id, count)
                {
                    return match msg_opt {
                        Some(msg) => self.update(ctx, state, msg),
                        None => out,
                    };
                }
            }
            SharedStreamAction::TogglePostMediaExpand => {
                let media_ref = state.media.shallow_static_clone();
                if let Some(sess) = state.tab_mut(tab_id) {
                    Self::prune_evicted_downloaded_media(sess, &media_ref);
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let focused_idx = sess.stream.focused_idx;
                    if let Some(grid) = cards.get(focused_idx).and_then(|(_, s)| s.media_grid.as_ref())
                        && !grid.tiles.is_empty()
                    {
                        if grid.sensitive_blurred && !grid.submission_id.is_empty() {
                            sess.revealed_sensitive.insert(grid.submission_id.clone());
                            return out;
                        }
                        let item_key = focused_idx as u64;
                        let targets: Vec<InlineMediaTarget> =
                            collect_inline_media_targets(item_key, grid).collect();
                        if let Some(target_mode) = self.toggle_inline_media_targets(
                            tab_id,
                            sess,
                            &media_ref,
                            &targets,
                            &mut out,
                        ) {
                            out.scroll_intents.push(super::expanded_media_scroll_intent(
                                tab_id,
                                item_key,
                                target_mode != scry_core::MediaExpansionMode::Thumbnail,
                            ));
                        }
                    }
                }
            }
            SharedStreamAction::ToggleAllMediaExpand => {
                let media_ref = state.media.shallow_static_clone();
                if let Some(sess) = state.tab_mut(tab_id) {
                    Self::prune_evicted_downloaded_media(sess, &media_ref);
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let targets: Vec<InlineMediaTarget> = cards
                        .iter()
                        .enumerate()
                        .filter_map(|(idx, (_, spec))| {
                            spec.media_grid.as_ref().map(|grid| (idx as u64, grid))
                        })
                        .flat_map(|(item_key, grid)| collect_inline_media_targets(item_key, grid))
                        .collect();
                    let _ = self.toggle_inline_media_targets(
                        tab_id,
                        sess,
                        &media_ref,
                        &targets,
                        &mut out,
                    );
                }
            }
            SharedStreamAction::FocusFilter => {
                return PluginOutcome::none()
                    .with_focus_target(scry_plugin_sdk::FocusTarget::FilterPostsInput(tab_id));
            }
            SharedStreamAction::OpenInBrowser => {
                let url_opt = state.tab(tab_id).map(|sess| sess.route.canonical_url());
                if let Some(url) = url_opt {
                    return self.update(
                        ctx,
                        state,
                        RedditMessage::OpenLink {
                            tab_id,
                            target: RedditLinkTarget::ExternalUrl(url),
                        },
                    );
                }
            }
            SharedStreamAction::OpenExternalMedia => {
                let media_url = state.tab_mut(tab_id).and_then(|sess| {
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let focused_idx = sess.stream.focused_idx;
                    let (_, spec) = cards.get(focused_idx)?;
                    let grid = spec.media_grid.as_ref()?;
                    if grid.tiles.is_empty() {
                        return None;
                    }
                    let active_idx = if let Some(n) = count {
                        let target = (n as usize)
                            .saturating_sub(1)
                            .min(grid.tiles.len().saturating_sub(1));
                        sess.stream
                            .set_active_attachment_at_path(vec![focused_idx as u64], target);
                        target
                    } else {
                        sess.stream
                            .active_root_attachment(focused_idx as u64, grid.tiles.len())
                    };
                    let tile = grid.tiles.get(active_idx).or_else(|| grid.tiles.first())?;
                    Some(
                        tile.full_key
                            .clone()
                            .unwrap_or_else(|| tile.thumb_key.clone()),
                    )
                });
                if let Some(url) = media_url.filter(|u| !u.trim().is_empty()) {
                    let _ = self.build_media_player().play_url(&url, self.is_sandboxed);
                }
            }
            SharedStreamAction::CopyText => {
                let text_opt = state.tab(tab_id).and_then(|sess| {
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let (_, spec) = cards.get(sess.stream.focused_idx)?;
                    let body: String = spec
                        .body_spans
                        .iter()
                        .map(|s| s.text.as_str())
                        .collect();
                    let trimmed = body.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_string())
                });
                if let Some(txt) = text_opt {
                    out.clipboard_write = Some(scry_plugin_sdk::ClipboardPayload::Text(txt));
                    out.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::success("Copied text"),
                        Some(std::time::Duration::from_secs(2)),
                    );
                }
            }
            SharedStreamAction::OpenBackground
            | SharedStreamAction::OpenPrivate
            | SharedStreamAction::OpenPrivateBackground => {
                let target_opt = state.tab(tab_id).and_then(|sess| {
                    let cur_thread_id = match &sess.route {
                        RedditRoute::Thread { submission_id, .. } => Some(submission_id.as_str()),
                        _ => None,
                    };
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let (_, spec) = cards.get(sess.stream.focused_idx)?;
                    spec.footer_pills.iter().find_map(|p| match &p.action {
                        Some(RedditLinkTarget::Route(r)) => {
                            if let (Some(cur_id), RedditRoute::Thread { submission_id, .. }) =
                                (cur_thread_id, r)
                                && cur_id == submission_id
                            {
                                None
                            } else {
                                Some(r.clone())
                            }
                        }
                        _ => None,
                    })
                });
                if let Some(route) = target_opt {
                    let meta = self.route_meta(&route);
                    let in_background = matches!(
                        action,
                        SharedStreamAction::OpenBackground
                            | SharedStreamAction::OpenPrivateBackground
                    );
                    let force_private = matches!(
                        action,
                        SharedStreamAction::OpenPrivate | SharedStreamAction::OpenPrivateBackground
                    );
                    let nav = if in_background {
                        NavAction::OpenBackground {
                            title: meta.default_title,
                            route,
                        }
                    } else {
                        NavAction::OpenNew {
                            title: meta.default_title,
                            route,
                        }
                    };
                    return if force_private {
                        PluginOutcome::none().with_private_nav(Some(tab_id), nav)
                    } else {
                        PluginOutcome::none().with_nav(Some(tab_id), nav)
                    };
                }
            }
            SharedStreamAction::ZoomMedia => {
                let zoom_target = state.tab_mut(tab_id).and_then(|sess| {
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let focused_idx = sess.stream.focused_idx;
                    let (_, spec) = cards.get(focused_idx)?;
                    let grid = spec.media_grid.as_ref()?;
                    if grid.tiles.is_empty() {
                        return None;
                    }
                    let tile_idx = if let Some(n) = count {
                        let target = (n as usize)
                            .saturating_sub(1)
                            .min(grid.tiles.len().saturating_sub(1));
                        sess.stream
                            .set_active_attachment_at_path(vec![focused_idx as u64], target);
                        target
                    } else {
                        sess.stream
                            .active_root_attachment(focused_idx as u64, grid.tiles.len())
                    };
                    let tile = grid.tiles.get(tile_idx).or_else(|| grid.tiles.first())?;
                    if tile.is_video {
                        return None;
                    }
                    let full_url = tile
                        .full_key
                        .clone()
                        .unwrap_or_else(|| tile.thumb_key.clone());
                    Some((focused_idx as u64, tile_idx, full_url))
                });
                if let Some((item_key, attachment_idx, full_url)) = zoom_target {
                    return self.update(
                        ctx,
                        state,
                        RedditMessage::ToggleMediaZoom {
                            tab_id,
                            item_key,
                            attachment_idx,
                            full_url,
                        },
                    );
                }
            }
            SharedStreamAction::OpenLightbox => {
                let is_private = state.is_tab_private(tab_id);
                let ua = self.effective_user_agent();
                let req_opt = state.tab_mut(tab_id).and_then(|sess| {
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let focused_idx = sess.stream.focused_idx;
                    let mut lb_items: Vec<MediaLightboxItem> = Vec::new();
                    let mut initial_index = 0usize;
                    for (card_i, (card_key, spec)) in cards.iter().enumerate() {
                        let Some(grid) = spec.media_grid.as_ref() else {
                            continue;
                        };
                        let source_key = crate::core::reddit_card_stream_key(card_key);
                        let active_tile = if card_i == focused_idx {
                            if let Some(n) = count {
                                let target = (n as usize)
                                    .saturating_sub(1)
                                    .min(grid.tiles.len().saturating_sub(1));
                                sess.stream
                                    .set_active_attachment_at_path(vec![card_i as u64], target);
                                target
                            } else {
                                sess.stream
                                    .active_root_attachment(card_i as u64, grid.tiles.len())
                            }
                        } else {
                            0
                        };
                        let clamped_tile = active_tile.min(grid.tiles.len().saturating_sub(1));
                        for (tile_i, tile) in grid.tiles.iter().enumerate() {
                            let tk = sess.media_key_for_url(&tile.thumb_key);
                            let fk = tile
                                .full_key
                                .as_deref()
                                .and_then(|u| sess.media_key_for_url(u));
                            let kind = if tile.is_video {
                                CardMediaTileKind::Video
                            } else if tile.is_gif {
                                CardMediaTileKind::Gif
                            } else {
                                CardMediaTileKind::Image
                            };
                            let orig_url_opt = tile
                                .full_key
                                .as_deref()
                                .map(str::trim)
                                .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
                                .map(str::to_string);
                            let (media_key, original_fetcher) = if let Some(full_key) = fk {
                                (full_key, None)
                            } else if kind != CardMediaTileKind::Video
                                && let Some(ref orig_url) = orig_url_opt
                            {
                                let client = self.client.clone();
                                let url_for_task = orig_url.clone();
                                let ua_for_task = ua.clone();
                                let fetcher = LightboxOriginalFetcher::new(move || {
                                    let client = client.clone();
                                    let url = url_for_task.clone();
                                    let ua = ua_for_task.clone();
                                    async move { client.fetch_media_bytes(&url, &ua).await }
                                });
                                (
                                    MediaKey::Ephemeral(format!("lightbox:reddit:{orig_url}")),
                                    Some(fetcher),
                                )
                            } else if let Some(thumb_key) = tk.clone() {
                                (thumb_key, None)
                            } else {
                                continue;
                            };
                            if card_i == focused_idx && tile_i == clamped_tile {
                                initial_index = lb_items.len();
                            }
                            let url = tile
                                .full_key
                                .clone()
                                .unwrap_or_else(|| tile.thumb_key.clone());
                            let suggested_filename = suggested_media_filename(
                                &grid.subreddit,
                                &grid.submission_id,
                                tile_i,
                                &url,
                            );
                            let dims = tile
                                .width
                                .zip(tile.height)
                                .filter(|&(w, h)| w > 0 && h > 0);
                            let title = format!("r/{}", grid.subreddit);
                            let subtitle = match dims {
                                Some((w, h)) => {
                                    format!(
                                        "r/{} · {} · {w}×{h}",
                                        grid.subreddit, grid.submission_id
                                    )
                                }
                                None => format!("r/{} · {}", grid.subreddit, grid.submission_id),
                            };
                            lb_items.push(MediaLightboxItem {
                                media_key,
                                fallback_thumbnail: tk,
                                kind,
                                title,
                                subtitle,
                                suggested_filename,
                                external_url: (!url.trim().is_empty()).then_some(url),
                                natural_dims: dims,
                                original_fetcher,
                                source_item_key: Some(source_key),
                            });
                        }
                    }
                    if lb_items.is_empty() {
                        None
                    } else {
                        Some(MediaLightboxRequest {
                            items: lb_items,
                            initial_index,
                            is_private,
                        })
                    }
                });
                if let Some(req) = req_opt {
                    return PluginOutcome::none().with_open_lightbox(req);
                }
            }
            SharedStreamAction::Activate => {
                // In Catalog mode, pressing Enter while focused on the trailing `Load more` tile
                // triggers pagination directly.
                let catalog_load_more_focused = state.tab(tab_id).is_some_and(|sess| {
                    if sess.effective_listing_view_mode(&self.settings)
                        != scry_core::ListingViewMode::Catalog
                    {
                        return false;
                    }
                    let has_more = sess.listing.as_ref().is_some_and(|p| p.after.is_some());
                    if !has_more {
                        return false;
                    }
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    sess.stream.focused_idx == cards.len()
                });
                if catalog_load_more_focused {
                    let already_loading = state.tab(tab_id).is_some_and(|s| s.loading_more);
                    if !already_loading {
                        return self.update(ctx, state, RedditMessage::LoadMoreListing(tab_id));
                    }
                    return out;
                }
                // Inside a thread, activating any focused card (OP or comment) that has playable
                // video/GIF or inline-expandable image/gallery media plays or expands it directly
                // instead of doing nothing or opening `i.redd.it` in the external web browser.
                // External link posts (`is_external_link`) still fall through to open their URL.
                let is_thread_focused_media = state.tab(tab_id).is_some_and(|sess| {
                    if !matches!(sess.route, RedditRoute::Thread { .. }) {
                        return false;
                    }
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    cards
                        .get(sess.stream.focused_idx)
                        .and_then(|(_, spec)| spec.media_grid.as_ref())
                        .is_some_and(|grid| {
                            !grid.tiles.is_empty()
                                && grid.tiles.iter().any(|t| !t.is_external_link)
                        })
                });
                if is_thread_focused_media
                    && let Some(msg_opt) =
                        self.resolve_focused_media_inline_action(&mut state, tab_id, count)
                {
                    return match msg_opt {
                        Some(msg) => self.update(ctx, state, msg),
                        None => out,
                    };
                }
                let target_opt = state.tab(tab_id).and_then(|sess| {
                    let cur_thread_id = match &sess.route {
                        RedditRoute::Thread { submission_id, .. } => Some(submission_id.as_str()),
                        _ => None,
                    };
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let (_, spec) = cards.get(sess.stream.focused_idx)?;
                    spec.footer_pills.iter().find_map(|p| {
                        let act = p.action.as_ref()?;
                        if let (
                            Some(cur_id),
                            RedditLinkTarget::Route(RedditRoute::Thread { submission_id, .. }),
                        ) = (cur_thread_id, act)
                            && cur_id == submission_id
                        {
                            return None;
                        }
                        Some(act.clone())
                    })
                });
                if let Some(target) = target_opt {
                    return self.update(ctx, state, RedditMessage::OpenLink { tab_id, target });
                }
            }
            SharedStreamAction::Refresh => {
                return self.update(ctx, state, RedditMessage::RefreshTab(tab_id));
            }
            SharedStreamAction::CopyUrl => {
                let url_opt = state.tab(tab_id).and_then(|sess| {
                    if let Some(ref th) = sess.thread {
                        let permalink = th.submission.permalink.trim();
                        if !permalink.is_empty() {
                            return Some(if permalink.starts_with("http") {
                                permalink.to_string()
                            } else {
                                format!("https://www.reddit.com{permalink}")
                            });
                        }
                    }
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let (_, spec) = cards.get(sess.stream.focused_idx)?;
                    spec.footer_pills.iter().find_map(|p| match &p.action {
                        Some(RedditLinkTarget::ExternalUrl(u)) => Some(u.clone()),
                        Some(RedditLinkTarget::Route(r)) => Some(r.canonical_url()),
                        _ => None,
                    })
                });
                if let Some(url) = url_opt.filter(|u| !u.trim().is_empty()) {
                    out.clipboard_write = Some(scry_plugin_sdk::ClipboardPayload::Text(url));
                    out.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::success("Copied URL"),
                        Some(std::time::Duration::from_secs(2)),
                    );
                }
            }
            SharedStreamAction::CopyMedia => {
                let payload_opt = state.tab(tab_id).and_then(|sess| {
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let focused_idx = sess.stream.focused_idx;
                    let (_, spec) = cards.get(focused_idx)?;
                    let grid = spec.media_grid.as_ref()?;
                    let active_idx = sess
                        .stream
                        .active_root_attachment(focused_idx as u64, grid.tiles.len());
                    let tile = grid.tiles.get(active_idx).or_else(|| grid.tiles.first())?;
                    let url = tile
                        .full_key
                        .clone()
                        .unwrap_or_else(|| tile.thumb_key.clone());
                    if let Some(path) = sess
                        .media_key_for_url(&url)
                        .as_ref()
                        .and_then(MediaKey::as_disk_path)
                        .filter(|p| p.is_file())
                    {
                        Some(scry_plugin_sdk::ClipboardPayload::Files(vec![
                            path.to_path_buf(),
                        ]))
                    } else if !url.trim().is_empty() {
                        Some(scry_plugin_sdk::ClipboardPayload::Text(url))
                    } else {
                        None
                    }
                });
                if let Some(payload) = payload_opt {
                    let msg = match &payload {
                        scry_plugin_sdk::ClipboardPayload::Files(_) => "Copied media",
                        _ => "Copied media URL",
                    };
                    out.clipboard_write = Some(payload);
                    out.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::success(msg),
                        Some(std::time::Duration::from_secs(2)),
                    );
                }
            }
            SharedStreamAction::ScreenshotSelected => {
                return PluginOutcome::none().with_stream_screenshot(
                    StreamScreenshotIntent::Capture {
                        tab_id,
                        scope: ScreenshotCaptureScope::SelectedOrFocused,
                    },
                );
            }
            SharedStreamAction::ScreenshotStream => {
                return PluginOutcome::none().with_stream_screenshot(
                    StreamScreenshotIntent::Capture {
                        tab_id,
                        scope: ScreenshotCaptureScope::FullStream,
                    },
                );
            }
            SharedStreamAction::ScreenshotSaveAs => {
                return PluginOutcome::none()
                    .with_stream_screenshot(StreamScreenshotIntent::SaveAs { tab_id });
            }
            SharedStreamAction::TogglePostNesting | SharedStreamAction::ToggleRootNesting => {
                // Threaded mode:
                //   `c` (`TogglePostNesting`): on OP (0) toggle collapse of all top-level comments;
                //     on any comment toggle collapse of that focused comment.
                //   `C` (`ToggleRootNesting` / `Shift+c`): on OP (0) toggle collapse of all
                //     top-level comments; on any comment toggle its top-level (`depth == 0`) root.
                // Flat mode (Chan/X-style inline reply nesting):
                //   `c` (`TogglePostNesting`): on OP (0) toggle inline replies for all top-level
                //     comments; on any comment (root or inline-nested) toggle its inline replies.
                //   `C` (`ToggleRootNesting` / `Shift+c`): on OP (0) toggle all inline replies;
                //     on any comment always toggle its root comment's inline replies.
                let toggle_root = action == SharedStreamAction::ToggleRootNesting;
                let is_flat = state.tab(tab_id).is_some_and(|sess| {
                    sess.thread.is_some()
                        && sess.effective_thread_view_mode(&self.settings)
                            == RedditThreadViewMode::Flat
                });
                if is_flat {
                    let flat_target = state.tab(tab_id).and_then(|sess| {
                        sess.thread.as_ref()?;
                        if sess.stream.is_selected_only() {
                            return None;
                        }
                        let idx = sess.stream.focused_idx;
                        let cards =
                            sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                        let key = &cards.get(idx)?.0;
                        if key.starts_with("sub:") {
                            Some(None)
                        } else {
                            let path = RedditTabSession::parse_flat_comment_path(key)?;
                            let target_path = if toggle_root {
                                vec![path[0].clone()]
                            } else {
                                path
                            };
                            Some(Some(target_path))
                        }
                    });
                    match flat_target {
                        Some(None) => {
                            if let Some(sess) = state.tab_mut(tab_id) {
                                let expanded_all = sess.toggle_all_flat_replies(&self.settings);
                                sess.stream.focused_idx = 0;
                                out.scroll_intents.push(ScrollIntent {
                                    tab_id,
                                    scroller: StreamScrollerKind::Primary,
                                    op: ScrollOp::AlignItem {
                                        item_key: 0,
                                        sub_path: None,
                                        slot: ScrollSlot::Card,
                                        mode: if expanded_all {
                                            ScrollAlignMode::ExpandedCard
                                        } else {
                                            ScrollAlignMode::CollapsedCard
                                        },
                                    },
                                });
                            }
                        }
                        Some(Some(path)) => {
                            return self.update(
                                ctx,
                                state,
                                RedditMessage::ToggleFlatReplies { tab_id, path },
                            );
                        }
                        None => {}
                    }
                    return out;
                }
                let action_target = state.tab(tab_id).and_then(|sess| {
                    sess.thread.as_ref()?;
                    let idx = sess.stream.focused_idx;
                    if idx == 0 {
                        Some(None)
                    } else if toggle_root {
                        sess.find_top_level_ancestor_comment_id(&self.settings, idx as u64)
                            .map(Some)
                    } else {
                        let cards =
                            sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                        let key = &cards.get(idx)?.0;
                        key.strip_prefix("c:").map(|s| Some(s.to_string()))
                    }
                });
                match action_target {
                    Some(None) => {
                        if let Some(sess) = state.tab_mut(tab_id)
                            && let Some(collapsed_all) = sess.toggle_all_top_level_comments()
                        {
                            sess.stream.focused_idx = 0;
                            out.scroll_intents.push(ScrollIntent {
                                tab_id,
                                scroller: StreamScrollerKind::Primary,
                                op: ScrollOp::AlignItem {
                                    item_key: 0,
                                    sub_path: None,
                                    slot: ScrollSlot::Card,
                                    mode: if collapsed_all {
                                        ScrollAlignMode::CollapsedCard
                                    } else {
                                        ScrollAlignMode::ExpandedCard
                                    },
                                },
                            });
                        }
                    }
                    Some(Some(cid)) => {
                        return self.update(
                            ctx,
                            state,
                            RedditMessage::ToggleCollapseComment {
                                tab_id,
                                comment_id: cid,
                            },
                        );
                    }
                    None => {}
                }
            }
            SharedStreamAction::CloseNested => {
                // Flat mode: dismiss the parent's inline expansion when focused inside an
                // inline-nested reply (returning focus to the parent), or collapse a top-level
                // comment's expanded inline replies.
                let flat_close_path = state.tab(tab_id).and_then(|sess| {
                    if sess.thread.is_none()
                        || sess.effective_thread_view_mode(&self.settings)
                            != RedditThreadViewMode::Flat
                    {
                        return None;
                    }
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let path = RedditTabSession::parse_flat_comment_path(
                        &cards.get(sess.stream.focused_idx)?.0,
                    )?;
                    if path.len() >= 2 {
                        Some(path[..path.len() - 1].to_vec())
                    } else if sess.flat_expanded_replies.contains(&path) {
                        Some(path)
                    } else {
                        None
                    }
                });
                if let Some(path) = flat_close_path {
                    return self.update(
                        ctx,
                        state,
                        RedditMessage::ToggleFlatReplies { tab_id, path },
                    );
                }
                // Threaded mode `d`: collapse focused comment and advance focus:
                // next sibling -> prev sibling -> parent comment -> OP (0).
                if let Some(sess) = state.tab_mut(tab_id)
                    && sess.thread.is_some()
                    && sess.effective_thread_view_mode(&self.settings)
                        == RedditThreadViewMode::Threaded
                {
                    let cur_idx = sess.stream.focused_idx as u64;
                    if let Some((cid, target_opt)) =
                        sess.find_close_nested_target(&self.settings, cur_idx)
                    {
                        sess.collapsed_comments.insert(cid);
                        let (next_idx, is_down) = match target_opt {
                            Some((target_card_key, is_down)) => {
                                let cards = sess.project_cards(
                                    &self.settings,
                                    TimestampDisplayMode::SystemTime,
                                );
                                let idx = cards
                                    .iter()
                                    .position(|(k, _)| k == &target_card_key)
                                    .unwrap_or(0);
                                (idx, is_down)
                            }
                            None => (0, false),
                        };
                        sess.stream.focused_idx = next_idx;
                        out.scroll_intents.push(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: next_idx as u64,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::FocusStep { is_down },
                            },
                        });
                    }
                }
            }
            SharedStreamAction::JumpToNestedPost => {
                // `T`: open focused comment's canonical permalink in a child tab.
                let nav_route = state.tab(tab_id).and_then(|sess| {
                    let tree = sess.thread.as_ref()?;
                    let idx = sess.stream.focused_idx;
                    if idx == 0 {
                        return None;
                    }
                    let cards =
                        sess.project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                    let path = RedditTabSession::parse_flat_comment_path(&cards.get(idx)?.0)?;
                    let cid = path.last()?.as_str();
                    let comment = find_comment_in_nodes(&tree.roots, cid)?;
                    let permalink = comment.permalink.trim();
                    let url =
                        if permalink.starts_with("http://") || permalink.starts_with("https://") {
                            permalink.to_string()
                        } else if !permalink.is_empty() {
                            if permalink.starts_with('/') {
                                format!("https://www.reddit.com{permalink}")
                            } else {
                                format!("https://www.reddit.com/{permalink}")
                            }
                        } else {
                            format!(
                                "https://www.reddit.com/r/{}/comments/{}/_/{}/",
                                tree.submission.subreddit, tree.submission.id, comment.id
                            )
                        };
                    Some(RedditRoute::parse(&url).unwrap_or_else(|| RedditRoute::Thread {
                        subreddit: tree.submission.subreddit.clone(),
                        submission_id: tree.submission.id.clone(),
                        slug: None,
                        comment_id: Some(comment.id.clone()),
                        sort: None,
                    }))
                });
                if let Some(route) = nav_route {
                    let title = route.default_title();
                    out.nav_actions
                        .push((Some(tab_id), NavAction::OpenNew { title, route }));
                }
            }
            other => {
                if let Some(nested_cmd) = other.as_nested_stream_command() {
                    struct RedditFlatTreeSnapshot {
                        neighbors_by_idx: Vec<Option<FlatTreeNeighbors>>,
                        last_top_level: Option<usize>,
                    }

                    impl FlatNestedTree for RedditFlatTreeSnapshot {
                        fn neighbors(&self, idx: usize) -> Option<FlatTreeNeighbors> {
                            self.neighbors_by_idx.get(idx).copied().flatten()
                        }

                        fn last_top_level_idx(&self) -> Option<usize> {
                            self.last_top_level
                        }
                    }

                    fn build_reddit_flat_tree_snapshot(
                        sess: &RedditTabSession,
                        settings: &crate::RedditSettings,
                        key_count: usize,
                    ) -> (RedditFlatTreeSnapshot, Option<String>) {
                        let mut neighbors_by_idx = vec![None; key_count];
                        let Some((_, roots)) =
                            sess.project_thread_tree(settings, TimestampDisplayMode::SystemTime)
                        else {
                            return (
                                RedditFlatTreeSnapshot {
                                    neighbors_by_idx,
                                    last_top_level: None,
                                },
                                None,
                            );
                        };
                        if !neighbors_by_idx.is_empty() {
                            neighbors_by_idx[0] = Some(FlatTreeNeighbors {
                                parent_idx: None,
                                first_child_idx: roots.first().map(|n| n.item_key as usize),
                                prev_sibling_idx: None,
                                next_sibling_idx: None,
                            });
                        }
                        let mut focused_comment_id = None;
                        let target_idx = if key_count == 0 {
                            0
                        } else {
                            sess.stream.focused_idx.min(key_count - 1)
                        };
                        fn walk(
                            siblings: &[crate::core::RedditNestedCardNode],
                            parent_idx: Option<usize>,
                            target_idx: usize,
                            out: &mut [Option<FlatTreeNeighbors>],
                            focused_comment_id: &mut Option<String>,
                        ) {
                            for (i, node) in siblings.iter().enumerate() {
                                let idx = node.item_key as usize;
                                if idx == target_idx {
                                    *focused_comment_id =
                                        node.card_key.strip_prefix("c:").map(str::to_string);
                                }
                                if let Some(slot) = out.get_mut(idx) {
                                    *slot = Some(FlatTreeNeighbors {
                                        parent_idx,
                                        first_child_idx: node
                                            .children
                                            .first()
                                            .map(|c| c.item_key as usize),
                                        prev_sibling_idx: i
                                            .checked_sub(1)
                                            .and_then(|pi| siblings.get(pi))
                                            .map(|n| n.item_key as usize),
                                        next_sibling_idx: siblings
                                            .get(i + 1)
                                            .map(|n| n.item_key as usize),
                                    });
                                }
                                walk(
                                    &node.children,
                                    Some(idx),
                                    target_idx,
                                    out,
                                    focused_comment_id,
                                );
                            }
                        }
                        walk(
                            &roots,
                            None,
                            target_idx,
                            &mut neighbors_by_idx,
                            &mut focused_comment_id,
                        );
                        let last_top_level = roots.last().map(|n| n.item_key as usize);
                        (
                            RedditFlatTreeSnapshot {
                                neighbors_by_idx,
                                last_top_level,
                            },
                            focused_comment_id,
                        )
                    }

                    let mut deferred_link_target: Option<RedditLinkTarget> = None;
                    if let Some(sess) = state.tab_mut(tab_id) {
                        // In Catalog grid mode on listing routes, map h/j/k/l to 2D grid stepping.
                        if sess.effective_listing_view_mode(&self.settings)
                            == scry_core::ListingViewMode::Catalog
                        {
                            let grid_nav_2d = sess
                                .effective_catalog_navigation_mode(&self.settings)
                                .is_2d();
                            let has_load_more =
                                sess.listing.as_ref().is_some_and(|p| p.after.is_some());
                            let cards = sess.project_cards(
                                &self.settings,
                                TimestampDisplayMode::SystemTime,
                            );
                            if nested_cmd == NestedStreamCommand::Stream(StreamCommand::ToggleSelection)
                                && sess.stream.focused_idx >= cards.len()
                            {
                                return out;
                            }
                            let total_tiles = cards.len() + usize::from(has_load_more);
                            let target_and_dir: Option<(usize, bool)> = match nested_cmd {
                                NestedStreamCommand::Stream(StreamCommand::Top) => {
                                    if total_tiles == 0 {
                                        None
                                    } else {
                                        let idx = count
                                            .map(|c| {
                                                (c.saturating_sub(1) as usize)
                                                    .min(total_tiles - 1)
                                            })
                                            .unwrap_or(0);
                                        Some((idx, false))
                                    }
                                }
                                NestedStreamCommand::Stream(StreamCommand::Bottom) => {
                                    if total_tiles == 0 {
                                        None
                                    } else {
                                        let idx = count
                                            .map(|c| {
                                                (c.saturating_sub(1) as usize)
                                                    .min(total_tiles - 1)
                                            })
                                            .unwrap_or(total_tiles - 1);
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
                                        if total_tiles == 0 {
                                            return None;
                                        }
                                        let cols = scry_plugin_sdk::compute_live_catalog_columns(
                                            sess.stream.viewport_width,
                                            ctx.window_size.width,
                                            1,
                                        );
                                        let cur = sess.stream.focused_idx.min(total_tiles - 1);
                                        let next = scry_core::step_catalog_grid(
                                            cur,
                                            total_tiles,
                                            cols,
                                            dir,
                                            grid_nav_2d,
                                            count.unwrap_or(1).max(1) as usize,
                                        );
                                        let is_down = matches!(
                                            dir,
                                            scry_core::CatalogGridDir::Down
                                                | scry_core::CatalogGridDir::Right
                                        );
                                        Some((next, is_down))
                                    })
                                }
                            };
                            if let Some((next, is_down)) = target_and_dir {
                                let _ = sess.stream.set_focus(next, None);
                                let item_key = if let Some((k, _)) = cards.get(next) {
                                    reddit_card_stream_key(k)
                                } else {
                                    scry_core::CATALOG_LOAD_MORE_ITEM_KEY
                                };
                                out.scroll_intents.push(ScrollIntent {
                                    tab_id,
                                    scroller: StreamScrollerKind::Primary,
                                    op: ScrollOp::AlignItem {
                                        item_key,
                                        sub_path: None,
                                        slot: ScrollSlot::Card,
                                        mode: ScrollAlignMode::FocusStep { is_down },
                                    },
                                });
                                return out;
                            }
                        }
                        let is_threaded = sess.thread.is_some()
                            && !sess.stream.is_selected_only()
                            && sess.effective_thread_view_mode(&self.settings)
                                == RedditThreadViewMode::Threaded;
                        let use_flat_tree = is_threaded
                            || (sess.thread.is_some()
                                && !sess.stream.is_selected_only()
                                && !matches!(nested_cmd, NestedStreamCommand::Stream(_)));
                        let cards = sess
                            .project_cards(&self.settings, TimestampDisplayMode::SystemTime);
                        let keys: Vec<u64> = cards
                            .iter()
                            .map(|(k, _)| reddit_card_stream_key(k))
                            .collect();
                        let cur_idx = if keys.is_empty() {
                            0
                        } else {
                            sess.stream.focused_idx.min(keys.len() - 1)
                        };

                        let mut nav_comment_id: Option<String> = None;
                        let mut res: NestedStreamOutcome<String> = if use_flat_tree {
                            let needs_tree = matches!(
                                nested_cmd,
                                NestedStreamCommand::Stream(
                                    StreamCommand::Next
                                        | StreamCommand::Prev
                                        | StreamCommand::Bottom
                                ) | NestedStreamCommand::NestParent
                                    | NestedStreamCommand::NestChild
                                    | NestedStreamCommand::NestRoot
                                    | NestedStreamCommand::NestExpandSubtree
                            );
                            let snap = if needs_tree {
                                let (snap, cid) = build_reddit_flat_tree_snapshot(
                                    sess,
                                    &self.settings,
                                    keys.len(),
                                );
                                nav_comment_id = cid;
                                snap
                            } else {
                                RedditFlatTreeSnapshot {
                                    neighbors_by_idx: Vec::new(),
                                    last_top_level: None,
                                }
                            };
                            sess.stream.execute_flat_nested_command_with_count(
                                nested_cmd,
                                count,
                                &keys,
                                &snap,
                                80.0,
                            )
                        } else if let NestedStreamCommand::Stream(cmd) = nested_cmd {
                            sess.stream
                                .execute_command_with_count(cmd, count, &keys, 80.0)
                                .into()
                        } else {
                            NestedStreamOutcome::default()
                        };

                        // Reddit-specific `l` fallback:
                        // - Flat mode: auto-expand direct replies inline and step into the first child.
                        // - Threaded mode: uncollapse a collapsed comment and enter its first child,
                        //   or expand a focused `more` stub.
                        if nested_cmd == NestedStreamCommand::NestChild && !res.handled {
                            let is_flat_mode = sess.thread.is_some()
                                && sess.effective_thread_view_mode(&self.settings)
                                    == RedditThreadViewMode::Flat;
                            let expanded_for_child = if is_flat_mode
                                && !sess.stream.is_selected_only()
                                && let Some(card_key) = cards.get(cur_idx).map(|(k, _)| k.as_str())
                                && let Some(path) =
                                    RedditTabSession::parse_flat_comment_path(card_key)
                                && !sess.flat_expanded_replies.contains(&path)
                            {
                                sess.toggle_flat_replies_at_path(path, &self.settings)
                            } else if let Some(ref cid) = nav_comment_id {
                                sess.collapsed_comments.remove(cid)
                            } else {
                                false
                            };
                            if expanded_for_child {
                                let next_cards = sess.project_cards(
                                    &self.settings,
                                    TimestampDisplayMode::SystemTime,
                                );
                                let next_keys: Vec<u64> = next_cards
                                    .iter()
                                    .map(|(k, _)| reddit_card_stream_key(k))
                                    .collect();
                                let (snap, _) = build_reddit_flat_tree_snapshot(
                                    sess,
                                    &self.settings,
                                    next_keys.len(),
                                );
                                res = sess.stream.execute_flat_nested_command(
                                    NestedStreamCommand::NestChild,
                                    &next_keys,
                                    &snap,
                                    80.0,
                                );
                            } else {
                                deferred_link_target = cards.get(cur_idx).and_then(|(_, spec)| {
                                    spec.footer_pills.iter().find_map(|p| {
                                        matches!(p.action, Some(RedditLinkTarget::LoadMore { .. }))
                                            .then(|| p.action.clone())
                                            .flatten()
                                    })
                                });
                            }
                        }

                        // Reddit-specific `L` (`NestExpandSubtree`): strictly local-only capped
                        // full subtree expansion in Flat mode or full subtree uncollapse in
                        // Threaded mode (never fetches `MoreComments` stubs).
                        if nested_cmd == NestedStreamCommand::NestExpandSubtree
                            && !res.handled
                            && !sess.stream.is_selected_only()
                            && sess.thread.is_some()
                        {
                            let is_flat_mode = sess.effective_thread_view_mode(&self.settings)
                                == RedditThreadViewMode::Flat;
                            if is_flat_mode {
                                if let Some(card_key) = cards.get(cur_idx).map(|(k, _)| k.as_str())
                                    && let Some(path) =
                                        RedditTabSession::parse_flat_comment_path(card_key)
                                {
                                    let added =
                                        sess.expand_full_flat_subtree_at_path(path, &self.settings);
                                    if added > 0 {
                                        res.handled = true;
                                        res.changed = true;
                                    }
                                }
                            } else if let Some(cid) = nav_comment_id.as_deref() {
                                let uncollapsed = sess.uncollapse_full_subtree(cid);
                                if uncollapsed > 0 {
                                    res.handled = true;
                                    res.changed = true;
                                }
                            }
                        }

                        // Flat mode `h` fallback at depth 0: jump to chronological parent comment
                        // via the existing `JumpToComment` path (which records jump-list history).
                        if nested_cmd == NestedStreamCommand::NestParent
                            && !res.handled
                            && !sess.stream.is_selected_only()
                            && sess.thread.is_some()
                            && sess.effective_thread_view_mode(&self.settings)
                                == RedditThreadViewMode::Flat
                            && let Some((card_key, _)) = cards.get(cur_idx)
                            && let Some(path) = RedditTabSession::parse_flat_comment_path(card_key)
                            && path.len() == 1
                            && let Some(ref tree) = sess.thread
                            && let Some(comment) = tree
                                .flatten_chronological()
                                .into_iter()
                                .find(|c| c.id == path[0])
                        {
                            let parent_cid = comment
                                .parent_id
                                .strip_prefix("t1_")
                                .unwrap_or("")
                                .to_string();
                            deferred_link_target =
                                Some(RedditLinkTarget::JumpToComment(parent_cid));
                        }

                        let is_catalog = sess.effective_listing_view_mode(&self.settings)
                            == scry_core::ListingViewMode::Catalog;
                        if let Some(intent) = nested_stream_outcome_to_scroll_intent(
                            tab_id,
                            StreamScrollerKind::Primary,
                            &res,
                            |idx| {
                                if is_catalog {
                                    keys.get(idx).copied()
                                } else {
                                    Some(idx as u64)
                                }
                            },
                            |_| None,
                        ) {
                            out.scroll_intents.push(intent);
                        }
                    }
                    if let Some(target) = deferred_link_target {
                        return self.update(
                            ctx,
                            state,
                            RedditMessage::OpenLink { tab_id, target },
                        );
                    }
                }
            }
        }

        out
    }
}
