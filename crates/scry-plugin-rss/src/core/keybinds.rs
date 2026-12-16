//! Keybind dispatch (`PluginEvent::KeybindAction`) for [`super::RssCore`].

use scry_core::{CardMediaTileKind, MediaKey, NavAction, SharedStreamAction};
use scry_plugin_sdk::plugin::{PluginCore, PluginOutcome, PluginStateRef, PluginUpdateContext};
use scry_plugin_sdk::{
    ClipboardPayload, LightboxOriginalFetcher, MediaLightboxItem, MediaLightboxRequest,
    StreamScrollerKind,
    open_local_folder, sanitize_saved_media_filename,
};

use crate::model::RssRoute;

use super::{RssCore, RssMessage, RssTabSession};

impl RssCore {
    pub(super) fn handle_keybind_action(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, RssRoute, RssTabSession>,
        action_id: &str,
        count: Option<u32>,
    ) -> PluginOutcome<RssRoute, RssMessage> {
        let mut out = PluginOutcome::none();
        let Some(tab_id) = ctx.active_tab else {
            return out;
        };

        if action_id == "toggle_entry_read" {
            let target = state
                .tab(tab_id)
                .and_then(|sess| sess.focused_entry())
                .map(|e| (e.feed_url.clone(), e.entry_id.clone()));
            if let Some((feed_url, entry_id)) = target {
                return self.update(
                    ctx,
                    state,
                    RssMessage::ToggleEntryRead {
                        tab_id,
                        feed_url,
                        entry_id,
                    },
                );
            }
            return out;
        }

        if action_id == "toggle_unread_only" {
            return self.update(ctx, state, RssMessage::ToggleUnreadOnly(tab_id));
        }

        if action_id == "mark_all_read" {
            return self.update(ctx, state, RssMessage::MarkFeedAllRead(tab_id));
        }

        if action_id == "toggle_subscribe" {
            if let Some(RssRoute::Feed { url }) = state.tab(tab_id).map(|s| s.route.clone()) {
                let is_sub = self
                    .store
                    .list_subscriptions()
                    .unwrap_or_default()
                    .iter()
                    .any(|s| s.feed_url == url);
                if is_sub {
                    return self.update(
                        ctx,
                        state,
                        RssMessage::UnsubscribeFeed {
                            tab_id,
                            feed_url: url,
                        },
                    );
                }
                return self.update(ctx, state, RssMessage::SubscribeCurrentFeed(tab_id));
            }
            return out;
        }

        let Some(action) = SharedStreamAction::from_action_id(action_id) else {
            return out;
        };

        match action {
            SharedStreamAction::Refresh => {
                return self.update(ctx, state, RssMessage::RefreshTab(tab_id));
            }
            SharedStreamAction::ToggleArchiveThread => {
                return self.update(ctx, state, RssMessage::ToggleArchiveFeed(tab_id));
            }
            SharedStreamAction::ArchiveThreadFullMedia => {
                return self.update(ctx, state, RssMessage::ArchiveFeedFullMedia(tab_id));
            }
            SharedStreamAction::OpenFileExplorer => {
                let is_priv = state.is_tab_private(tab_id);
                if let Some(target) = self.resolve_file_explorer_target(is_priv)
                    && !self.is_sandboxed
                {
                    let _ = open_local_folder(&target);
                }
            }
            SharedStreamAction::FocusFilter => {
                return PluginOutcome::none()
                    .with_focus_target(scry_plugin_sdk::FocusTarget::FilterPostsInput(tab_id));
            }
            SharedStreamAction::OpenBackground
            | SharedStreamAction::OpenPrivate
            | SharedStreamAction::OpenPrivateBackground => {
                let target = state
                    .tab(tab_id)
                    .and_then(|sess| sess.focused_entry())
                    .map(|e| RssRoute::Article {
                        feed_url: e.feed_url.clone(),
                        entry_id: e.entry_id.clone(),
                    });
                if let Some(route) = target {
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
            SharedStreamAction::SaveFocusedMedia | SharedStreamAction::SaveFocusedMediaAs => {
                let save_as = action == SharedStreamAction::SaveFocusedMediaAs;
                let ua = self.effective_user_agent();
                let req_opt = state.tab(tab_id).and_then(|sess| {
                    let entry = sess.focused_entry()?;
                    let media_url = entry.media_url.clone()?;
                    if media_url.trim().is_empty() {
                        return None;
                    }
                    let cached_key = sess.media_key_for_url(&media_url);
                    let disk_candidates: Vec<std::path::PathBuf> = cached_key
                        .as_ref()
                        .and_then(MediaKey::as_disk_path)
                        .filter(|p| p.is_file())
                        .map(|p| vec![p.to_path_buf()])
                        .unwrap_or_default();
                    let suggested_filename = sanitize_saved_media_filename(
                        media_url
                            .rsplit('/')
                            .next()
                            .and_then(|s| s.split('?').next())
                            .unwrap_or("media.jpg"),
                    );
                    let client = self.client.clone();
                    let fetch_url = media_url.clone();
                    let ua_for_task = ua.clone();
                    let remote_fetcher = Some(LightboxOriginalFetcher::new(move || {
                        let client = client.clone();
                        let url = fetch_url.clone();
                        let ua = ua_for_task.clone();
                        async move { client.fetch_media_bytes(&url, &ua).await }
                    }));
                    Some(scry_plugin_sdk::SavedMediaExportRequest {
                        tab_id: Some(tab_id),
                        cached_key,
                        fallback_key: None,
                        disk_candidates,
                        remote_fetcher,
                        suggested_filename,
                        save_as,
                        from_lightbox: false,
                    })
                });
                if let Some(req) = req_opt {
                    return PluginOutcome::none().with_saved_media_export(req);
                }
            }
            SharedStreamAction::ToggleInlineExpand | SharedStreamAction::TogglePostMediaExpand => {
                let target_key = state
                    .tab(tab_id)
                    .and_then(|sess| sess.focused_entry())
                    .filter(|e| e.media_url.is_some())
                    .map(|e| e.key);
                if let Some(entry_key) = target_key {
                    return self.update(
                        ctx,
                        state,
                        RssMessage::ToggleMediaExpand { tab_id, entry_key },
                    );
                }
            }
            SharedStreamAction::ToggleAllMediaExpand => {
                let media_ref = state.media.shallow_static_clone();
                if let Some(sess) = state.tab_mut(tab_id) {
                    let media_entries: Vec<(u64, String)> = sess
                        .visible_entry_indices()
                        .into_iter()
                        .filter_map(|idx| sess.entries.get(idx))
                        .filter_map(|e| e.media_url.as_ref().map(|u| (e.key, u.clone())))
                        .collect();
                    if !media_entries.is_empty() {
                        let all_expanded = media_entries.iter().all(|(key, _)| {
                            sess.stream.media_expansion_mode(*key, None).is_expanded()
                        });
                        let target_mode = if all_expanded {
                            scry_core::MediaExpansionMode::Thumbnail
                        } else {
                            scry_core::MediaExpansionMode::Fit
                        };
                        for (key, url) in &media_entries {
                            sess.stream.set_media_expansion_mode(*key, None, target_mode);
                            if let Some(mk) = sess.media_key_for_url(url) {
                                if target_mode.is_expanded() {
                                    media_ref.pin_tab_expanded(tab_id, &mk);
                                } else {
                                    media_ref.notify_media_collapsed(Some(tab_id), &mk);
                                }
                            }
                        }
                    }
                }
            }
            SharedStreamAction::ZoomMedia => {
                let target_key = state
                    .tab(tab_id)
                    .and_then(|sess| sess.focused_entry())
                    .filter(|e| {
                        e.media_url
                            .as_deref()
                            .is_some_and(|u| super::rss_media_tile_kind(u) == CardMediaTileKind::Image)
                    })
                    .map(|e| e.key);
                if let Some(entry_key) = target_key {
                    return self.update(
                        ctx,
                        state,
                        RssMessage::ToggleMediaZoom { tab_id, entry_key },
                    );
                }
            }
            SharedStreamAction::Activate => {
                let target = state
                    .tab(tab_id)
                    .and_then(|sess| sess.focused_entry())
                    .map(|e| (e.feed_url.clone(), e.entry_id.clone()));
                if let Some((feed_url, entry_id)) = target {
                    return self.update(
                        ctx,
                        state,
                        RssMessage::OpenArticle {
                            tab_id,
                            feed_url,
                            entry_id,
                        },
                    );
                }
            }
            SharedStreamAction::OpenInBrowser => {
                let url_opt = state
                    .tab(tab_id)
                    .and_then(|sess| sess.focused_entry())
                    .and_then(|e| e.link.clone());
                if let Some(url) = url_opt {
                    return self.update(
                        ctx,
                        state,
                        RssMessage::OpenExternalUrl { tab_id, url },
                    );
                }
            }
            SharedStreamAction::OpenExternalMedia => {
                let url_opt = state
                    .tab(tab_id)
                    .and_then(|sess| sess.focused_entry())
                    .and_then(|e| e.media_url.clone());
                if let Some(url) = url_opt {
                    return self.update(
                        ctx,
                        state,
                        RssMessage::OpenExternalUrl { tab_id, url },
                    );
                }
            }
            SharedStreamAction::CopyText => {
                let text_opt = state
                    .tab(tab_id)
                    .and_then(|sess| sess.focused_entry())
                    .map(|e| {
                        let body = e.body_text();
                        if body.is_empty() {
                            e.title.clone()
                        } else {
                            format!("{}\n\n{}", e.title, body)
                        }
                    });
                if let Some(text) = text_opt {
                    out.clipboard_write = Some(ClipboardPayload::Text(text));
                    out.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::success("Copied text"),
                        Some(std::time::Duration::from_secs(2)),
                    );
                }
            }
            SharedStreamAction::CopyUrl => {
                let url_opt = state.tab(tab_id).and_then(|sess| {
                    sess.focused_entry()
                        .and_then(|e| e.link.clone().or_else(|| Some(e.feed_url.clone())))
                });
                if let Some(url) = url_opt.filter(|u| !u.trim().is_empty()) {
                    out.clipboard_write = Some(ClipboardPayload::Text(url));
                    out.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::success("Copied URL"),
                        Some(std::time::Duration::from_secs(2)),
                    );
                }
            }
            SharedStreamAction::CopyMedia => {
                let media_opt = state.tab(tab_id).and_then(|sess| {
                    let entry = sess.focused_entry()?;
                    let media_url = entry.media_url.as_ref()?;
                    if let Some(path) = sess
                        .media_key_for_url(media_url)
                        .as_ref()
                        .and_then(MediaKey::as_disk_path)
                        .filter(|p| p.is_file())
                    {
                        Some(ClipboardPayload::Files(vec![path.to_path_buf()]))
                    } else {
                        Some(ClipboardPayload::Text(media_url.clone()))
                    }
                });
                if let Some(payload) = media_opt {
                    let msg = match &payload {
                        ClipboardPayload::Files(_) => "Copied media",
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
            SharedStreamAction::OpenLightbox => {
                let is_private = state.is_tab_private(tab_id);
                let ua = self.effective_user_agent();
                let req_opt = state.tab(tab_id).and_then(|sess| {
                    let visible = sess.visible_entry_indices();
                    let focused_idx = sess.stream.focused_idx;
                    let mut lb_items: Vec<MediaLightboxItem> = Vec::new();
                    let mut initial_index = 0usize;
                    for (card_i, &entry_idx) in visible.iter().enumerate() {
                        let Some(entry) = sess.entries.get(entry_idx) else {
                            continue;
                        };
                        let Some(ref media_url) = entry.media_url else {
                            continue;
                        };
                        if card_i == focused_idx {
                            initial_index = lb_items.len();
                        }
                        let (media_key, fetcher) = if let Some(k) = sess.media_key_for_url(media_url)
                        {
                            (k, None)
                        } else {
                            let client = self.client.clone();
                            let url_for_task = media_url.clone();
                            let ua_for_task = ua.clone();
                            let f = LightboxOriginalFetcher::new(move || {
                                let client = client.clone();
                                let url = url_for_task.clone();
                                let ua = ua_for_task.clone();
                                async move { client.fetch_media_bytes(&url, &ua).await }
                            });
                            (
                                MediaKey::ephemeral(format!("lightbox:rss:{media_url}")),
                                Some(f),
                            )
                        };
                        let kind = super::rss_media_tile_kind(media_url);
                        let ext = if kind == CardMediaTileKind::Gif {
                            "gif"
                        } else {
                            "jpg"
                        };
                        let suggested_filename = sanitize_saved_media_filename(&format!(
                            "rss_{}_{}.{}",
                            entry.key, card_i, ext
                        ));
                        lb_items.push(MediaLightboxItem {
                            media_key,
                            fallback_thumbnail: None,
                            kind,
                            title: entry.title.clone(),
                            subtitle: entry.author.clone().unwrap_or_else(|| entry.feed_url.clone()),
                            suggested_filename,
                            external_url: Some(media_url.clone()),
                            natural_dims: None,
                            original_fetcher: fetcher,
                        });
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
            other => {
                if let Some(sess) = state.tab_mut(tab_id) {
                    let allow_selection = !matches!(sess.route, RssRoute::Article { .. });
                    let visible = sess.visible_entry_indices();
                    let keys: Vec<u64> = visible
                        .iter()
                        .filter_map(|&idx| sess.entries.get(idx).map(|e| e.key))
                        .collect();
                    match scry_plugin_sdk::dispatch_linear_stream_action(
                        &mut sess.stream,
                        None,
                        None,
                        other,
                        scry_plugin_sdk::LinearNavContext {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            item_keys: &keys,
                            count,
                            line_scroll_px: 80.0,
                            allow_selection,
                        },
                    ) {
                        scry_plugin_sdk::StreamNavOutcome::Handled(intent) => {
                            let new_vis = sess.visible_entry_indices();
                            if new_vis.is_empty() {
                                sess.stream.focused_idx = 0;
                            } else {
                                sess.stream.focused_idx =
                                    sess.stream.focused_idx.min(new_vis.len() - 1);
                            }
                            if let Some(i) = intent {
                                out.scroll_intents.push(i);
                            }
                        }
                        scry_plugin_sdk::StreamNavOutcome::Screenshot(intent) => {
                            return PluginOutcome::none().with_stream_screenshot(intent);
                        }
                        scry_plugin_sdk::StreamNavOutcome::Unhandled => {}
                    }
                }
            }
        }

        out
    }
}
