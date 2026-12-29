//! Media tile activation, `MediaLightbox` request construction, zoom/residency sync, and
//! evicted-media rehydration for [`XCore`].

use super::*;

impl XCore {
    pub(super) fn handle_media_tile_activation(
        &mut self,
        tab_id: TabId,
        status_id: u64,
        tile_idx: u8,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let is_priv = state.is_tab_private(tab_id);
        let blur_pref = self.settings.blur_sensitive_media;
        let settings_snap = self.settings.clone();
        let Some(tab) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };
        let items = tab.projected_items_with_settings(&settings_snap);
        let Some((post_idx, post)) = items.iter().enumerate().find_map(|(i, it)| match it {
            XStreamItem::Post { post, .. } if post.status_id == status_id => {
                Some((i, (**post).clone()))
            }
            _ => None,
        }) else {
            return PluginOutcome::none();
        };
        let Some(att) = post.media.get(usize::from(tile_idx)).cloned() else {
            return PluginOutcome::none();
        };

        let tile_sub = XSubKey::MediaTile(tile_idx);
        if post.possibly_sensitive
            && blur_pref
            && !tab.stream.is_sensitive_revealed(status_id, Some(&tile_sub))
        {
            tab.stream.reveal_sensitive_media(status_id, Some(tile_sub));
            return PluginOutcome::none();
        }

        if !card_spec::attachment_is_inline_expandable(&att) {
            return self.initiate_post_or_media_playback(
                tab_id,
                post,
                Some(usize::from(tile_idx)),
                state,
            );
        }
        let pinned = tab.is_archived();
        let persist =
            pinned || self.effective_archive_settings().retention_policy.persists_unpinned();
        let sub = XSubKey::MediaTile(tile_idx);
        let _ = tab
            .stream
            .set_active_attachment_at_path(vec![status_id], usize::from(tile_idx));
        let _ = tab.stream.set_focus(post_idx, Some(sub));
        let is_expanded = tab
            .stream
            .toggle_media_expanded(clamp_stream_item_key(status_id), Some(sub));
        if !is_expanded {
            tab.stream.set_media_expansion_mode(
                clamp_stream_item_key(status_id),
                Some(sub),
                scry_core::MediaExpansionMode::Thumbnail,
            );
        }
        let existing_orig = tab
            .media_origs
            .get(&att.media_id)
            .filter(|k| card_spec::is_renderable_inline_orig_key(k))
            .cloned();
        let need_orig = Self::sync_attachment_expansion_residency(
            state.media,
            tab_id,
            existing_orig.as_ref(),
            is_expanded,
        );
        let mut out = PluginOutcome::none().with_scroll_intent(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: clamp_stream_item_key(status_id),
                sub_path: Some(vec![u64::from(tile_idx)]),
                slot: ScrollSlot::for_media_attachment(usize::from(tile_idx)),
                mode: ScrollAlignMode::ExpandedMedia {
                    is_expanded,
                    is_selected: true,
                },
            },
        });
        if need_orig {
            out = out.with_task(self.spawn_orig_download(
                tab_id, status_id, &att, persist, pinned, is_priv,
            ));
        }
        out
    }

    pub(super) fn build_lightbox_request(
        &self,
        tab: &XTabSession,
        is_private: bool,
    ) -> Option<MediaLightboxRequest> {
        let items_projected = self.projected_items_for_tab(tab);

        // Determine focused post & active attachment tile (nested reply takes precedence over root).
        let focused_nested = match tab.stream.sub_focus {
            Some(XSubKey::NestedPost { path, media_tile }) => {
                let count = tab.find_post(path.leaf_id()).map_or(1, |p| p.media.len());
                let ti = usize::from(tab.active_tile_for_nested_path(path, media_tile, count));
                Some((path.leaf_id(), ti))
            }
            _ => None,
        };
        let focused_root = if focused_nested.is_none() {
            items_projected
                .get(tab.stream.focused_idx)
                .and_then(|item| match item {
                    XStreamItem::Post { post, .. } => {
                        let ti = usize::from(
                            tab.active_tile_for_root_post(post.status_id, post.media.len()),
                        );
                        Some((tab.stream.focused_idx, ti))
                    }
                    _ => None,
                })
        } else {
            None
        };

        let mut lb_items: Vec<MediaLightboxItem> = Vec::new();
        let mut initial_index = 0usize;

        let mut push_post_media =
            |post: &XPost, is_focused_post: bool, focused_tile: usize| -> bool {
                let mut matched = false;
                let clamped_tile = focused_tile.min(post.media.len().saturating_sub(1));
                for (att_i, att) in post.media.iter().enumerate() {
                    let tk = tab.media_thumbs.get(&att.media_id).cloned();
                    let fk = tab
                        .media_origs
                        .get(&att.media_id)
                        .filter(|k| {
                            card_spec::is_renderable_inline_orig_key(k)
                                && (!k.is_ephemeral()
                                    || self
                                        .media_store
                                        .as_ref()
                                        .is_none_or(|ms| ms.has_private_bytes(k)))
                        })
                        .cloned();
                    let kind = card_spec::attachment_tile_kind(att);
                    let (media_key, original_fetcher) = if let Some(full_key) = fk {
                        (full_key, None)
                    } else if kind != scry_core::CardMediaTileKind::Video
                        && let Some(orig_url) =
                            att.full_urls.first().filter(|u| !u.trim().is_empty())
                    {
                        let client = self.client.clone();
                        let urls = att.full_urls.clone();
                        let fetcher = LightboxOriginalFetcher::new(move || {
                            let client = client.clone();
                            let urls = urls.clone();
                            async move {
                                crate::model::store::fetch_verified_image_bytes(
                                    &client,
                                    &urls,
                                    RequestPriority::Interactive,
                                )
                                .await
                                .map(|(bytes, _)| bytes)
                                .ok_or_else(|| "Failed to fetch original media".to_string())
                            }
                        });
                        (
                            MediaKey::Ephemeral(format!("lightbox:x:{orig_url}")),
                            Some(fetcher),
                        )
                    } else if att.kind == XMediaKind::Gif
                        && scry_plugin_sdk::media::is_ffmpeg_available()
                        && let Some(mp4_url) =
                            att.video_mp4_url.as_deref().filter(|u| !u.trim().is_empty())
                    {
                        let client = self.client.clone();
                        let mp4_url_owned = mp4_url.to_string();
                        let allow_temp = !is_private;
                        let fetcher = LightboxOriginalFetcher::new(move || {
                            let client = client.clone();
                            let vurl = mp4_url_owned.clone();
                            async move {
                                let (mp4_bytes, _) =
                                    crate::model::store::fetch_verified_mp4_bytes(
                                        &client,
                                        &vurl,
                                        RequestPriority::Interactive,
                                    )
                                    .await
                                    .ok_or_else(|| "Failed to fetch GIF MP4".to_string())?;
                                tokio::task::spawn_blocking(move || {
                                    scry_plugin_sdk::media::transcode_mp4_to_gif_bytes(
                                        &mp4_bytes,
                                        allow_temp,
                                    )
                                })
                                .await
                                .map_err(|e| format!("GIF transcode task failed: {e}"))?
                            }
                        });
                        (
                            MediaKey::Ephemeral(format!("lightbox:x:gif:{mp4_url}")),
                            Some(fetcher),
                        )
                    } else if let Some(thumb_key) = tk.clone() {
                        (thumb_key, None)
                    } else {
                        continue;
                    };
                    if is_focused_post && att_i == clamped_tile {
                        initial_index = lb_items.len();
                        matched = true;
                    }
                    let ext = match kind {
                        scry_core::CardMediaTileKind::Video => "mp4",
                        scry_core::CardMediaTileKind::Gif => "gif",
                        scry_core::CardMediaTileKind::Image => "jpg",
                    };
                    let handle = post.author.handle.trim_start_matches('@');
                    let suggested_filename = if handle.is_empty() {
                        format!("x_{}_{}.{}", post.status_id, att_i + 1, ext)
                    } else {
                        format!("{}_{}_{}.{}", handle, post.status_id, att_i + 1, ext)
                    };
                    let title = if !post.author.name.trim().is_empty() {
                        format!("{} (@{})", post.author.name.trim(), handle)
                    } else if !handle.is_empty() {
                        format!("@{handle}")
                    } else {
                        format!("Post {}", post.status_id)
                    };
                    let dims = att.width.zip(att.height).filter(|&(w, h)| w > 0 && h > 0);
                    let subtitle = match dims {
                        Some((w, h)) => format!("@{handle} · {w}×{h}"),
                        None => format!("@{handle} · {}", post.status_id),
                    };
                    let external_url = att
                        .video_mp4_url
                        .clone()
                        .or_else(|| att.full_urls.first().cloned())
                        .or_else(|| (!att.thumb_url.is_empty()).then(|| att.thumb_url.clone()));
                    lb_items.push(MediaLightboxItem {
                        media_key,
                        fallback_thumbnail: tk,
                        kind,
                        title,
                        subtitle,
                        suggested_filename,
                        external_url,
                        natural_dims: dims,
                        original_fetcher,
                        source_item_key: Some(scry_core::clamp_stream_item_key(post.status_id)),
                    });
                }
                matched
            };

        let mut matched_focus = false;
        for (item_i, item) in items_projected.iter().enumerate() {
            if let XStreamItem::Post { post, .. } = item {
                let (is_focused, focused_tile) = if let Some((sid, ti)) = focused_nested {
                    (post.status_id == sid, ti)
                } else if let Some((fi, ti)) = focused_root {
                    (item_i == fi, ti)
                } else {
                    (false, 0)
                };
                if push_post_media(post, is_focused, focused_tile) {
                    matched_focus = true;
                }
            }
        }

        if !matched_focus
            && let Some((sid, ti)) = focused_nested
            && let Some(nested_post) = tab.find_post(sid)
        {
            let _ = push_post_media(nested_post, true, ti);
        }

        if lb_items.is_empty() {
            return None;
        }
        Some(MediaLightboxRequest {
            items: lb_items,
            initial_index,
            is_private,
        })
    }

    pub(super) fn handle_media_zoom_toggle(
        &mut self,
        tab_id: TabId,
        status_id: u64,
        tile_idx: u8,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginOutcome<XRoute, XMessage> {
        let is_priv = state.is_tab_private(tab_id);
        let Some(tab) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };
        let pinned = tab.is_archived();
        let persist =
            pinned || self.effective_archive_settings().retention_policy.persists_unpinned();
        let Some(post) = tab.find_post(status_id).cloned() else {
            return PluginOutcome::none();
        };
        let Some(att) = post.media.get(usize::from(tile_idx)).cloned() else {
            return PluginOutcome::none();
        };
        if card_spec::attachment_tile_kind(&att) != scry_core::CardMediaTileKind::Image {
            return PluginOutcome::none();
        }
        let sub = XSubKey::MediaTile(tile_idx);
        let _ = tab
            .stream
            .set_active_attachment_at_path(vec![status_id], usize::from(tile_idx));
        let mode = tab
            .stream
            .toggle_media_zoom(clamp_stream_item_key(status_id), Some(sub));
        let existing_orig = tab.media_origs.get(&att.media_id).cloned();
        let need_orig = Self::sync_attachment_expansion_residency(
            state.media,
            tab_id,
            existing_orig.as_ref(),
            mode.is_expanded(),
        );
        let mut out = PluginOutcome::none().with_scroll_intent(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::AlignItem {
                item_key: clamp_stream_item_key(status_id),
                sub_path: Some(vec![u64::from(tile_idx)]),
                slot: ScrollSlot::for_media_attachment(usize::from(tile_idx)),
                mode: ScrollAlignMode::ExpandedMedia {
                    is_expanded: mode.is_full_resolution(),
                    is_selected: true,
                },
            },
        });
        if need_orig {
            out = out.with_task(self.spawn_orig_download(
                tab_id, status_id, &att, persist, pinned, is_priv,
            ));
        }
        out
    }

    pub(super) fn sync_attachment_expansion_residency(
        media: &scry_plugin_sdk::MediaStore,
        tab_id: TabId,
        existing_orig_key: Option<&MediaKey>,
        is_expanded: bool,
    ) -> bool {
        let orig_valid = existing_orig_key.is_some_and(|k| media.is_key_resident(k));
        if let Some(ok) = existing_orig_key {
            if is_expanded {
                if orig_valid {
                    media.pin_tab_expanded(tab_id, ok);
                }
            } else {
                media.notify_media_collapsed(Some(tab_id), ok);
            }
        }
        is_expanded && !orig_valid
    }

    pub(super) fn spawn_missing_thumb_downloads_for_tab(
        &self,
        tab_id: TabId,
        tab: &mut XTabSession,
        is_private: bool,
    ) -> PluginTask<XMessage> {
        let mut atts = Vec::new();
        for post in tab.collect_all_posts() {
            for att in &post.media {
                atts.push((post.status_id, att.clone()));
            }
            if let Some(ref qp) = post.quoted_post {
                for att in &qp.media {
                    atts.push((qp.status_id, att.clone()));
                }
            }
        }
        if let Some(ref prof) = tab.user_profile
            && let Some(ref av_url) = prof.avatar_url
            && !av_url.is_empty()
        {
            let av_id = prof.avatar_media_id();
            atts.push((
                0,
                XMediaAttachment {
                    media_id: av_id,
                    kind: XMediaKind::Image,
                    thumb_url: av_url.clone(),
                    full_urls: vec![av_url.clone()],
                    video_mp4_url: None,
                    width: None,
                    height: None,
                    alt_text: None,
                    thumb_key: None,
                    full_key: None,
                },
            ));
        }
        if atts.is_empty() {
            return PluginTask::none();
        }
        let policy = self.effective_archive_settings().retention_policy;
        let pinned = tab.is_archived() || policy.pins_all_ingested();
        let persist = pinned || policy.persists_unpinned();
        self.spawn_thumbnail_downloads_for_attachments(
            tab_id,
            atts,
            &tab.media_thumbs,
            persist,
            pinned,
            is_private,
        )
    }

    pub(super) fn rehydrate_evicted_tab_media(
        &self,
        tab_id: TabId,
        is_priv: bool,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginTask<XMessage> {
        let media_ref = state.media.shallow_static_clone();
        let disk_checks = {
            let Some(tab) = state.tab_mut(tab_id) else {
                return PluginTask::none();
            };
            // Prune ephemeral RAM-only keys immediately (pure in-memory check, zero syscalls).
            scry_plugin_sdk::media_hydration::prune_evicted_ephemeral_media_keys(
                &mut tab.media_thumbs,
                &media_ref,
            );
            scry_plugin_sdk::media_hydration::prune_evicted_ephemeral_media_keys(
                &mut tab.media_origs,
                &media_ref,
            );
            if is_priv {
                None
            } else {
                let disk_thumbs = scry_plugin_sdk::media_hydration::collect_disk_media_entries(
                    &tab.media_thumbs,
                );
                let disk_origs = scry_plugin_sdk::media_hydration::collect_disk_media_entries(
                    &tab.media_origs,
                );
                if disk_thumbs.is_empty() && disk_origs.is_empty() {
                    None
                } else {
                    Some((disk_thumbs, disk_origs))
                }
            }
        };
        let route_snapshot = state.route(tab_id).cloned();
        if let Some((disk_thumbs, disk_origs)) = disk_checks {
            return PluginTask::future(async move {
                let (evicted_thumbs, evicted_origs) =
                    tokio::task::spawn_blocking(move || {
                        let evicted_t =
                            scry_plugin_sdk::media_hydration::find_missing_disk_media_entries(
                                disk_thumbs,
                            );
                        let evicted_o =
                            scry_plugin_sdk::media_hydration::find_missing_disk_media_entries(
                                disk_origs,
                            );
                        (evicted_t, evicted_o)
                    })
                    .await
                    .unwrap_or_else(|_| (Vec::new(), Vec::new()));
                XMessage::DiskMediaPruned(Box::new(XDiskMediaPruned {
                    tab_id,
                    route: route_snapshot,
                    evicted_thumbs,
                    evicted_origs,
                }))
            });
        }
        let thumb_task = {
            let Some(tab) = state.tab_mut(tab_id) else {
                return PluginTask::none();
            };
            self.spawn_missing_thumb_downloads_for_tab(tab_id, tab, is_priv)
        };
        let orig_task = self.rehydrate_evicted_expanded_originals(tab_id, is_priv, state);
        PluginTask::batch(vec![thumb_task, orig_task])
    }

    pub(super) fn rehydrate_evicted_expanded_originals(
        &self,
        tab_id: TabId,
        is_priv: bool,
        state: &mut PluginStateRef<'_, XRoute, XTabSession>,
    ) -> PluginTask<XMessage> {
        let media_ref = state.media.shallow_static_clone();
        let Some(tab) = state.tab(tab_id) else {
            return PluginTask::none();
        };
        if tab.stream.expanded_media.is_empty() {
            return PluginTask::none();
        }
        let pinned = tab.is_archived();
        let persist =
            pinned || self.effective_archive_settings().retention_policy.persists_unpinned();
        let mut scheduled_ids = HashSet::new();
        let mut tasks = Vec::new();
        for sk in &tab.stream.expanded_media {
            let (owner_sid, tile_idx) = match sk.sub_key {
                Some(XSubKey::NestedPost { path, media_tile }) => {
                    (path.leaf_id(), media_tile.unwrap_or(0))
                }
                Some(XSubKey::MediaTile(i)) => (sk.item_key, i),
                Some(XSubKey::QuotedPost(_)) => continue,
                None => (sk.item_key, 0),
            };
            let Some(post) = tab.find_post(owner_sid) else {
                continue;
            };
            let Some(att) = post.media.get(usize::from(tile_idx)) else {
                continue;
            };
            if !matches!(att.kind, XMediaKind::Image) {
                continue;
            }
            let need_orig = match tab.media_origs.get(&att.media_id) {
                // Disk keys were already verified off-thread before calling this helper; pin in RAM
                // without re-statting on the UI thread.
                Some(ok @ MediaKey::Disk(_)) => {
                    media_ref.pin_tab_expanded(tab_id, ok);
                    false
                }
                other => Self::sync_attachment_expansion_residency(
                    &media_ref, tab_id, other, true,
                ),
            };
            if need_orig && scheduled_ids.insert(att.media_id.clone()) {
                tasks.push(self.spawn_orig_download(
                    tab_id, owner_sid, att, persist, pinned, is_priv,
                ));
            }
        }
        PluginTask::batch(tasks)
    }

    pub(super) fn build_media_player(&self) -> ExternalMediaPlayer {
        let cmd = self.external_player_command.trim();
        let player = if cmd.is_empty() {
            ExternalMediaPlayer::new()
        } else {
            ExternalMediaPlayer::with_command(cmd)
        };
        player.with_proxy_policy(self.client.proxy_policy())
    }

}
