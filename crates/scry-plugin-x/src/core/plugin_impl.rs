//! [`PluginCore`] trait implementation for [`XCore`].

use super::*;

impl PluginCore for XCore {
    type Route = XRoute;
    type Settings = XSettings;
    type Message = XMessage;
    type TabState = XTabSession;

    fn id(&self) -> &'static str {
        X_PLUGIN_ID
    }

    fn name(&self) -> &'static str {
        "X"
    }

    fn description(&self) -> &'static str {
        "Personal-session X (x.com) browsing, location trends, publishing, and archiving."
    }

    fn init(
        &mut self,
        ctx: &PluginContext,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) -> PluginTask<Self::Message> {
        precompile_filter_rules(&settings.filter_rules);
        self.settings = settings;
        self.sync_filter_rules_text();
        self.data_dir = Some(ctx.plugin_data_dir.clone());
        self.default_rolling_cache_dir = Some(ctx.rolling_cache_dir.clone());
        self.saved_media_dir = ctx.saved_media_dir.clone();
        self.default_saved_media_dir = Some(ctx.saved_media_dir.clone());
        self.sync_storage_and_stepper_drafts();
        self.rebuild_store();
        self.is_sandboxed = ctx.is_sandboxed;
        self.external_player_command = ctx.external_player_command.clone();
        self.yt_dlp_command = ctx.yt_dlp_command.clone();
        self.cookie_store = XCookieStore::load_from_path(ctx.plugin_data_dir.join("cookies.json"));
        self.cookie_store
            .shared()
            .set_default_user_agent(ctx.default_user_agent.clone());
        self.cookie_store
            .shared()
            .set_use_account_cookies_in_private_tabs(ctx.use_account_cookies_in_private_tabs);
        self.ops_registry =
            GraphQlOpsRegistry::load_or_default(Some(ctx.plugin_data_dir.join("graphql_ops_cache.json")));
        self.rate_limiter
            .set_enforce_rate_limits(self.settings.enforce_rate_limits);
        self.load_normal_draft_from_disk();
        self.rebuild_client();
        self.client.set_sandboxed(ctx.is_sandboxed);
        self.on_proxy_policy_changed(&ctx.proxy_policy);
        self.spawn_store_stats_refresh()
    }

    fn settings(&self) -> Self::Settings {
        self.settings.clone()
    }

    fn apply_settings(
        &mut self,
        settings: Self::Settings,
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) {
        let store_dirs_changed = self.settings.pinned_archive_dir != settings.pinned_archive_dir
            || self.settings.rolling_cache_dir != settings.rolling_cache_dir;
        let store_changed =
            store_dirs_changed || self.settings.archive_naming != settings.archive_naming;
        self.rate_limiter
            .set_enforce_rate_limits(settings.enforce_rate_limits);
        precompile_filter_rules(&settings.filter_rules);
        self.settings = settings;
        self.sync_filter_rules_text();
        self.sync_storage_and_stepper_drafts();
        if store_changed {
            self.rebuild_store();
        }
        if store_dirs_changed {
            self.cached_store_stats = XStoreStats::default();
        }
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        PluginRouteMeta {
            canonical_uri: Some(route.canonical_url()),
            default_title: route.default_title(),
            icon: "𝕏".to_string(),
            display_type: "X".to_string(),
        }
    }

    fn parse_url(
        &mut self,
        input: &str,
        _active_route: Option<&Self::Route>,
        _is_private: bool,
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
        let mut route = XRoute::parse_claimed_url(input)?;
        if let XRoute::Trends {
            ref mut woeid,
            explore_tab: None,
        } = route
            && *woeid == 1
            && !XRoute::url_has_explicit_woeid(input)
            && self.settings.default_trend_woeid > 0
        {
            *woeid = self.settings.default_trend_woeid;
        }
        let title = route.default_title();
        Some((
            NavAction::FocusOrOpen {
                title,
                route,
                focus: true,
            },
            PluginTask::none(),
        ))
    }

    fn sidebar_header_actions(&self, ctx: PluginHeaderContext<'_>) -> Vec<PluginHeaderAction> {
        vec![PluginHeaderAction {
            action_id: X_COMPOSER_PANEL_KEY.to_string(),
            icon: String::new(),
            label: "Compose X Post".to_string(),
            is_active: ctx.is_panel_open(X_COMPOSER_PANEL_KEY),
        }]
    }

    fn panel_default_geometry(&self, panel_key: &str) -> (f32, f32, f32, f32) {
        if panel_key == X_COMPOSER_PANEL_KEY {
            (460.0, 420.0, 340.0, 240.0)
        } else {
            (420.0, 380.0, 300.0, 180.0)
        }
    }

    fn supports_shared_stream_keybinds(&self) -> bool {
        true
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        const CAT: Option<&str> = Some("X Stream & Media");
        let mut specs = vec![
            PluginKeybindSpec::tab(
                ACTION_ACTIVATE_QUOTED,
                "Jump to or Open Focused Quoted Post",
                ["Alt+q"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_TOGGLE_HIDE_REPOSTS,
                "Toggle Hide Reposts on Tab",
                ["Alt+r"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_TOGGLE_HIDE_BEFORE_OP,
                "Toggle Hide Posts Written Before OP (Ads)",
                ["B"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_TOGGLE_THREAD_MODE,
                "Toggle Threaded / Flat Chronological View",
                ["v"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_LOAD_MORE_FOCAL,
                "Load More Posts for Focal Post / Feed",
                ["m"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_LOAD_MORE_SELECTED,
                "Load More Replies for Selected Post",
                ["M"],
                CAT,
            ),
            PluginKeybindSpec::tab(ACTION_PREV_SUBTAB, "Previous Route Sub-Tab", ["["], CAT),
            PluginKeybindSpec::tab(ACTION_NEXT_SUBTAB, "Next Route Sub-Tab", ["]"], CAT),
            PluginKeybindSpec::tab(
                ACTION_TOGGLE_LOCATION_PICKER,
                "Toggle Trend Location Picker",
                ["Alt+Shift+t"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_OPEN_FOCUSED_AUTHOR,
                "Open Focused Post Author Profile",
                ["Alt+u"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_OPEN_FOCUSED_AUTHOR_BACKGROUND,
                "Open Focused Post Author Profile in Background",
                ["Alt+Shift+u"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_FOCUS_X_SEARCH,
                "Focus Live X Search Input (Search / Explore / Profile)",
                ["Alt+/"],
                CAT,
            ),
            PluginKeybindSpec::tab(
                ACTION_VIEW_POST_QUOTES,
                "View Quotes of Focused Post",
                ["Alt+Shift+q"],
                CAT,
            ),
        ];
        specs.extend(composer_keybind_specs());
        specs
    }

    fn update(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        if self.media_store.is_none() {
            self.media_store = Some(state.media.shallow_static_clone());
        }
        let mut outcome = match msg {
            XMessage::Noop => PluginOutcome::none(),
            XMessage::RefreshTab(tab_id) => {
                self.client.reset_circuit_breaker();
                if let Some((descendants, already_refreshing)) = state
                    .tab(tab_id)
                    .filter(|t| t.is_merged_container)
                    .map(|t| (t.container_descendants.clone(), t.manual_refresh.is_active()))
                {
                    if already_refreshing {
                        return PluginOutcome::none();
                    }
                    let mut tasks = Vec::new();
                    let mut started_children = HashSet::new();
                    for (child_id, child_route) in &descendants {
                        let child_priv = state.is_tab_private(*child_id);
                        let child_tab = state.tab_or_default(*child_id, child_priv);
                        tasks.push(self.spawn_route_load_force_remote(
                            *child_id,
                            child_route,
                            child_priv,
                            child_tab,
                        ));
                        if child_tab.loading && !child_tab.pending_background_poll {
                            started_children.insert(*child_id);
                        }
                    }
                    let is_priv = state.is_tab_private(tab_id);
                    {
                        let ctab = state.tab_or_default(tab_id, is_priv);
                        ctab.manual_refresh
                            .start_batch(started_children.len() as u32);
                        ctab.manual_refresh_pending_children = started_children;
                    }
                    self.rebuild_merged_container_tab(tab_id, &descendants, &mut state);
                    return PluginOutcome::from_task(PluginTask::batch(tasks));
                }
                if state
                    .tab(tab_id)
                    .is_some_and(|t| t.loading && !t.pending_background_poll)
                {
                    return PluginOutcome::none();
                }
                let is_priv = state.is_tab_private(tab_id);
                let Some(route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                let tab = state.tab_or_default(tab_id, is_priv);
                let task = self.spawn_route_load_force_remote(tab_id, &route, is_priv, tab);
                PluginOutcome::from_task(task)
            }
            XMessage::SyncViewport {
                tab_id,
                scroll_y,
                viewport_width,
                viewport_height,
                content_height,
            } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    if scroll_y.is_finite() {
                        tab.stream.scroll_y = scroll_y.max(0.0);
                    }
                    if viewport_width.is_finite() && viewport_width > 0.0 {
                        tab.stream.viewport_width = viewport_width;
                    }
                    if viewport_height.is_finite() && viewport_height > 0.0 {
                        tab.stream.viewport_height = viewport_height;
                    }
                    if content_height.is_finite() && content_height >= 0.0 {
                        tab.stream.content_height = content_height;
                    }
                }
                PluginOutcome::none()
            }
            XMessage::ToggleListingViewMode(tab_id) => {
                let Some(route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                if !route.supports_catalog_view() {
                    return PluginOutcome::none();
                }
                let settings_snap = self.settings.clone();
                let Some(tab) = state.tab_mut(tab_id) else {
                    return PluginOutcome::none();
                };
                let prev_items = tab.projected_items_with_settings(&settings_snap);
                let prev_focused_sid = prev_items
                    .get(tab.stream.focused_idx)
                    .map(XStreamItem::stream_key);
                let next_mode = tab
                    .effective_listing_view_mode(&route, &settings_snap)
                    .toggle();
                tab.set_listing_view_mode(next_mode);
                tab.stream.sub_focus = None;
                if let Some(pk) = prev_focused_sid {
                    let new_items = tab.projected_items_with_settings(&settings_snap);
                    if let Some(new_idx) = new_items.iter().position(|it| it.stream_key() == pk) {
                        let _ = tab.stream.set_focus(new_idx, None);
                        let item_key = if next_mode == scry_core::ListingViewMode::Catalog
                            && matches!(
                                new_items.get(new_idx),
                                Some(XStreamItem::LoadMoreTimeline { .. })
                            )
                        {
                            scry_core::CATALOG_LOAD_MORE_ITEM_KEY
                        } else {
                            clamp_stream_item_key(pk)
                        };
                        return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key,
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top: true },
                            },
                        });
                    }
                }
                PluginOutcome::none()
            }
            XMessage::OpenConversationThread {
                tab_id,
                status_id,
                author_hint,
                background,
            } => {
                let hint = author_hint.filter(|h| !h.trim().is_empty() && h != "unknown");
                let route = XRoute::ConversationThread {
                    status_id,
                    author_hint: hint,
                };
                let title = route.default_title();
                let nav = if background {
                    NavAction::OpenBackground { title, route }
                } else {
                    NavAction::OpenNew { title, route }
                };
                PluginOutcome::none().with_nav(Some(tab_id), nav)
            }
            XMessage::ToggleConversationMode(tab_id) => {
                let settings_snap = self.settings.clone();
                let Some(tab) = state.tab_mut(tab_id) else {
                    return PluginOutcome::none();
                };
                let prev_items = tab.projected_items_with_settings(&settings_snap);
                let prev_focused_sid = match tab.stream.sub_focus {
                    Some(XSubKey::NestedPost { path, .. }) => Some(path.leaf_id()),
                    _ => prev_items
                        .get(tab.stream.focused_idx)
                        .map(XStreamItem::stream_key),
                };
                tab.set_display_mode(tab.display_mode().toggle());
                nested_replies::sync_threaded_auto_nested_replies(
                    tab,
                    settings_snap.hide_posts_before_op,
                );
                let new_items = tab.projected_items_with_settings(&settings_snap);
                if let Some(pk) = prev_focused_sid {
                    if let Some(new_idx) = new_items.iter().position(|it| it.stream_key() == pk) {
                        let _ = tab.stream.set_focus(new_idx, None);
                        return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: clamp_stream_item_key(pk),
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top: true },
                            },
                        });
                    }
                    // If `pk` became an auto-nested sub-reply inside a root reply card, focus that root card + nested path!
                    for (idx, it) in new_items.iter().enumerate() {
                        if let XStreamItem::Post { post, .. } = it {
                            let dfs =
                                nested_replies::collect_dfs_nested_paths(tab, post.status_id);
                            if let Some(&nested_path) = dfs.iter().find(|p| p.leaf_id() == pk) {
                                let _ = tab.stream.set_focus(
                                    idx,
                                    Some(XSubKey::NestedPost {
                                        path: nested_path,
                                        media_tile: None,
                                    }),
                                );
                                return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                                    tab_id,
                                    scroller: StreamScrollerKind::Primary,
                                    op: ScrollOp::AlignItem {
                                        item_key: clamp_stream_item_key(post.status_id),
                                        sub_path: Some(nested_path.as_slice().to_vec()),
                                        slot: ScrollSlot::Card,
                                        mode: ScrollAlignMode::AlignEdge { align_top: true },
                                    },
                                });
                            }
                        }
                    }
                }
                if !new_items.is_empty() && tab.stream.focused_idx >= new_items.len() {
                    let _ = tab.stream.set_focus(new_items.len() - 1, None);
                }
                PluginOutcome::none()
            }
            XMessage::DiskMediaPruned(payload) => {
                let XDiskMediaPruned {
                    tab_id,
                    route,
                    evicted_thumbs,
                    evicted_origs,
                } = *payload;
                if state.route(tab_id).cloned() != route {
                    return PluginOutcome::none();
                }
                let is_priv = state.is_tab_private(tab_id);
                let thumb_task = {
                    let Some(tab) = state.tab_mut(tab_id) else {
                        return PluginOutcome::none();
                    };
                    for (id, checked_path) in evicted_thumbs {
                        if tab.media_thumbs.get(&id) == Some(&MediaKey::Disk(checked_path)) {
                            tab.media_thumbs.remove(&id);
                        }
                    }
                    for (id, checked_path) in evicted_origs {
                        if tab.media_origs.get(&id) == Some(&MediaKey::Disk(checked_path)) {
                            tab.media_origs.remove(&id);
                        }
                    }
                    self.spawn_missing_thumb_downloads_for_tab(tab_id, tab, is_priv)
                };
                let orig_task = self.rehydrate_evicted_expanded_originals(tab_id, is_priv, &mut state);
                PluginOutcome::from_task(PluginTask::batch(vec![thumb_task, orig_task]))
            }
            XMessage::CacheHydrated(payload) => {
                let tab_id = payload.tab_id;
                if state.route(tab_id) != Some(&payload.route) {
                    return PluginOutcome::none();
                }
                let Some(tab) = state.tab_mut(tab_id) else {
                    return PluginOutcome::none();
                };
                let task = self.apply_cache_hydrated_and_continue(*payload, tab);
                PluginOutcome::from_task(task)
            }
            XMessage::ConversationLoaded {
                tab_id,
                status_id,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let route_opt = state.route(tab_id).cloned();
                let Some(XRoute::ConversationThread {
                    status_id: cur_sid,
                    ref author_hint,
                }) = route_opt
                else {
                    return PluginOutcome::none();
                };
                if cur_sid != status_id {
                    return PluginOutcome::none();
                }

                match result {
                    Ok(outcome_box) => {
                        let outcome = *outcome_box;
                        let eff_archive = self.effective_archive_settings();
                        let now = now_unix_secs();
                        let effective_thread = outcome.thread;

                        let media_ref = state.media.shallow_static_clone();
                        let explicitly_unarchived = state
                            .tab(tab_id)
                            .is_some_and(|t| t.archive_state.explicitly_unarchived);
                        let (stored_archived, stored_full_media) = if !is_priv
                            && !explicitly_unarchived
                            && let Some(t) = state.tab(tab_id)
                        {
                            (t.archive_state.is_archived, t.archive_state.is_full_media_archived)
                        } else {
                            (false, false)
                        };

                        let new_title = effective_thread
                            .focal_post
                            .as_ref()
                            .map(|fp| {
                                let preview: String = fp.text.chars().take(36).collect();
                                if preview.is_empty() {
                                    format!("@{} #{}", fp.author.handle, fp.status_id)
                                } else {
                                    format!("@{}: {}", fp.author.handle, preview)
                                }
                            });
                        let new_author_handle = effective_thread
                            .focal_post
                            .as_ref()
                            .map(|fp| fp.author.handle.clone())
                            .filter(|h| !h.is_empty() && h != "unknown");

                        let tab = state.tab_or_default(tab_id, is_priv);
                        let was_bg = tab.pending_background_poll;
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.last_refreshed_unix = Some(chrono::Utc::now().timestamp());
                        tab.error_message = None;
                        tab.auth_recovery = outcome.auth_recovery;
                        tab.set_thread(Some(effective_thread.clone()));
                        let has_missing_media = tab.has_missing_full_media();
                        let effect = tab.archive_state.on_thread_refreshed(
                            is_priv,
                            eff_archive,
                            stored_archived,
                            stored_full_media,
                            has_missing_media,
                        );
                        let effective_pin = effect.persist_permanent;
                        let persist_to_disk = effect.persist_permanent || effect.persist_rolling;
                        let effective_full_media = tab.archive_state.is_full_media_archived;
                        if effective_pin {
                            for p in effective_thread
                                .ancestors
                                .iter()
                                .chain(effective_thread.focal_post.iter())
                                .chain(effective_thread.replies.iter().map(|(r, _)| r))
                            {
                                tab.pinned_post_ids.insert(p.status_id);
                            }
                        }
                        let existing_thumbs: HashMap<String, MediaKey> = tab
                            .media_thumbs
                            .iter()
                            .filter(|(_, k)| media_ref.is_key_resident(k))
                            .map(|(id, k)| (id.clone(), k.clone()))
                            .collect();
                        let existing_origs: HashMap<String, MediaKey> = tab
                            .media_origs
                            .iter()
                            .filter(|(_, k)| media_ref.is_key_resident(k))
                            .map(|(id, k)| (id.clone(), k.clone()))
                            .collect();

                        nested_replies::sync_threaded_auto_nested_replies(
                            tab,
                            self.settings.hide_posts_before_op,
                        );

                        let is_active = ctx.active_tab == Some(tab_id);
                        let badge_opt =
                            self.reconcile_loaded_posts_and_badge(is_active, is_priv, tab);
                        let items = tab.projected_items_with_settings(&self.settings);

                        let mut tasks = Vec::new();
                        if !is_priv {
                            let thread_for_bg = effective_thread.clone();
                            let persist_rolling = effect.persist_rolling;
                            if let Some(task) = self.store_coord.spawn_with_stats_if_some(
                                move |store| {
                                    let db_archived = !explicitly_unarchived
                                        && store.is_thread_pinned(status_id).unwrap_or(false);
                                    let db_full_media = db_archived
                                        && store
                                            .is_thread_full_media_archived(status_id)
                                            .unwrap_or(false);
                                    let final_pin = effective_pin || db_archived;
                                    let final_fm = effective_full_media || db_full_media;
                                    let should_persist = persist_to_disk || final_pin;
                                    let merged = if should_persist {
                                        let m = store
                                            .ingest_thread(
                                                &thread_for_bg,
                                                eff_archive.retention_policy,
                                                final_pin,
                                                now,
                                            )
                                            .unwrap_or(thread_for_bg);
                                        if final_pin && final_fm {
                                            let _ = store.set_thread_full_media_archived(
                                                status_id, true,
                                            );
                                        }
                                        if persist_rolling {
                                            let _ = store.prune_rolling_cache_throttled(
                                                now,
                                                eff_archive.rolling_max_age_days,
                                                eff_archive.rolling_max_size_mib,
                                            );
                                        }
                                        m
                                    } else {
                                        thread_for_bg
                                    };
                                    let (ct, co) = store
                                        .load_thread(status_id)
                                        .ok()
                                        .flatten()
                                        .map(|r| (r.media_thumbs, r.media_origs))
                                        .unwrap_or_default();
                                    let pins = if final_pin {
                                        HashSet::new()
                                    } else {
                                        let all_posts: Vec<XPost> = merged
                                            .ancestors
                                            .iter()
                                            .chain(merged.focal_post.iter())
                                            .chain(merged.replies.iter().map(|(r, _)| r))
                                            .cloned()
                                            .collect();
                                        store
                                            .collect_media_and_pins_for_posts(&all_posts, None)
                                            .map(|(_, _, p)| p)
                                            .unwrap_or_default()
                                    };
                                    let stats = store.stats().unwrap_or_default();
                                    (merged, ct, co, pins, final_pin, final_fm, stats)
                                },
                                move |stats_gen, res| {
                                    let (merged, ct, co, pins, final_pin, final_fm, stats) =
                                        res.unwrap_or_else(|_| {
                                            (
                                                ConversationThreadData {
                                                    focal_status_id: status_id,
                                                    ancestors: Vec::new(),
                                                    focal_post: None,
                                                    replies: Vec::new(),
                                                    reply_cursors: Vec::new(),
                                                    bottom_cursor: None,
                                                },
                                                HashMap::new(),
                                                HashMap::new(),
                                                HashSet::new(),
                                                effective_pin,
                                                effective_full_media,
                                                XStoreStats::default(),
                                            )
                                        });
                                    XMessage::ConversationPersisted {
                                        tab_id,
                                        status_id,
                                        merged_thread: Box::new(merged),
                                        cached_thumbs: ct,
                                        cached_origs: co,
                                        pinned_post_ids: pins,
                                        is_archived: final_pin,
                                        is_full_media_archived: final_fm,
                                        stats_gen,
                                        stats,
                                    }
                                },
                            ) {
                                tasks.push(task);
                            }
                        }

                        let media_task = if effect.download_missing_full_media {
                            let (orig_count, task) = self
                                .spawn_pin_archive_media_downloads_with_priority(
                                    tab_id,
                                    &effective_thread,
                                    &existing_thumbs,
                                    &existing_origs,
                                    RequestPriority::Background,
                                );
                            if orig_count == 0 {
                                tab.archive_state
                                    .finish_full_media_download(!tab.has_missing_full_media());
                            } else {
                                tab.pending_full_media_downloads =
                                    tab.pending_full_media_downloads.saturating_add(orig_count);
                            }
                            task
                        } else {
                            self.spawn_thumbnail_downloads_for_thread(
                                tab_id,
                                &effective_thread,
                                &existing_thumbs,
                                persist_to_disk,
                                effective_pin,
                                is_priv,
                            )
                        };
                        tasks.push(media_task);

                        let mut out = PluginOutcome::from_task(PluginTask::batch(tasks));
                        if let Some(badge) = badge_opt {
                            out = out.with_badge(tab_id, badge);
                        }

                        if !tab.focal_focused_once && !items.is_empty() {
                            tab.focal_focused_once = true;
                            let focal_idx = tab
                                .thread
                                .as_ref()
                                .and_then(|t| t.focal_index_in(&items))
                                .unwrap_or(0);
                            let _ = tab.stream.set_focus(focal_idx, None);
                            if !was_bg {
                                let item_key = items[focal_idx].stream_key();
                                out = out.with_scroll_intent(ScrollIntent {
                                    tab_id,
                                    scroller: StreamScrollerKind::Primary,
                                    op: ScrollOp::AlignItem {
                                        item_key,
                                        sub_path: None,
                                        slot: ScrollSlot::Card,
                                        mode: ScrollAlignMode::AlignEdge { align_top: true },
                                    },
                                });
                            }
                        }

                        if author_hint.is_none()
                            && let Some(resolved_handle) = new_author_handle
                        {
                            out = out.with_route_update(
                                tab_id,
                                XRoute::ConversationThread {
                                    status_id,
                                    author_hint: Some(resolved_handle),
                                },
                                new_title,
                                false,
                            );
                        } else if let Some(t) = new_title {
                            out = out.with_title(tab_id, t);
                        }
                        out
                    }
                    Err(err) => {
                        tracing::warn!(tab_id, status_id, error = ?err, "failed to load X conversation thread");
                        let canonical = XRoute::ConversationThread {
                            status_id,
                            author_hint: author_hint.clone(),
                        }
                        .canonical_url();
                        let mark_deleted_task = if !is_priv && matches!(err, XClientError::NotFound)
                        {
                            let now = now_unix_secs();
                            self.store_coord.spawn_with_stats_if_some(
                                move |store| {
                                    let p = store
                                        .mark_pinned_thread_remotely_deleted(status_id, now)
                                        .ok()
                                        .flatten();
                                    let s = store.stats().unwrap_or_default();
                                    (p, s)
                                },
                                move |stats_gen, res| {
                                    let (preserved, stats) =
                                        res.unwrap_or_else(|_| (None, XStoreStats::default()));
                                    XMessage::PinnedThreadMarkedDeleted {
                                        tab_id,
                                        status_id,
                                        preserved: Box::new(preserved),
                                        stats_gen,
                                        stats,
                                    }
                                },
                            )
                        } else {
                            None
                        };
                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.auth_recovery =
                            err.to_auth_recovery_with_endpoints(&self.endpoints, &canonical);
                        if tab.thread.is_none() {
                            tab.error_message = Some(format!("{err:?}"));
                        }
                        if let Some(task) = mark_deleted_task {
                            PluginOutcome::from_task(task)
                        } else {
                            PluginOutcome::none()
                        }
                    }
                }
            }
            XMessage::TimelineLoaded {
                tab_id,
                expected_route,
                append_cursor,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(cur_route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                if cur_route != expected_route {
                    return PluginOutcome::none();
                }
                match result {
                    Ok(page_box) => {
                        let page = *page_box;
                        let media_ref = state.media.shallow_static_clone();
                        let existing_thumbs: HashMap<String, MediaKey> = state
                            .tab_mut(tab_id)
                            .map(|t| {
                                t.media_thumbs.retain(|_, k| media_ref.is_key_resident(k));
                                t.media_thumbs.clone()
                            })
                            .unwrap_or_default();
                        let thumb_task = self.spawn_thumbnail_downloads_for_posts(
                            tab_id,
                            &page.posts,
                            &existing_thumbs,
                            is_priv,
                        );
                        let mut tasks = vec![thumb_task];
                        if !is_priv
                            && let Some(persist_task) = self.spawn_timeline_persist_task(
                                tab_id,
                                cur_route.clone(),
                                None,
                                page.clone(),
                                append_cursor.is_some(),
                                None,
                            )
                        {
                            tasks.push(persist_task);
                        }
                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.last_refreshed_unix = Some(chrono::Utc::now().timestamp());
                        tab.error_message = None;
                        tab.auth_recovery = None;
                        if append_cursor.is_some() {
                            if tab.timeline().is_some() {
                                let prev_focused = tab.stream.focused_idx;
                                let prev_scroll = tab.stream.scroll_y;
                                let new_len = if let Some(tl) = tab.timeline_mut() {
                                    tl.append_page(page);
                                    tl.project_stream_items().len()
                                } else {
                                    0
                                };
                                if new_len > 0 {
                                    tab.stream.focused_idx = prev_focused.min(new_len - 1);
                                }
                                tab.stream.scroll_y = prev_scroll;
                            } else {
                                tab.set_timeline(Some(TimelineData::from_page(page)));
                            }
                        } else {
                            tab.set_thread(None);
                            tab.set_timeline(Some(TimelineData::from_page(page)));
                        }
                        let is_active = ctx.active_tab == Some(tab_id);
                        let badge_opt =
                            self.reconcile_loaded_posts_and_badge(is_active, is_priv, tab);
                        let mut out = PluginOutcome::from_task(PluginTask::batch(tasks));
                        if let Some(badge) = badge_opt {
                            out = out.with_badge(tab_id, badge);
                        }
                        out
                    }
                    Err(err) => {
                        tracing::warn!(tab_id, route = ?cur_route, error = ?err, "failed to load X timeline");
                        let canonical = cur_route.canonical_url();
                        let tab = state.tab_or_default(tab_id, is_priv);
                        let was_bg = tab.pending_background_poll;
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.auth_recovery =
                            err.to_auth_recovery_with_endpoints(&self.endpoints, &canonical);
                        if !was_bg || !tab.has_loaded_content() {
                            tab.error_message = Some(format!("{err:?}"));
                        }
                        PluginOutcome::none()
                    }
                }
            }
            XMessage::LoadNextTimelinePage(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                let (cursor_opt, cached_prof) = state
                    .tab_mut(tab_id)
                    .map(|t| {
                        if t.loading_more {
                            return (None, None);
                        }
                        let c = t.timeline.as_ref().and_then(|tl| tl.bottom_cursor.clone());
                        if c.is_some() {
                            t.loading_more = true;
                        }
                        (c, t.user_profile.clone())
                    })
                    .unwrap_or((None, None));
                let Some(cursor) = cursor_opt else {
                    return PluginOutcome::none();
                };
                PluginOutcome::from_task(self.spawn_timeline_cursor_load(
                    tab_id,
                    &route,
                    cursor,
                    cached_prof,
                    is_priv,
                ))
            }
            XMessage::UserProfileLoaded {
                tab_id,
                expected_route,
                append_cursor,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(cur_route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                if cur_route != expected_route {
                    return PluginOutcome::none();
                }
                match result {
                    Ok(outcome_box) => {
                        let outcome = *outcome_box;
                        let av_id = outcome.profile.avatar_media_id();
                        let eff_archive = self.effective_archive_settings();
                        let existing_thumbs = state
                            .tab(tab_id)
                            .map(|t| t.media_thumbs.clone())
                            .unwrap_or_default();
                        let mut attachments: Vec<(u64, XMediaAttachment)> = Vec::new();
                        if let Some(ref av_url) = outcome.profile.avatar_url {
                            attachments.push((
                                0,
                                XMediaAttachment {
                                    media_id: outcome.profile.avatar_media_id(),
                                    kind: XMediaKind::Image,
                                    thumb_url: av_url.clone(),
                                    full_urls: Vec::new(),
                                    video_mp4_url: None,
                                    alt_text: None,
                                    width: Some(72),
                                    height: Some(72),
                                    thumb_key: None,
                                    full_key: None,
                                },
                            ));
                        }
                        for p in &outcome.page.posts {
                            for m in &p.media {
                                attachments.push((p.status_id, m.clone()));
                            }
                            if let Some(ref qp) = p.quoted_post {
                                for m in &qp.media {
                                    attachments.push((qp.status_id, m.clone()));
                                }
                            }
                        }
                        let persist_to_disk = eff_archive.retention_policy.persists_unpinned();
                        let pinned = eff_archive.retention_policy.pins_all_ingested();
                        let resident_thumbs: HashMap<String, MediaKey> = existing_thumbs
                            .into_iter()
                            .filter(|(_, k)| state.media.is_key_resident(k))
                            .collect();
                        let thumb_task = self.spawn_thumbnail_downloads_for_attachments(
                            tab_id,
                            attachments,
                            &resident_thumbs,
                            persist_to_disk,
                            pinned,
                            is_priv,
                        );
                        let mut tasks = vec![thumb_task];
                        if !is_priv
                            && let Some(persist_task) = self.spawn_timeline_persist_task(
                                tab_id,
                                cur_route.clone(),
                                Some(outcome.profile.clone()),
                                outcome.page.clone(),
                                append_cursor.is_some(),
                                Some(av_id),
                            )
                        {
                            tasks.push(persist_task);
                        }

                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.last_refreshed_unix = Some(chrono::Utc::now().timestamp());
                        tab.error_message = None;
                        tab.auth_recovery = outcome.auth_recovery;
                        tab.user_profile = Some(outcome.profile);
                        if append_cursor.is_some() {
                            if tab.timeline().is_some() {
                                let prev_focused = tab.stream.focused_idx;
                                let prev_scroll = tab.stream.scroll_y;
                                let new_len = if let Some(tl) = tab.timeline_mut() {
                                    tl.append_page(outcome.page);
                                    tl.project_stream_items().len()
                                } else {
                                    0
                                };
                                if new_len > 0 {
                                    tab.stream.focused_idx = prev_focused.min(new_len - 1);
                                }
                                tab.stream.scroll_y = prev_scroll;
                            } else {
                                tab.set_timeline(Some(TimelineData::from_page(outcome.page)));
                            }
                        } else {
                            tab.set_thread(None);
                            tab.set_timeline(Some(TimelineData::from_page(outcome.page)));
                        }
                        let is_active = ctx.active_tab == Some(tab_id);
                        let badge_opt =
                            self.reconcile_loaded_posts_and_badge(is_active, is_priv, tab);
                        let mut out = PluginOutcome::from_task(PluginTask::batch(tasks));
                        if let Some(badge) = badge_opt {
                            out = out.with_badge(tab_id, badge);
                        }
                        out
                    }
                    Err(err) => {
                        tracing::warn!(tab_id, route = ?cur_route, error = ?err, "failed to load X user profile");
                        let canonical = cur_route.canonical_url();
                        let tab = state.tab_or_default(tab_id, is_priv);
                        let was_bg = tab.pending_background_poll;
                        tab.pending_background_poll = false;
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.auth_recovery =
                            err.to_auth_recovery_with_endpoints(&self.endpoints, &canonical);
                        if !was_bg || !tab.has_loaded_content() {
                            tab.error_message = Some(format!("{err:?}"));
                        }
                        PluginOutcome::none()
                    }
                }
            }
            XMessage::SwitchUserProfileTab {
                tab_id,
                tab: target_ptab,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(XRoute::UserProfile { handle, .. }) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                let new_route = XRoute::UserProfile {
                    handle,
                    tab: target_ptab,
                };
                let title = new_route.default_title();
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.set_timeline(None);
                tab.set_thread(None);
                tab.last_refreshed_unix = None;
                tab.auth_recovery = None;
                tab.error_message = None;
                tab.stream.focused_idx = 0;
                tab.stream.scroll_y = 0.0;
                let task = self.spawn_route_load(tab_id, &new_route, is_priv, tab);
                PluginOutcome::from_task(task).with_route_update(
                    tab_id,
                    new_route,
                    Some(title),
                    true,
                )
            }
            XMessage::TrendsLoaded {
                tab_id,
                expected_route,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(cur_route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                if cur_route != expected_route {
                    return PluginOutcome::none();
                }
                match result {
                    Ok(outcome_box) => {
                        let outcome = *outcome_box;
                        let new_title = outcome
                            .page
                            .resolved_location_name
                            .as_ref()
                            .map(|loc| format!("Trends ({loc})"));
                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.last_refreshed_unix = Some(chrono::Utc::now().timestamp());
                        tab.error_message = None;
                        tab.auth_recovery = None;
                        tab.set_thread(None);
                        if !outcome.locations.is_empty() {
                            tab.trend_locations = outcome.locations;
                        }
                        tab.set_timeline(Some(TimelineData::from_page(outcome.page)));
                        let mut out = PluginOutcome::none();
                        if let Some(t) = new_title {
                            out = out.with_title(tab_id, t);
                        }
                        out
                    }
                    Err(err) => {
                        tracing::warn!(tab_id, route = ?cur_route, error = ?err, "failed to load X regional trends");
                        let canonical = cur_route.canonical_url();
                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.loading = false;
                        tab.loading_more = false;
                        tab.auth_recovery =
                            err.to_auth_recovery_with_endpoints(&self.endpoints, &canonical);
                        tab.error_message = Some(format!("{err:?}"));
                        PluginOutcome::none()
                    }
                }
            }
            XMessage::ToggleTrendLocationPicker(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.location_picker_open = !tab.location_picker_open;
                if tab.location_picker_open {
                    PluginOutcome::none().with_focus_target(scry_plugin_sdk::FocusTarget::PluginInput {
                        role: scry_plugin_sdk::PluginInputRole::Custom("trend_location_filter"),
                        select_all: true,
                    })
                } else {
                    PluginOutcome::none()
                }
            }
            XMessage::SetTrendLocationFilter { tab_id, query } => {
                let is_priv = state.is_tab_private(tab_id);
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.location_filter_query = query;
                tab.location_picker_open = true;
                PluginOutcome::none()
            }
            XMessage::SubmitTrendLocationFilter(tab_id) => {
                let query = state
                    .tab(tab_id)
                    .map(|t| t.location_filter_query.trim().to_string())
                    .unwrap_or_default();
                let locs = state
                    .tab(tab_id)
                    .filter(|t| !t.trend_locations.is_empty())
                    .map(|t| t.trend_locations.clone())
                    .or_else(|| self.client.cached_trend_locations().map(|(_, l)| l))
                    .unwrap_or_else(fallback_common_trend_locations);
                let target_woeid = if let Some(matched) = resolve_trend_location(&locs, &query) {
                    Some(matched.woeid)
                } else {
                    query.parse::<u32>().ok().filter(|&n| n > 0)
                };
                if let Some(woeid) = target_woeid {
                    return self.update(
                        ctx,
                        state,
                        XMessage::SelectTrendLocation { tab_id, woeid },
                    );
                }
                PluginOutcome::none()
            }
            XMessage::SelectTrendLocation { tab_id, woeid } => {
                let is_priv = state.is_tab_private(tab_id);
                let new_route = XRoute::Trends {
                    woeid: woeid.max(1),
                    explore_tab: None,
                };
                let loc_title = state
                    .tab(tab_id)
                    .and_then(|t| {
                        t.trend_locations
                            .iter()
                            .find(|l| l.woeid == woeid)
                            .map(|l| format!("Trends ({})", l.name))
                    })
                    .unwrap_or_else(|| new_route.default_title());
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.location_picker_open = false;
                tab.set_timeline(None);
                tab.set_thread(None);
                tab.last_refreshed_unix = None;
                tab.auth_recovery = None;
                tab.error_message = None;
                tab.stream.focused_idx = 0;
                tab.stream.scroll_y = 0.0;
                let task = self.spawn_route_load(tab_id, &new_route, is_priv, tab);
                PluginOutcome::from_task(task).with_route_update(
                    tab_id,
                    new_route,
                    Some(loc_title),
                    true,
                )
            }
            XMessage::SwitchExploreCategory { tab_id, category } => {
                let is_priv = state.is_tab_private(tab_id);
                let cur_woeid = match state.route(tab_id) {
                    Some(XRoute::Trends { woeid, .. }) => *woeid,
                    _ => self.settings.default_trend_woeid.max(1),
                };
                let new_route = XRoute::Trends {
                    woeid: cur_woeid,
                    explore_tab: category,
                };
                let title = new_route.default_title();
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.location_picker_open = false;
                tab.set_timeline(None);
                tab.set_thread(None);
                tab.last_refreshed_unix = None;
                tab.auth_recovery = None;
                tab.error_message = None;
                tab.stream.focused_idx = 0;
                tab.stream.scroll_y = 0.0;
                let task = self.spawn_route_load(tab_id, &new_route, is_priv, tab);
                PluginOutcome::from_task(task).with_route_update(
                    tab_id,
                    new_route,
                    Some(title),
                    true,
                )
            }
            XMessage::SetDefaultTrendLocationInput(raw_input) => {
                self.default_trend_location_draft = raw_input.clone();
                let trimmed = raw_input.trim();
                let cached_locs = self
                    .client
                    .cached_trend_locations()
                    .map(|(_, l)| l)
                    .unwrap_or_else(fallback_common_trend_locations);
                if trimmed.is_empty() {
                    self.settings.default_trend_woeid = 1;
                    self.settings.default_trend_location_label = "Worldwide".to_string();
                    return PluginOutcome::none().with_save_settings();
                }
                if let Ok(num) = trimmed.parse::<u32>()
                    && num > 0
                {
                    self.settings.default_trend_woeid = num;
                    self.settings.default_trend_location_label = cached_locs
                        .iter()
                        .find(|l| l.woeid == num)
                        .map(|l| l.name.clone())
                        .unwrap_or_else(|| format!("WOEID {num}"));
                    return PluginOutcome::none().with_save_settings();
                }
                let lower = trimmed.to_ascii_lowercase();
                if let Some(exact) = cached_locs.iter().find(|l| {
                    l.name.to_ascii_lowercase() == lower
                        || (l
                            .country_code
                            .as_ref()
                            .is_some_and(|cc| cc.to_ascii_lowercase() == lower)
                            && l.place_type.eq_ignore_ascii_case("Country"))
                }) {
                    self.settings.default_trend_woeid = exact.woeid;
                    self.settings.default_trend_location_label = exact.name.clone();
                    return PluginOutcome::none().with_save_settings();
                }
                PluginOutcome::none()
            }
            XMessage::CommitDefaultTrendLocationInput => {
                let trimmed = self.default_trend_location_draft.trim().to_string();
                let cached_locs = self
                    .client
                    .cached_trend_locations()
                    .map(|(_, l)| l)
                    .unwrap_or_else(fallback_common_trend_locations);
                if trimmed.is_empty() {
                    self.settings.default_trend_woeid = 1;
                    self.settings.default_trend_location_label = "Worldwide".to_string();
                    self.default_trend_location_draft = "Worldwide".to_string();
                } else if let Some(matched) = resolve_trend_location(&cached_locs, &trimmed) {
                    self.settings.default_trend_woeid = matched.woeid;
                    self.settings.default_trend_location_label = matched.name.clone();
                    self.default_trend_location_draft = matched.name.clone();
                } else if let Ok(num) = trimmed.parse::<u32>()
                    && num > 0
                {
                    self.settings.default_trend_woeid = num;
                    self.settings.default_trend_location_label = format!("WOEID {num}");
                    self.default_trend_location_draft = num.to_string();
                } else {
                    self.default_trend_location_draft =
                        self.settings.default_trend_location_label.clone();
                }
                PluginOutcome::none().with_save_settings()
            }
            XMessage::ResetDefaultTrendLocation => {
                self.settings.default_trend_woeid = 1;
                self.settings.default_trend_location_label = "Worldwide".to_string();
                self.default_trend_location_draft = "Worldwide".to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SwitchHomeMode { tab_id, mode } => {
                let is_priv = state.is_tab_private(tab_id);
                let new_route = XRoute::HomeTimeline { mode };
                let title = new_route.default_title();
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.set_timeline(None);
                tab.set_thread(None);
                tab.last_refreshed_unix = None;
                tab.stream.focused_idx = 0;
                tab.stream.scroll_y = 0.0;
                let task = self.spawn_route_load(tab_id, &new_route, is_priv, tab);
                PluginOutcome::from_task(task).with_route_update(
                    tab_id,
                    new_route,
                    Some(title),
                    true,
                )
            }
            XMessage::SwitchSearchTab { tab_id, tab: stab } => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(XRoute::Search { query, .. }) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                let new_route = XRoute::Search { query, tab: stab };
                let title = new_route.default_title();
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.set_timeline(None);
                tab.set_thread(None);
                tab.last_refreshed_unix = None;
                tab.stream.focused_idx = 0;
                tab.stream.scroll_y = 0.0;
                let task = self.spawn_route_load(tab_id, &new_route, is_priv, tab);
                PluginOutcome::from_task(task).with_route_update(
                    tab_id,
                    new_route,
                    Some(title),
                    true,
                )
            }
            XMessage::ActivateTrend { tab_id, query } => {
                let route = XRoute::Search {
                    query,
                    tab: SearchTab::Top,
                };
                let title = route.default_title();
                PluginOutcome::none().with_nav(Some(tab_id), NavAction::OpenNew { title, route })
            }
            XMessage::SetLiveSearchDraft { tab_id, query } => {
                let is_priv = state.is_tab_private(tab_id);
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.live_search_draft = Some(query);
                PluginOutcome::none()
            }
            XMessage::SubmitLiveSearch(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                let current_route = state.route(tab_id).cloned();
                let raw_query = state
                    .tab(tab_id)
                    .and_then(|t| t.live_search_draft.as_deref())
                    .or(match current_route.as_ref() {
                        Some(XRoute::Search { query, .. }) => Some(query.as_str()),
                        _ => None,
                    })
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if raw_query.is_empty() {
                    return PluginOutcome::none();
                }
                match current_route {
                    Some(XRoute::Search { tab: stab, .. }) => {
                        let new_route = XRoute::Search {
                            query: raw_query,
                            tab: stab,
                        };
                        let title = new_route.default_title();
                        let tab = state.tab_or_default(tab_id, is_priv);
                        tab.live_search_draft = None;
                        tab.set_timeline(None);
                        tab.set_thread(None);
                        tab.last_refreshed_unix = None;
                        tab.stream.focused_idx = 0;
                        tab.stream.scroll_y = 0.0;
                        let task = self.spawn_route_load(tab_id, &new_route, is_priv, tab);
                        PluginOutcome::from_task(task).with_route_update(
                            tab_id,
                            new_route,
                            Some(title),
                            true,
                        )
                    }
                    Some(XRoute::UserProfile { handle, .. }) => {
                        let scoped = crate::core::build_profile_search_query(&handle, &raw_query);
                        if scoped.is_empty() {
                            return PluginOutcome::none();
                        }
                        let route = XRoute::Search {
                            query: scoped,
                            tab: SearchTab::Top,
                        };
                        let title = route.default_title();
                        PluginOutcome::none()
                            .with_nav(Some(tab_id), NavAction::OpenNew { title, route })
                    }
                    _ => {
                        let route = XRoute::Search {
                            query: raw_query,
                            tab: SearchTab::Top,
                        };
                        let title = route.default_title();
                        PluginOutcome::none()
                            .with_nav(Some(tab_id), NavAction::OpenNew { title, route })
                    }
                }
            }
            XMessage::ToggleFilterAuthor { tab_id, handle } => {
                let Some(clean) = crate::core::normalize_x_handle(&handle) else {
                    return PluginOutcome::none();
                };
                let clean = clean.to_string();
                let existed = self.is_author_filtered(&clean);
                let toast = if existed {
                    self.settings
                        .filter_rules
                        .retain(|r| !crate::core::matches_handle_filter_rule(r, &clean));
                    scry_core::TabToast::info(format!("Removed filter for @{clean}"))
                } else {
                    let rule = XFilterRule::new(
                        XFilterKind::Handle,
                        clean.clone(),
                        XFilterAction::CollapseStub,
                    );
                    rule.precompile();
                    self.settings.filter_rules.push(rule);
                    scry_core::TabToast::info(format!("Filtered @{clean} (collapsed)"))
                };
                self.sync_filter_rules_text();
                let tids = state.tabs.live_ids();
                for tid in tids {
                    if let Some(t) = state.tab_mut(tid) {
                        self.clamp_tab_focus_after_filter_change(t);
                    }
                }
                let mut outcome = PluginOutcome::none().with_save_settings();
                outcome.push_tab_toast(
                    tab_id,
                    toast,
                    Some(std::time::Duration::from_secs(2)),
                );
                outcome
            }
            XMessage::ExpandReplyCursor { tab_id, cursor } => {
                let is_priv = state.is_tab_private(tab_id);
                let Some(focal_id) = state
                    .tab(tab_id)
                    .and_then(|t| t.thread.as_ref().map(|th| th.focal_status_id))
                else {
                    return PluginOutcome::none();
                };
                if let Some(tab) = state.tab_mut(tab_id)
                    && !tab.expanding_cursors.insert(cursor.clone())
                {
                    return PluginOutcome::none();
                }
                let client = self.client.clone();
                let sandboxed = self.is_sandboxed;
                PluginOutcome::from_task(PluginTask::future(async move {
                    let result =
                        fetch_reply_cursor_json(&client, focal_id, &cursor, is_private_flag(is_priv), sandboxed)
                            .await;
                    XMessage::ReplyCursorExpanded {
                        tab_id,
                        cursor,
                        result,
                    }
                }))
            }
            XMessage::ReplyCursorExpanded {
                tab_id,
                cursor,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let canonical = state
                    .route(tab_id)
                    .map(XRoute::canonical_url)
                    .unwrap_or_else(|| self.endpoints.web_home_url());
                let endpoints = self.endpoints.clone();
                let mut tasks = Vec::new();
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.expanding_cursors.remove(&cursor);
                    match result {
                        Ok(json) => {
                            let eff_archive = self.effective_archive_settings();
                            let existing = tab.media_thumbs.clone();
                            let existing_origs = tab.media_origs.clone();
                            if let Some(thread) = tab.thread_mut() {
                                merge_cursor_expansion_into_thread(
                                    thread,
                                    &cursor,
                                    &json,
                                    &endpoints,
                                );
                            }
                            let has_missing_media = tab.has_missing_full_media();
                            let effect = tab.archive_state.on_thread_refreshed(
                                is_priv,
                                eff_archive,
                                false,
                                false,
                                has_missing_media,
                            );
                            let pinned = effect.persist_permanent;
                            let persist = effect.persist_permanent || effect.persist_rolling;
                            if let Some(thread) = tab.thread().cloned() {
                                if persist && !is_priv {
                                    let now = now_unix_secs();
                                    let thread_bg = thread.clone();
                                    let persist_rolling = effect.persist_rolling;
                                    tasks.push(self.spawn_store_write_and_stats(move |store| {
                                        let _ = store.ingest_thread(
                                            &thread_bg,
                                            eff_archive.retention_policy,
                                            pinned,
                                            now,
                                        );
                                        if persist_rolling {
                                            let _ = store.prune_rolling_cache_throttled(
                                                now,
                                                eff_archive.rolling_max_age_days,
                                                eff_archive.rolling_max_size_mib,
                                            );
                                        }
                                    }));
                                }
                                if effect.download_missing_full_media {
                                    let (orig_count, task) = self
                                        .spawn_pin_archive_media_downloads_with_priority(
                                            tab_id,
                                            &thread,
                                            &existing,
                                            &existing_origs,
                                            RequestPriority::Background,
                                        );
                                    if orig_count == 0 {
                                        tab.archive_state.finish_full_media_download(
                                            !tab.has_missing_full_media(),
                                        );
                                    } else {
                                        tab.pending_full_media_downloads = tab
                                            .pending_full_media_downloads
                                            .saturating_add(orig_count);
                                    }
                                    tasks.push(task);
                                } else {
                                    tasks.push(self.spawn_thumbnail_downloads_for_thread(
                                        tab_id,
                                        &thread,
                                        &existing,
                                        persist,
                                        pinned,
                                        is_priv,
                                    ));
                                }
                            }
                            nested_replies::sync_threaded_auto_nested_replies(
                                tab,
                                self.settings.hide_posts_before_op,
                            );
                        }
                        Err(err) => {
                            if let Some(rec) =
                                err.to_auth_recovery_with_endpoints(&endpoints, &canonical)
                            {
                                tab.auth_recovery = Some(rec);
                            }
                        }
                    }
                }
                PluginOutcome::from_task(PluginTask::batch(tasks))
            }
            XMessage::ActivateMediaTile {
                tab_id,
                status_id,
                tile_idx,
            } => self.handle_media_tile_activation(tab_id, status_id, tile_idx, &mut state),
            XMessage::ToggleMediaZoom {
                tab_id,
                status_id,
                tile_idx,
            } => self.handle_media_zoom_toggle(tab_id, status_id, tile_idx, &mut state),
            XMessage::RevealSensitiveTile {
                tab_id,
                status_id,
                tile_idx,
            } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.stream
                        .reveal_sensitive_media(status_id, Some(XSubKey::MediaTile(tile_idx)));
                }
                PluginOutcome::none()
            }
            XMessage::MediaFetched {
                tab_id,
                media_id,
                is_orig,
                is_private,
                disk_path,
                bytes,
            } => {
                let real_private_tab = state.is_tab_private(tab_id);
                let key = if is_private {
                    let Some(raw_bytes) = bytes.filter(|b| !b.is_empty()) else {
                        return PluginOutcome::none();
                    };
                    let kind_tag = if is_orig { "orig" } else { "thumb" };
                    let role = if is_orig {
                        scry_core::EphemeralMediaRole::FullOriginal
                    } else {
                        scry_core::EphemeralMediaRole::Thumbnail
                    };
                    let eph = MediaKey::ephemeral(format!("x_{tab_id}_{kind_tag}_{media_id}"));
                    state.media.store_ephemeral_bytes(
                        tab_id,
                        role,
                        real_private_tab,
                        &eph,
                        raw_bytes,
                    );
                    if is_orig {
                        state.media.pin_tab_expanded(tab_id, &eph);
                    }
                    eph
                } else if let Some(p) = disk_path {
                    let dk = MediaKey::disk(p);
                    if is_orig {
                        state.media.pin_tab_expanded(tab_id, &dk);
                    }
                    dk
                } else {
                    return PluginOutcome::none();
                };
                if let Some(tab) = state.tab_mut(tab_id) {
                    if is_orig {
                        tab.media_origs.insert(media_id, key);
                        if tab.archive_state.full_media_downloading {
                            tab.pending_full_media_downloads =
                                tab.pending_full_media_downloads.saturating_sub(1);
                            if tab.pending_full_media_downloads == 0
                                || !tab.has_missing_full_media()
                            {
                                tab.pending_full_media_downloads = 0;
                                tab.archive_state
                                    .finish_full_media_download(!tab.has_missing_full_media());
                            }
                        }
                    } else {
                        tab.media_thumbs.insert(media_id, key);
                    }
                }
                PluginOutcome::none()
            }
            XMessage::ActivateQuotedPost {
                tab_id,
                origin_status_id,
                quoted_status_id,
                quoted_author_handle,
            } => {
                let settings_snap = self.settings.clone();
                if let Some(tab) = state.tab_mut(tab_id) {
                    let items = tab.projected_items_with_settings(&settings_snap);
                    if let Some(target_idx) = items.iter().position(|it| {
                        matches!(it, XStreamItem::Post { post, .. } if post.status_id == quoted_status_id)
                    }) {
                        let origin_sub = tab.stream.sub_focus;
                        let origin_scroll = tab.stream.scroll_y;
                        tab.stream.jump_list.record_jump(StreamJumpEntry::new(
                            origin_status_id,
                            origin_sub,
                            origin_scroll,
                        ));
                        let _ = tab.stream.set_focus(target_idx, None);
                        return PluginOutcome::none().with_scroll_intent(ScrollIntent {
                            tab_id,
                            scroller: StreamScrollerKind::Primary,
                            op: ScrollOp::AlignItem {
                                item_key: clamp_stream_item_key(quoted_status_id),
                                sub_path: None,
                                slot: ScrollSlot::Card,
                                mode: ScrollAlignMode::AlignEdge { align_top: true },
                            },
                        });
                    }
                }
                let hint = (!quoted_author_handle.trim().is_empty()
                    && quoted_author_handle != "unknown")
                    .then_some(quoted_author_handle.clone());
                let route = XRoute::ConversationThread {
                    status_id: quoted_status_id,
                    author_hint: hint,
                };
                let title = route.default_title();
                PluginOutcome::none().with_nav(Some(tab_id), NavAction::OpenNew { title, route })
            }
            XMessage::OpenOutboundUrl { tab_id, url } => {
                PluginOutcome::none().with_cross_url(Some(tab_id), url, CrossUrlMode::OpenChild)
            }
            XMessage::OpenOutboundUrlBackground { tab_id, url } => PluginOutcome::none()
                .with_cross_url(Some(tab_id), url, CrossUrlMode::OpenChildBackground),
            XMessage::ActivateMention { tab_id, handle } => {
                let clean = handle.trim().trim_start_matches('@').to_string();
                if clean.is_empty() {
                    return PluginOutcome::none();
                }
                let route = XRoute::UserProfile {
                    handle: clean,
                    tab: UserProfileTab::Posts,
                };
                let title = route.default_title();
                PluginOutcome::none().with_nav(Some(tab_id), NavAction::OpenNew { title, route })
            }
            XMessage::ActivateMentionBackground { tab_id, handle } => {
                let clean = handle.trim().trim_start_matches('@').to_string();
                if clean.is_empty() {
                    return PluginOutcome::none();
                }
                let route = XRoute::UserProfile {
                    handle: clean,
                    tab: UserProfileTab::Posts,
                };
                let title = route.default_title();
                PluginOutcome::none()
                    .with_nav(Some(tab_id), NavAction::OpenBackground { title, route })
            }
            XMessage::ActivateHashtag { tab_id, tag } => {
                let clean = tag.trim().trim_start_matches('#');
                if clean.is_empty() {
                    return PluginOutcome::none();
                }
                let route = XRoute::Search {
                    query: format!("#{clean}"),
                    tab: SearchTab::Top,
                };
                let title = route.default_title();
                PluginOutcome::none().with_nav(Some(tab_id), NavAction::OpenNew { title, route })
            }
            XMessage::ActivateHashtagBackground { tab_id, tag } => {
                let clean = tag.trim().trim_start_matches('#');
                if clean.is_empty() {
                    return PluginOutcome::none();
                }
                let route = XRoute::Search {
                    query: format!("#{clean}"),
                    tab: SearchTab::Top,
                };
                let title = route.default_title();
                PluginOutcome::none()
                    .with_nav(Some(tab_id), NavAction::OpenBackground { title, route })
            }
            XMessage::OpenAuthRecoveryBrowser(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                let target_url = state
                    .tab(tab_id)
                    .and_then(|t| t.auth_recovery.as_ref().map(|r| r.browser_url.clone()))
                    .or_else(|| state.route(tab_id).map(XRoute::canonical_url))
                    .unwrap_or_else(|| self.endpoints.web_home_url());
                PluginOutcome::none().with_auth_recovery(AuthRecoveryRequest {
                    tab_id: Some(tab_id),
                    sub_key: None,
                    is_private: is_priv,
                    domain: "x.com".to_string(),
                    browser_url: target_url,
                    action: AuthRecoveryAction::OpenBrowser,
                    sandbox_browser_dirs: Vec::new(),
                })
            }
            XMessage::AuthRecovery {
                tab_id,
                is_private,
                action,
            } => {
                let eff_priv =
                    is_private || tab_id.is_some_and(|tid| state.is_tab_private(tid));
                let target_url = if let Some(tid) = tab_id {
                    state
                        .tab(tid)
                        .and_then(|t| t.auth_recovery.as_ref().map(|r| r.browser_url.clone()))
                        .or_else(|| state.route(tid).map(XRoute::canonical_url))
                        .unwrap_or_else(|| self.endpoints.web_home_url())
                } else {
                    self.composer_lane(eff_priv)
                        .auth_recovery
                        .as_ref()
                        .map(|r| r.browser_url.clone())
                        .unwrap_or_else(|| self.endpoints.web_home_url())
                };
                PluginOutcome::none().with_auth_recovery(AuthRecoveryRequest {
                    tab_id,
                    sub_key: None,
                    is_private: eff_priv,
                    domain: "x.com".to_string(),
                    browser_url: target_url,
                    action,
                    sandbox_browser_dirs: Vec::new(),
                })
            }
            XMessage::ImportCookiesFromBrowser(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                let report = self
                    .cookie_store
                    .import_from_local_browsers(self.is_sandboxed, is_priv);
                if !is_priv && report.imported_count > 0 {
                    self.cookie_store.save_nonblocking(self.is_sandboxed);
                }
                self.client.reset_circuit_breaker();
                let Some(route) = state.route(tab_id).cloned() else {
                    return PluginOutcome::none();
                };
                let tab = state.tab_or_default(tab_id, is_priv);
                PluginOutcome::from_task(
                    self.spawn_route_load_force_remote(tab_id, &route, is_priv, tab),
                )
            }
            XMessage::StreamFocusSynced {
                tab_id,
                focused_idx,
                sub_focus,
                scroll_y,
            } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.stream.focused_idx = focused_idx;
                    tab.stream.sub_focus = sub_focus;
                    tab.stream.scroll_y = scroll_y;
                }
                PluginOutcome::none()
            }
            XMessage::SetDefaultConversationMode(mode) => {
                self.settings.default_conversation_mode = mode;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetDefaultListingViewMode(mode) => {
                self.settings.default_listing_view_mode = mode;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::CardLayoutSettings(action) => {
                let mut outcome = PluginOutcome::none();
                scry_plugin_sdk::apply_plugin_card_layout_policy(
                    &mut self.settings.card_layout_override,
                    self.global_card_layout,
                    &mut self.max_card_width_draft,
                    action,
                    &mut outcome,
                );
                self.settings
                    .sync_effective_card_layout(self.global_card_layout);
                outcome
            }
            XMessage::SetCardWidthMode(mode) => {
                self.settings.card_width_mode = mode;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetMaxCardWidthInput(raw) => {
                self.max_card_width_draft = raw;
                if let Ok(parsed) = self.max_card_width_draft.trim().parse::<u32>() {
                    let next = if parsed == 0 { 0 } else { parsed.max(240) };
                    if parsed == 0 || parsed >= 240 {
                        self.settings.max_card_width = next;
                        return PluginOutcome::none().with_save_settings();
                    }
                }
                PluginOutcome::none()
            }
            XMessage::CommitMaxCardWidthInput => {
                if let Ok(parsed) = self.max_card_width_draft.trim().parse::<u32>() {
                    let next = if parsed == 0 { 0 } else { parsed.max(240) };
                    self.settings.max_card_width = next;
                    self.max_card_width_draft = next.to_string();
                    PluginOutcome::none().with_save_settings()
                } else {
                    self.max_card_width_draft = self.settings.max_card_width.to_string();
                    PluginOutcome::none()
                }
            }
            XMessage::StepMaxCardWidth(delta) => {
                let cur = self.settings.max_card_width as i32;
                let next = if cur == 0 && delta > 0 {
                    240
                } else {
                    let sum = cur + delta;
                    if sum < 240 { 0 } else { sum as u32 }
                };
                self.settings.max_card_width = next;
                self.max_card_width_draft = next.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetMaxCardWidth(val) => {
                let next = if val == 0 { 0 } else { val.max(240) };
                self.settings.max_card_width = next;
                self.max_card_width_draft = next.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::ToggleBlurSensitive(val) => {
                self.settings.blur_sensitive_media = val;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::ToggleShowCommunityNotes(val) => {
                self.settings.show_community_notes = val;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::ViewPostQuotes { tab_id, status_id } => {
                if status_id == 0 {
                    return PluginOutcome::none();
                }
                let route = XRoute::Search {
                    query: format!("quoted_tweet_id:{status_id}"),
                    tab: SearchTab::Latest,
                };
                let title = route.default_title();
                PluginOutcome::none().with_nav(Some(tab_id), NavAction::OpenNew { title, route })
            }
            XMessage::ToggleEnforceRateLimits(val) => {
                self.settings.enforce_rate_limits = val;
                self.rate_limiter.set_enforce_rate_limits(val);
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SettingsImportBrowserCookies => {
                let report = self
                    .cookie_store
                    .import_from_local_browsers(self.is_sandboxed, false);
                if report.imported_count > 0 {
                    self.cookie_store.save_nonblocking(self.is_sandboxed);
                    self.client.reset_circuit_breaker();
                    PluginOutcome::none().with_settings_status(SettingsStatus::Success(format!(
                        "Imported {} .x.com session cookie(s)",
                        report.imported_count
                    )))
                } else {
                    PluginOutcome::none().with_settings_status(SettingsStatus::Error(
                        "No .x.com session cookies found in local browsers".to_string(),
                    ))
                }
            }
            XMessage::TogglePinThread(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                if is_priv {
                    return PluginOutcome::none();
                }
                let eff_archive = self.effective_archive_settings();
                let Some((effect, thread_opt, existing_thumbs, existing_origs)) =
                    state.tab_mut(tab_id).and_then(|tab| {
                        let effect = tab.archive_state.toggle_archive(is_priv, eff_archive)?;
                        Some((
                            effect,
                            tab.thread.clone(),
                            tab.media_thumbs.clone(),
                            tab.media_origs.clone(),
                        ))
                    })
                else {
                    return PluginOutcome::none();
                };
                let Some(thread) = thread_opt else {
                    return PluginOutcome::none();
                };
                let now = now_unix_secs();
                let mut tasks = Vec::new();
                match effect {
                    ArchiveToggleEffect::Archive {
                        download_full_media,
                    } => {
                        if let Some(tab) = state.tab_mut(tab_id) {
                            for p in thread
                                .ancestors
                                .iter()
                                .chain(thread.focal_post.iter())
                                .chain(thread.replies.iter().map(|(r, _)| r))
                            {
                                tab.pinned_post_ids.insert(p.status_id);
                            }
                        }
                        let thread_bg = thread.clone();
                        tasks.push(self.spawn_store_write_and_stats(move |store| {
                            let _ = store.set_thread_pinned(
                                thread_bg.focal_status_id,
                                true,
                                Some(&thread_bg),
                                now,
                            );
                            if download_full_media {
                                let _ = store.set_thread_full_media_archived(
                                    thread_bg.focal_status_id,
                                    true,
                                );
                            }
                        }));
                        if download_full_media {
                            let (orig_count, dl_task) = self.spawn_pin_archive_media_downloads(
                                tab_id,
                                &thread,
                                &existing_thumbs,
                                &existing_origs,
                            );
                            if let Some(tab) = state.tab_mut(tab_id) {
                                if orig_count == 0 {
                                    tab.archive_state
                                        .finish_full_media_download(!tab.has_missing_full_media());
                                } else {
                                    tab.pending_full_media_downloads =
                                        tab.pending_full_media_downloads.saturating_add(orig_count);
                                }
                            }
                            tasks.push(dl_task);
                        } else {
                            tasks.push(self.spawn_thumbnail_downloads_for_thread(
                                tab_id,
                                &thread,
                                &existing_thumbs,
                                true,
                                true,
                                false,
                            ));
                        }
                    }
                    ArchiveToggleEffect::DemoteToRolling
                    | ArchiveToggleEffect::RemoveFromArchive => {
                        if let Some(tab) = state.tab_mut(tab_id) {
                            tab.pinned_post_ids.clear();
                            tab.pending_full_media_downloads = 0;
                        }
                        let thread_bg = thread.clone();
                        tasks.push(self.spawn_store_write_and_stats(move |store| {
                            let _ = store.unarchive_thread(
                                thread_bg.focal_status_id,
                                eff_archive.retention_policy,
                                Some(&thread_bg),
                                now,
                            );
                        }));
                    }
                }
                let toast = match effect {
                    ArchiveToggleEffect::Archive {
                        download_full_media: true,
                    } => scry_core::TabToast::success("Archiving thread with full media..."),
                    ArchiveToggleEffect::Archive {
                        download_full_media: false,
                    } => scry_core::TabToast::success("Archived thread"),
                    ArchiveToggleEffect::DemoteToRolling
                    | ArchiveToggleEffect::RemoveFromArchive => {
                        scry_core::TabToast::info("Unarchived thread")
                    }
                };
                PluginOutcome::from_task(PluginTask::batch(tasks)).with_tab_toast(
                    tab_id,
                    toast,
                    Some(std::time::Duration::from_secs(2)),
                )
            }
            XMessage::ArchiveThreadFullMedia(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                if is_priv {
                    return PluginOutcome::none();
                }
                let Some((thread_opt, existing_thumbs, existing_origs)) =
                    state.tab_mut(tab_id).and_then(|tab| {
                        if !tab.archive_state.request_full_media(is_priv) {
                            return None;
                        }
                        Some((
                            tab.thread.clone(),
                            tab.media_thumbs.clone(),
                            tab.media_origs.clone(),
                        ))
                    })
                else {
                    return PluginOutcome::none();
                };
                let Some(thread) = thread_opt else {
                    if let Some(tab) = state.tab_mut(tab_id) {
                        tab.archive_state.finish_full_media_download(false);
                    }
                    return PluginOutcome::none();
                };
                let now = now_unix_secs();
                let mut tasks = Vec::new();
                if let Some(tab) = state.tab_mut(tab_id) {
                    for p in thread
                        .ancestors
                        .iter()
                        .chain(thread.focal_post.iter())
                        .chain(thread.replies.iter().map(|(r, _)| r))
                    {
                        tab.pinned_post_ids.insert(p.status_id);
                    }
                }
                let thread_bg = thread.clone();
                tasks.push(self.spawn_store_write_and_stats(move |store| {
                    let _ = store.set_thread_pinned(
                        thread_bg.focal_status_id,
                        true,
                        Some(&thread_bg),
                        now,
                    );
                    let _ = store
                        .set_thread_full_media_archived(thread_bg.focal_status_id, true);
                }));
                let (orig_count, dl_task) = self.spawn_pin_archive_media_downloads(
                    tab_id,
                    &thread,
                    &existing_thumbs,
                    &existing_origs,
                );
                if let Some(tab) = state.tab_mut(tab_id) {
                    if orig_count == 0 {
                        tab.archive_state
                            .finish_full_media_download(!tab.has_missing_full_media());
                    } else {
                        tab.pending_full_media_downloads =
                            tab.pending_full_media_downloads.saturating_add(orig_count);
                    }
                }
                tasks.push(dl_task);
                PluginOutcome::from_task(PluginTask::batch(tasks)).with_tab_toast(
                    tab_id,
                    scry_core::TabToast::success("Archiving thread with full media..."),
                    Some(std::time::Duration::from_secs(2)),
                )
            }
            XMessage::TogglePinPost { tab_id, status_id } => {
                if state.is_tab_private(tab_id) {
                    return PluginOutcome::none();
                }
                let Some((post, target_pin, existing_thumbs, existing_origs)) =
                    state.tab(tab_id).and_then(|tab| {
                        let p = tab.find_post(status_id)?.clone();
                        let currently_pinned =
                            tab.is_archived() || tab.pinned_post_ids.contains(&status_id);
                        Some((
                            p,
                            !currently_pinned,
                            tab.media_thumbs.clone(),
                            tab.media_origs.clone(),
                        ))
                    })
                else {
                    return PluginOutcome::none();
                };
                if let Some(tab) = state.tab_mut(tab_id) {
                    if target_pin {
                        tab.pinned_post_ids.insert(status_id);
                    } else {
                        tab.pinned_post_ids.remove(&status_id);
                    }
                }
                let mut tasks = Vec::new();
                let post_bg = post.clone();
                let now = now_unix_secs();
                tasks.push(self.spawn_store_write_and_stats(move |store| {
                    let _ = store.set_post_pinned(&post_bg, target_pin, now);
                }));
                if target_pin {
                    tasks.push(self.spawn_pin_post_media_downloads(
                        tab_id,
                        &post,
                        &existing_thumbs,
                        &existing_origs,
                    ));
                }
                PluginOutcome::from_task(PluginTask::batch(tasks))
            }
            XMessage::ArchiveSettings(action) => {
                let mut outcome = PluginOutcome::none();
                scry_plugin_sdk::apply_plugin_archive_policy(
                    &mut self.settings.archive_override,
                    &mut self.archive_drafts,
                    self.global_archive,
                    action,
                    &mut outcome,
                );
                outcome
            }
            XMessage::SettingsPruneRollingCacheNow => {
                let eff_archive = self.effective_archive_settings();
                let now = now_unix_secs();
                if let Some(task) = self.store_coord.spawn_with_stats_if_some(
                    move |store| {
                        match store.prune_rolling_cache(
                            now,
                            eff_archive.rolling_max_age_days,
                            eff_archive.rolling_max_size_mib,
                        ) {
                            Ok(_) => Ok(store.stats().unwrap_or_default()),
                            Err(e) => Err(e),
                        }
                    },
                    |stats_gen, res| XMessage::RollingCachePruned {
                        stats_gen,
                        result: res.and_then(|r| r),
                    },
                ) {
                    PluginOutcome::from_task(task)
                } else {
                    PluginOutcome::none()
                }
            }
            XMessage::StoreStatsLoaded { stats_gen, stats } => {
                self.store_coord
                    .accept_stats(stats_gen, stats, &mut self.cached_store_stats);
                let media_ref = state.media.shallow_static_clone();
                let mut dead_keys = Vec::new();
                for (_, tab) in state.tabs.iter_live_mut() {
                    for map in [&mut tab.media_thumbs, &mut tab.media_origs] {
                        map.retain(|_, key| {
                            let alive = match key {
                                MediaKey::Disk(p) => p.is_file(),
                                MediaKey::Ephemeral(_) => true,
                            };
                            if !alive {
                                dead_keys.push(key.clone());
                            }
                            alive
                        });
                    }
                }
                for dk in dead_keys {
                    media_ref.invalidate_key(dk);
                }
                PluginOutcome::none()
            }
            XMessage::RollingCachePruned { stats_gen, result } => match result {
                Ok(stats) => {
                    self.store_coord
                        .accept_stats(stats_gen, stats, &mut self.cached_store_stats);
                    let media_ref = state.media.shallow_static_clone();
                    let mut dead_keys = Vec::new();
                    for (_, tab) in state.tabs.iter_live_mut() {
                        for map in [&mut tab.media_thumbs, &mut tab.media_origs] {
                            map.retain(|_, key| {
                                let alive = match key {
                                    MediaKey::Disk(p) => p.is_file(),
                                    MediaKey::Ephemeral(_) => true,
                                };
                                if !alive {
                                    dead_keys.push(key.clone());
                                }
                                alive
                            });
                        }
                    }
                    for dk in dead_keys {
                        media_ref.invalidate_key(dk);
                    }
                    PluginOutcome::none().with_settings_status(SettingsStatus::Success(
                        "Pruned unarchived RollingCache entries within configured limits."
                            .to_string(),
                    ))
                }
                Err(e) => PluginOutcome::none().with_settings_status(SettingsStatus::Error(
                    format!("Failed to prune RollingCache: {e}"),
                )),
            },
            XMessage::ConversationPersisted {
                tab_id,
                status_id,
                merged_thread,
                cached_thumbs,
                cached_origs,
                pinned_post_ids,
                is_archived,
                is_full_media_archived,
                stats_gen,
                stats,
            } => {
                self.store_coord
                    .accept_stats(stats_gen, stats, &mut self.cached_store_stats);
                let still_matching = matches!(
                    state.route(tab_id),
                    Some(XRoute::ConversationThread { status_id: cur, .. }) if *cur == status_id
                );
                let mut follow_up_task: Option<PluginTask<XMessage>> = None;
                let eff_archive = self.effective_archive_settings();
                let media_ref = state.media.shallow_static_clone();
                if still_matching && let Some(tab) = state.tab_mut(tab_id) {
                    if !tab.archive_state.explicitly_unarchived && is_archived {
                        tab.archive_state.is_archived = true;
                        tab.archive_state.is_full_media_archived |= is_full_media_archived;
                    }
                    tab.media_thumbs.extend(cached_thumbs);
                    tab.media_origs.extend(cached_origs);
                    tab.pinned_post_ids.extend(pinned_post_ids);
                    if merged_thread.focal_post.is_some() || !merged_thread.replies.is_empty() {
                        tab.set_thread(Some(*merged_thread));
                        nested_replies::sync_threaded_auto_nested_replies(
                            tab,
                            self.settings.hide_posts_before_op,
                        );
                    }
                    if !tab.archive_state.explicitly_unarchived
                        && tab.archive_state.is_archived
                        && let Some(ref thread) = tab.thread
                    {
                        for p in thread
                            .ancestors
                            .iter()
                            .chain(thread.focal_post.iter())
                            .chain(thread.replies.iter().map(|(r, _)| r))
                        {
                            tab.pinned_post_ids.insert(p.status_id);
                        }
                    }
                    let wants_full_media = !tab.archive_state.explicitly_unarchived
                        && tab.archive_state.is_archived
                        && (tab.archive_state.is_full_media_archived
                            || (eff_archive.retention_policy.archives_all_visited()
                                && eff_archive.archive_full_media_by_default));
                    if wants_full_media
                        && tab.has_missing_full_media()
                        && !tab.archive_state.full_media_downloading
                        && let Some(thread_clone) = tab.thread.clone()
                    {
                        let existing_thumbs: HashMap<String, MediaKey> = tab
                            .media_thumbs
                            .iter()
                            .filter(|(_, k)| media_ref.is_key_resident(k))
                            .map(|(id, k)| (id.clone(), k.clone()))
                            .collect();
                        let existing_origs: HashMap<String, MediaKey> = tab
                            .media_origs
                            .iter()
                            .filter(|(_, k)| media_ref.is_key_resident(k))
                            .map(|(id, k)| (id.clone(), k.clone()))
                            .collect();
                        tab.archive_state.full_media_downloading = true;
                        let (orig_count, task) = self
                            .spawn_pin_archive_media_downloads_with_priority(
                                tab_id,
                                &thread_clone,
                                &existing_thumbs,
                                &existing_origs,
                                RequestPriority::Background,
                            );
                        if orig_count == 0 {
                            tab.archive_state
                                .finish_full_media_download(!tab.has_missing_full_media());
                        } else {
                            tab.pending_full_media_downloads =
                                tab.pending_full_media_downloads.saturating_add(orig_count);
                        }
                        follow_up_task = Some(task);
                    } else if tab.archive_state.full_media_downloading
                        && !tab.has_missing_full_media()
                    {
                        tab.pending_full_media_downloads = 0;
                        tab.archive_state.finish_full_media_download(true);
                    }
                }
                if let Some(task) = follow_up_task {
                    PluginOutcome::from_task(task)
                } else {
                    PluginOutcome::none()
                }
            }
            XMessage::PinnedThreadMarkedDeleted {
                tab_id,
                status_id,
                preserved,
                stats_gen,
                stats,
            } => {
                self.store_coord
                    .accept_stats(stats_gen, stats, &mut self.cached_store_stats);
                let still_matching = matches!(
                    state.route(tab_id),
                    Some(XRoute::ConversationThread { status_id: cur, .. }) if *cur == status_id
                );
                if still_matching
                    && let Some(preserved) = *preserved
                    && let Some(tab) = state.tab_mut(tab_id)
                {
                    tab.loading = false;
                    tab.error_message = None;
                    tab.auth_recovery = None;
                    tab.archive_state.is_archived = true;
                    tab.archive_state.is_full_media_archived = preserved.full_media_archived;
                    tab.media_thumbs.extend(preserved.media_thumbs);
                    tab.media_origs.extend(preserved.media_origs);
                    tab.set_thread(Some(preserved.thread));
                    nested_replies::sync_threaded_auto_nested_replies(
                        tab,
                        self.settings.hide_posts_before_op,
                    );
                }
                PluginOutcome::none()
            }
            XMessage::TimelinePersisted {
                tab_id,
                expected_route,
                append_cursor,
                hydrated_page,
                cached_thumbs,
                cached_origs,
                pinned_post_ids,
                stats_gen,
                stats,
            } => {
                self.store_coord
                    .accept_stats(stats_gen, stats, &mut self.cached_store_stats);
                if state.route(tab_id) == Some(&expected_route)
                    && let Some(tab) = state.tab_mut(tab_id)
                {
                    tab.media_thumbs.extend(cached_thumbs);
                    tab.media_origs.extend(cached_origs);
                    tab.pinned_post_ids.extend(pinned_post_ids);
                    if !hydrated_page.posts.is_empty() {
                        if !append_cursor {
                            tab.set_timeline(Some(TimelineData::from_page(*hydrated_page)));
                        } else if let Some(tl) = tab.timeline_mut() {
                            let by_id: HashMap<u64, crate::XPost> = hydrated_page
                                .posts
                                .into_iter()
                                .map(|p| (p.status_id, p))
                                .collect();
                            for post in &mut tl.posts {
                                if let Some(hydrated) = by_id.get(&post.status_id) {
                                    *post = hydrated.clone();
                                }
                            }
                        }
                    }
                }
                PluginOutcome::none()
            }
            XMessage::FullMediaItemFailed { tab_id } => {
                if let Some(tab) = state.tab_mut(tab_id)
                    && tab.archive_state.full_media_downloading
                {
                    tab.pending_full_media_downloads =
                        tab.pending_full_media_downloads.saturating_sub(1);
                    if tab.pending_full_media_downloads == 0 {
                        tab.archive_state
                            .finish_full_media_download(!tab.has_missing_full_media());
                    }
                }
                PluginOutcome::none()
            }
            XMessage::SetPinnedArchiveDirDraft(raw) => {
                self.pinned_archive_dir_draft = raw;
                PluginOutcome::none()
            }
            XMessage::SavePinnedArchiveDir => {
                let trimmed = self.pinned_archive_dir_draft.trim();
                let default_dir = self.default_pinned_archive_dir();
                if trimmed.is_empty() || std::path::Path::new(trimmed) == default_dir {
                    self.settings.pinned_archive_dir = None;
                } else {
                    self.settings.pinned_archive_dir = Some(PathBuf::from(trimmed));
                }
                self.pinned_archive_dir_draft = self
                    .effective_pinned_archive_dir()
                    .to_string_lossy()
                    .into_owned();
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(format!(
                        "Saved Pinned Archive directory: {}",
                        self.pinned_archive_dir_draft
                    )))
            }
            XMessage::BrowsePinnedArchiveDir => {
                let start = self.effective_pinned_archive_dir();
                PluginOutcome::none().with_file_dialog(FileDialogRequest::pick_directory(
                    "Select Pinned Archive Directory",
                    (!start.as_os_str().is_empty()).then_some(start),
                    XMessage::PinnedArchiveDirPicked,
                ))
            }
            XMessage::PinnedArchiveDirPicked(picked) => {
                let Some(path) = picked else {
                    return PluginOutcome::none();
                };
                let default_dir = self.default_pinned_archive_dir();
                if path == default_dir {
                    self.settings.pinned_archive_dir = None;
                } else {
                    self.settings.pinned_archive_dir = Some(path);
                }
                self.pinned_archive_dir_draft = self
                    .effective_pinned_archive_dir()
                    .to_string_lossy()
                    .into_owned();
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(format!(
                        "Updated Pinned Archive directory: {}",
                        self.pinned_archive_dir_draft
                    )))
            }
            XMessage::OpenPinnedArchiveFolder => {
                let dir = self.effective_pinned_archive_dir();
                self.open_folder_sandbox_safe(dir)
            }
            XMessage::ResetPinnedArchiveDir => {
                self.settings.pinned_archive_dir = None;
                self.pinned_archive_dir_draft = self
                    .effective_pinned_archive_dir()
                    .to_string_lossy()
                    .into_owned();
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(
                        "Reset Pinned Archive directory to default.".to_string(),
                    ))
            }
            XMessage::SetRollingCacheDirDraft(raw) => {
                self.rolling_cache_dir_draft = raw;
                PluginOutcome::none()
            }
            XMessage::SaveRollingCacheDir => {
                let trimmed = self.rolling_cache_dir_draft.trim();
                let default_dir = self.default_rolling_cache_dir();
                if trimmed.is_empty() || std::path::Path::new(trimmed) == default_dir {
                    self.settings.rolling_cache_dir = None;
                } else {
                    self.settings.rolling_cache_dir = Some(PathBuf::from(trimmed));
                }
                self.rolling_cache_dir_draft = self
                    .effective_rolling_cache_dir()
                    .to_string_lossy()
                    .into_owned();
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(format!(
                        "Saved Rolling Cache directory: {}",
                        self.rolling_cache_dir_draft
                    )))
            }
            XMessage::BrowseRollingCacheDir => {
                let start = self.effective_rolling_cache_dir();
                PluginOutcome::none().with_file_dialog(FileDialogRequest::pick_directory(
                    "Select Rolling Cache Directory",
                    (!start.as_os_str().is_empty()).then_some(start),
                    XMessage::RollingCacheDirPicked,
                ))
            }
            XMessage::RollingCacheDirPicked(picked) => {
                let Some(path) = picked else {
                    return PluginOutcome::none();
                };
                let default_dir = self.default_rolling_cache_dir();
                if path == default_dir {
                    self.settings.rolling_cache_dir = None;
                } else {
                    self.settings.rolling_cache_dir = Some(path);
                }
                self.rolling_cache_dir_draft = self
                    .effective_rolling_cache_dir()
                    .to_string_lossy()
                    .into_owned();
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(format!(
                        "Updated Rolling Cache directory: {}",
                        self.rolling_cache_dir_draft
                    )))
            }
            XMessage::OpenRollingCacheFolder => {
                let dir = self.effective_rolling_cache_dir();
                self.open_folder_sandbox_safe(dir)
            }
            XMessage::ResetRollingCacheDir => {
                self.settings.rolling_cache_dir = None;
                self.rolling_cache_dir_draft = self
                    .effective_rolling_cache_dir()
                    .to_string_lossy()
                    .into_owned();
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(
                        "Reset Rolling Cache directory to default.".to_string(),
                    ))
            }
            XMessage::SetThreadFolderTemplateDraft(raw) => {
                self.archive_naming_draft.thread_folder_template = raw;
                PluginOutcome::none()
            }
            XMessage::SetMediaFilenameTemplateDraft(raw) => {
                self.archive_naming_draft.media_filename_template = raw;
                PluginOutcome::none()
            }
            XMessage::SaveArchiveNamingTemplates => {
                let normalized = self.archive_naming_draft.clone().normalized();
                self.settings.archive_naming = normalized.clone();
                self.archive_naming_draft = normalized;
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(
                        "Saved X archive naming templates.".to_string(),
                    ))
            }
            XMessage::ResetArchiveNamingTemplates => {
                let defaults = XArchiveNamingConfig::default();
                self.settings.archive_naming = defaults.clone();
                self.archive_naming_draft = defaults;
                self.rebuild_store();
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
                    .with_save_settings()
                    .with_settings_status(SettingsStatus::Success(
                        "Reset X archive naming templates to defaults.".to_string(),
                    ))
            }
            XMessage::SetFilterDraftKind(kind) => {
                self.filter_draft_kind = kind;
                self.filter_draft_error = None;
                PluginOutcome::none()
            }
            XMessage::SetFilterDraftAction(action) => {
                self.filter_draft_action = action;
                self.filter_draft_error = None;
                PluginOutcome::none()
            }
            XMessage::SetFilterDraftPattern(pat) => {
                self.filter_draft_pattern = pat;
                self.filter_draft_error = None;
                PluginOutcome::none()
            }
            XMessage::AddDraftFilterRule => {
                let candidate = XFilterRule::new(
                    self.filter_draft_kind,
                    self.filter_draft_pattern.clone(),
                    self.filter_draft_action,
                );
                match candidate.validate() {
                    Ok(()) => {
                        self.filter_draft_pattern.clear();
                        self.filter_draft_error = None;
                        self.settings.filter_rules.push(candidate);
                        self.sync_filter_rules_text();
                        let tids = state.tabs.live_ids();
                        for tid in tids {
                            if let Some(t) = state.tab_mut(tid) {
                                self.clamp_tab_focus_after_filter_change(t);
                            }
                        }
                        PluginOutcome::none()
                            .with_save_settings()
                            .with_settings_status(SettingsStatus::Success(
                                "Added local XFilterRule.".to_string(),
                            ))
                    }
                    Err(err) => {
                        self.filter_draft_error = Some(err.clone());
                        PluginOutcome::none().with_settings_status(SettingsStatus::Error(err))
                    }
                }
            }
            XMessage::AddFilterRule(rule) => match rule.validate() {
                Ok(()) => {
                    self.settings.filter_rules.push(rule);
                    self.filter_draft_error = None;
                    self.sync_filter_rules_text();
                    let tids = state.tabs.live_ids();
                    for tid in tids {
                        if let Some(t) = state.tab_mut(tid) {
                            self.clamp_tab_focus_after_filter_change(t);
                        }
                    }
                    PluginOutcome::none().with_save_settings()
                }
                Err(err) => {
                    self.filter_draft_error = Some(err.clone());
                    PluginOutcome::none().with_settings_status(SettingsStatus::Error(err))
                }
            },
            XMessage::ToggleFilterRuleEnabled { index, enabled } => {
                if let Some(rule) = self.settings.filter_rules.get_mut(index) {
                    rule.enabled = enabled;
                    if enabled {
                        rule.precompile();
                    }
                    self.sync_filter_rules_text();
                    let tids = state.tabs.live_ids();
                    for tid in tids {
                        if let Some(t) = state.tab_mut(tid) {
                            self.clamp_tab_focus_after_filter_change(t);
                        }
                    }
                    return PluginOutcome::none().with_save_settings();
                }
                PluginOutcome::none()
            }
            XMessage::RemoveFilterRule(index) => {
                if index < self.settings.filter_rules.len() {
                    self.settings.filter_rules.remove(index);
                    self.sync_filter_rules_text();
                    let tids = state.tabs.live_ids();
                    for tid in tids {
                        if let Some(t) = state.tab_mut(tid) {
                            self.clamp_tab_focus_after_filter_change(t);
                        }
                    }
                    return PluginOutcome::none().with_save_settings();
                }
                PluginOutcome::none()
            }
            XMessage::ClearFilterRules => {
                self.settings.filter_rules.clear();
                self.filter_draft_error = None;
                self.sync_filter_rules_text();
                let tids = state.tabs.live_ids();
                for tid in tids {
                    if let Some(t) = state.tab_mut(tid) {
                        self.clamp_tab_focus_after_filter_change(t);
                    }
                }
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetFilterRulesText(raw) => {
                self.filter_rules_text_draft = raw.clone();
                match parse_x_filter_rules_text(&raw) {
                    Ok(rules) => {
                        self.filter_rules_text_error = None;
                        self.settings.filter_rules = rules;
                        let tids = state.tabs.live_ids();
                        for tid in tids {
                            if let Some(t) = state.tab_mut(tid) {
                                self.clamp_tab_focus_after_filter_change(t);
                            }
                        }
                        PluginOutcome::none().with_save_settings()
                    }
                    Err(err) => {
                        self.filter_rules_text_error = Some(err.clone());
                        PluginOutcome::none().with_settings_status(SettingsStatus::Error(err))
                    }
                }
            }
            XMessage::ToggleHideReposts(tab_id) => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.set_hide_reposts(!tab.hide_reposts());
                    self.clamp_tab_focus_after_filter_change(tab);
                }
                PluginOutcome::none()
            }
            XMessage::ToggleMediaOnly(tab_id) => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.set_media_only(!tab.media_only());
                    self.clamp_tab_focus_after_filter_change(tab);
                }
                PluginOutcome::none()
            }
            XMessage::ToggleFilterStubExpanded { tab_id, status_id } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    let _ = tab.stream.toggle_filter_stub_expanded(status_id);
                }
                PluginOutcome::none()
            }
            XMessage::ToggleAutoRefresh(tab_id) => {
                let is_priv = state.is_tab_private(tab_id);
                let tab = state.tab_or_default(tab_id, is_priv);
                tab.auto_refresh = !tab.auto_refresh;
                PluginOutcome::none()
            }
            XMessage::AutoRefreshTick => {
                if self.client.tripped_recovery_kind().is_some() {
                    return PluginOutcome::none();
                }
                let mut tasks = Vec::new();
                let live_ids = state.tabs.live_ids();
                let mut polled_ids = HashSet::new();
                for &tid in &live_ids {
                    let Some((auto_on, is_loading, is_merged, descs)) = state.tab(tid).map(|t| {
                        (
                            t.auto_refresh,
                            t.loading,
                            t.is_merged_container,
                            t.container_descendants.clone(),
                        )
                    }) else {
                        continue;
                    };
                    if !auto_on || is_loading {
                        continue;
                    }
                    if is_merged {
                        for (child_id, child_route) in descs {
                            if !polled_ids.insert(child_id) {
                                continue;
                            }
                            let child_priv = state.is_tab_private(child_id);
                            if self.should_skip_background_poll_for_route(&child_route, child_priv)
                            {
                                continue;
                            }
                            if state.tab(child_id).is_some_and(|ct| ct.loading) {
                                continue;
                            }
                            let child_tab = state.tab_or_default(child_id, child_priv);
                            tasks.push(self.spawn_route_load_with_priority(
                                child_id,
                                &child_route,
                                RequestPriority::Background,
                                child_priv,
                                true,
                                child_tab,
                            ));
                        }
                    } else if polled_ids.insert(tid)
                        && let Some(route) = state.route(tid).cloned()
                    {
                        let is_priv = state.is_tab_private(tid);
                        if self.should_skip_background_poll_for_route(&route, is_priv) {
                            continue;
                        }
                        let tab = state.tab_or_default(tid, is_priv);
                        tasks.push(self.spawn_route_load_with_priority(
                            tid,
                            &route,
                            RequestPriority::Background,
                            is_priv,
                            true,
                            tab,
                        ));
                    }
                }
                if !tasks.is_empty() {
                    let merged_containers: Vec<(TabId, Vec<(TabId, XRoute)>)> = live_ids
                        .iter()
                        .filter_map(|&cid| {
                            state
                                .tab(cid)
                                .filter(|t| t.is_merged_container)
                                .map(|t| (cid, t.container_descendants.clone()))
                        })
                        .collect();
                    for (cid, descs) in merged_containers {
                        self.rebuild_merged_container_tab(cid, &descs, &mut state);
                    }
                }
                PluginOutcome::from_task(PluginTask::batch(tasks))
            }
            XMessage::StepAutoRefreshIntervalSecs(delta) => {
                let cur = i64::from(self.settings.auto_refresh_interval_secs);
                self.settings.auto_refresh_interval_secs =
                    (cur + i64::from(delta)).clamp(15, 3600) as u32;
                self.auto_refresh_interval_secs_draft =
                    self.settings.auto_refresh_interval_secs.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetAutoRefreshIntervalSecsInput(raw) => {
                let mut saved = false;
                if let Ok(parsed) = raw.trim().parse::<u32>()
                    && (15..=3600).contains(&parsed)
                {
                    self.settings.auto_refresh_interval_secs = parsed;
                    saved = true;
                }
                self.auto_refresh_interval_secs_draft = raw;
                if saved {
                    PluginOutcome::none().with_save_settings()
                } else {
                    PluginOutcome::none()
                }
            }
            XMessage::CommitAutoRefreshIntervalSecsInput => {
                if let Ok(parsed) = self.auto_refresh_interval_secs_draft.trim().parse::<i64>() {
                    let clamped = parsed.clamp(15, 3600) as u32;
                    self.settings.auto_refresh_interval_secs = clamped;
                    self.auto_refresh_interval_secs_draft = clamped.to_string();
                    PluginOutcome::none().with_save_settings()
                } else {
                    self.auto_refresh_interval_secs_draft =
                        self.settings.auto_refresh_interval_secs.to_string();
                    PluginOutcome::none()
                }
            }
            XMessage::ResetAutoRefreshIntervalSecs => {
                self.settings.auto_refresh_interval_secs = DEFAULT_AUTO_REFRESH_INTERVAL_SECS;
                self.auto_refresh_interval_secs_draft =
                    DEFAULT_AUTO_REFRESH_INTERVAL_SECS.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::StepAutoRefreshStalePagesMins(delta) => {
                let cur = i64::from(self.settings.auto_refresh_stale_pages_mins);
                self.settings.auto_refresh_stale_pages_mins =
                    (cur + i64::from(delta)).clamp(0, i64::from(MAX_AUTO_REFRESH_STALE_PAGES_MINS))
                        as u32;
                self.auto_refresh_stale_pages_mins_draft =
                    self.settings.auto_refresh_stale_pages_mins.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetAutoRefreshStalePagesMinsInput(raw) => {
                let mut saved = false;
                if let Ok(parsed) = raw.trim().parse::<u32>()
                    && parsed <= MAX_AUTO_REFRESH_STALE_PAGES_MINS
                {
                    self.settings.auto_refresh_stale_pages_mins = parsed;
                    saved = true;
                }
                self.auto_refresh_stale_pages_mins_draft = raw;
                if saved {
                    PluginOutcome::none().with_save_settings()
                } else {
                    PluginOutcome::none()
                }
            }
            XMessage::CommitAutoRefreshStalePagesMinsInput => {
                if let Ok(parsed) = self
                    .auto_refresh_stale_pages_mins_draft
                    .trim()
                    .parse::<i64>()
                {
                    let clamped =
                        parsed.clamp(0, i64::from(MAX_AUTO_REFRESH_STALE_PAGES_MINS)) as u32;
                    self.settings.auto_refresh_stale_pages_mins = clamped;
                    self.auto_refresh_stale_pages_mins_draft = clamped.to_string();
                    PluginOutcome::none().with_save_settings()
                } else {
                    self.auto_refresh_stale_pages_mins_draft =
                        self.settings.auto_refresh_stale_pages_mins.to_string();
                    PluginOutcome::none()
                }
            }
            XMessage::ResetAutoRefreshStalePagesMins => {
                self.settings.auto_refresh_stale_pages_mins =
                    DEFAULT_AUTO_REFRESH_STALE_PAGES_MINS;
                self.auto_refresh_stale_pages_mins_draft =
                    DEFAULT_AUTO_REFRESH_STALE_PAGES_MINS.to_string();
                PluginOutcome::none().with_save_settings()
            }
            XMessage::SetExternalPlaybackMode(mode) => {
                self.settings.external_playback_mode = mode;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::TogglePreferStatusUrlForPlayer(enabled) => {
                self.settings.prefer_status_url_for_player = enabled;
                PluginOutcome::none().with_save_settings()
            }
            XMessage::OpenMediaPlaybackSettings => PluginOutcome::none().with_open_settings("media"),
            XMessage::ToggleHidePostsBeforeOp(enabled) => {
                self.settings.hide_posts_before_op = enabled;
                let hide = self.settings.hide_posts_before_op;
                let tids = state.tabs.live_ids();
                for tid in tids {
                    if let Some(t) = state.tab_mut(tid) {
                        nested_replies::sync_threaded_auto_nested_replies(t, hide);
                        self.clamp_tab_focus_after_filter_change(t);
                    }
                }
                PluginOutcome::none().with_save_settings()
            }
            XMessage::LoadMoreFocal(tab_id) => {
                let thread_cursor = state.tab(tab_id).and_then(|t| {
                    let th = t.thread.as_ref()?;
                    if let Some(ref bc) = th.bottom_cursor
                        && !bc.trim().is_empty()
                    {
                        return Some(Ok(bc.clone()));
                    }
                    if let Some(c) = th
                        .reply_cursors
                        .iter()
                        .find(|c| c.parent_status_id == Some(th.focal_status_id))
                        .or_else(|| th.reply_cursors.first())
                    {
                        return Some(Ok(c.cursor.clone()));
                    }
                    Some(Err(th.focal_status_id))
                });
                match thread_cursor {
                    Some(Ok(cursor)) => {
                        return self.update(
                            ctx,
                            state,
                            XMessage::ExpandReplyCursor { tab_id, cursor },
                        );
                    }
                    Some(Err(_focal_sid)) => {
                        return self.update(ctx, state, XMessage::RefreshTab(tab_id));
                    }
                    None => {}
                }
                if state
                    .tab(tab_id)
                    .and_then(|t| t.timeline.as_ref())
                    .and_then(|tl| tl.bottom_cursor.as_ref())
                    .is_some_and(|c| !c.trim().is_empty())
                {
                    return self.update(ctx, state, XMessage::LoadNextTimelinePage(tab_id));
                }
                PluginOutcome::none()
            }
            XMessage::LoadMoreForPost {
                tab_id,
                status_id,
                parent_path,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let matching_cursor = state.tab(tab_id).and_then(|t| {
                    let th = t.thread.as_ref()?;
                    if let Some(c) = th
                        .reply_cursors
                        .iter()
                        .find(|c| c.parent_status_id == Some(status_id))
                    {
                        return Some(c.cursor.clone());
                    }
                    if th.focal_status_id == status_id
                        && let Some(ref bc) = th.bottom_cursor
                        && !bc.trim().is_empty()
                    {
                        return Some(bc.clone());
                    }
                    None
                });
                if let Some(cursor) = matching_cursor {
                    return self.update(
                        ctx,
                        state,
                        XMessage::ExpandReplyCursor { tab_id, cursor },
                    );
                }
                let eff_path = parent_path.unwrap_or_else(|| XNestedPath::root(status_id));
                PluginOutcome::from_task(self.spawn_inline_thread_fetch(
                    tab_id,
                    Some(eff_path),
                    status_id,
                    true,
                    is_priv,
                    &mut state,
                ))
            }
            XMessage::OpenPostInPlayer { tab_id, status_id } => {
                let target_opt = state.tab(tab_id).and_then(|tab| {
                    let post = tab.find_post(status_id)?.clone();
                    let tile = if post.media.is_empty() {
                        None
                    } else {
                        match tab.stream.sub_focus {
                            Some(XSubKey::NestedPost { path, media_tile })
                                if path.leaf_id() == status_id =>
                            {
                                Some(usize::from(tab.active_tile_for_nested_path(
                                    path,
                                    media_tile,
                                    post.media.len(),
                                )))
                            }
                            _ => Some(usize::from(
                                tab.active_tile_for_root_post(status_id, post.media.len()),
                            )),
                        }
                    };
                    Some((post, tile))
                });
                if let Some((post, tile)) = target_opt {
                    return self.initiate_post_or_media_playback(tab_id, post, tile, &mut state);
                }
                PluginOutcome::none()
            }
            XMessage::ExternalPlayerMediaReady {
                tab_id,
                status_id,
                media_id,
                is_private,
                disk_path,
                bytes,
                extension,
                fallback_url,
            } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.downloading_player_posts.remove(&status_id);
                }
                let player = self.build_media_player();
                if let Some(p) = disk_path {
                    let target = p.to_string_lossy().into_owned();
                    let key = MediaKey::disk(p);
                    if let Some(tab) = state.tab_mut(tab_id) {
                        tab.media_origs.insert(media_id, key);
                    }
                    self.last_external_media_played = Some(target.clone());
                    let _ = player.play(&target, self.is_sandboxed);
                    return PluginOutcome::none();
                }
                if let Some(raw_bytes) = bytes {
                    if is_private {
                        let eph =
                            MediaKey::ephemeral(format!("x_{tab_id}_orig_{media_id}"));
                        state.media.store_private_bytes(&eph, raw_bytes.clone());
                        if let Some(tab) = state.tab_mut(tab_id) {
                            tab.media_origs.insert(media_id, eph);
                        }
                    }
                    if let Ok(staged) = open_ephemeral_media_player_with(
                        &player,
                        &raw_bytes,
                        Some(&extension),
                        self.is_sandboxed,
                    ) {
                        self.last_external_media_played =
                            Some(staged.to_string_lossy().into_owned());
                        return PluginOutcome::none();
                    }
                }
                self.last_external_media_played = Some(fallback_url.clone());
                let _ = player.play_url(&fallback_url, self.is_sandboxed);
                PluginOutcome::none()
            }
            XMessage::OpenPostInBrowser { tab_id, status_id } => {
                let url = state
                    .tab(tab_id)
                    .and_then(|t| t.find_post(status_id))
                    .map(|p| {
                        if !p.author.handle.is_empty() && p.author.handle != "unknown" {
                            self.endpoints.user_status_url(&p.author.handle, p.status_id)
                        } else {
                            self.endpoints.status_url(p.status_id)
                        }
                    })
                    .unwrap_or_else(|| self.endpoints.status_url(status_id));
                PluginOutcome::none().with_cross_url(
                    Some(tab_id),
                    url,
                    CrossUrlMode::ForceExternal,
                )
            }
            XMessage::ToggleNestedTarget {
                tab_id,
                parent_path,
                target_status_id,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let mut need_fetch = false;
                if let Some(tab) = state.tab_mut(tab_id) {
                    let expanded = nested_replies::toggle_single_nested_target(
                        tab,
                        parent_path,
                        target_status_id,
                    );
                    if expanded && tab.find_post(target_status_id).is_none() {
                        need_fetch = true;
                    }
                }
                if need_fetch {
                    return PluginOutcome::from_task(self.spawn_inline_thread_fetch(
                        tab_id,
                        None,
                        target_status_id,
                        false,
                        is_priv,
                        &mut state,
                    ));
                }
                PluginOutcome::none()
            }
            XMessage::ExpandAllRepliesInline {
                tab_id,
                parent_path,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let fetch_sid = state.tab_mut(tab_id).and_then(|tab| {
                    let (_expanded_any, missing) =
                        nested_replies::toggle_all_nested_under_path(tab, parent_path);
                    missing
                });
                if let Some(sid) = fetch_sid {
                    return PluginOutcome::from_task(self.spawn_inline_thread_fetch(
                        tab_id,
                        Some(parent_path),
                        sid,
                        sid == parent_path.leaf_id(),
                        is_priv,
                        &mut state,
                    ));
                }
                PluginOutcome::none()
            }
            XMessage::UnnestPath { tab_id, path } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    let _ = nested_replies::unnest_at_path_and_advance_focus(tab, path);
                }
                PluginOutcome::none()
            }
            XMessage::InlineThreadFetched {
                tab_id,
                trigger_path,
                focal_status_id,
                auto_expand_replies,
                result,
            } => {
                let is_priv = state.is_tab_private(tab_id);
                let mut thumb_task = PluginTask::none();
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.loading_inline_threads.remove(&focal_status_id);
                    if let Ok(outcome_box) = result {
                        let fetched = outcome_box.thread;
                        let mut new_posts = Vec::new();
                        for anc in &fetched.ancestors {
                            if anc.status_id != 0 && !anc.is_tombstone {
                                tab.insert_inline_resolved_post(anc.status_id, anc.clone());
                                new_posts.push(anc.clone());
                            }
                        }
                        if let Some(ref fp) = fetched.focal_post
                            && fp.status_id != 0
                            && !fp.is_tombstone
                        {
                            tab.insert_inline_resolved_post(fp.status_id, fp.clone());
                            new_posts.push(fp.clone());
                        }
                        for (rp, _) in &fetched.replies {
                            if rp.status_id != 0 && !rp.is_tombstone {
                                tab.insert_inline_resolved_post(rp.status_id, rp.clone());
                                new_posts.push(rp.clone());
                            }
                        }
                        if auto_expand_replies
                            && let Some(p_path) = trigger_path
                        {
                            let proj = tab.projection(&self.settings);
                            if let Some(post) = tab.find_post(p_path.leaf_id()).cloned() {
                                let targets = nested_replies::direct_nestable_targets_for_post(
                                    &post,
                                    &p_path,
                                    &proj.backlinks,
                                );
                                let _ = tab
                                    .stream
                                    .reply_tree
                                    .expand_targets(p_path.as_slice().to_vec(), targets);
                            }
                        }
                        let existing_thumbs = tab.media_thumbs.clone();
                        thumb_task = self.spawn_thumbnail_downloads_for_posts(
                            tab_id,
                            &new_posts,
                            &existing_thumbs,
                            is_priv,
                        );
                    }
                }
                PluginOutcome::from_task(thumb_task)
            }
            XMessage::ActivateNestedMediaTile {
                tab_id,
                path,
                tile_idx,
            } => self.handle_nested_media_tile_activation(tab_id, path, tile_idx, &mut state),
            XMessage::ToggleNestedMediaZoom {
                tab_id,
                path,
                tile_idx,
            } => self.handle_nested_media_zoom_toggle(tab_id, path, tile_idx, &mut state),
            XMessage::RevealNestedSensitiveTile {
                tab_id,
                path,
                tile_idx,
            } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.stream.reveal_sensitive_media(
                        path.root_id(),
                        Some(XSubKey::NestedPost {
                            path,
                            media_tile: Some(tile_idx),
                        }),
                    );
                }
                PluginOutcome::none()
            }
            XMessage::TogglePostSelection { tab_id, status_id } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    let _ = tab.stream.toggle_card_selected(status_id);
                    self.clamp_tab_focus_after_filter_change(tab);
                }
                PluginOutcome::none()
            }
            XMessage::ClearPostSelection(tab_id) => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    let _ = tab.stream.clear_selection();
                    self.clamp_tab_focus_after_filter_change(tab);
                }
                PluginOutcome::none()
            }
            XMessage::ToggleSelectedOnly(tab_id) => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    let _ = tab.stream.toggle_selected_only();
                    self.clamp_tab_focus_after_filter_change(tab);
                }
                PluginOutcome::none()
            }
            XMessage::SavePostMedia {
                tab_id,
                status_id,
                attachment_idx,
                save_as,
            } => {
                let is_private = ctx.is_private || state.is_tab_private(tab_id);
                let Some(post) = state.tab(tab_id).and_then(|t| t.find_post(status_id).cloned())
                else {
                    return PluginOutcome::none();
                };
                let eff_idx = if attachment_idx < post.media.len() {
                    attachment_idx
                } else {
                    0
                };
                let Some(att) = post.media.get(eff_idx).cloned() else {
                    return PluginOutcome::none();
                };

                let orig_key_opt = state
                    .tab(tab_id)
                    .and_then(|t| t.media_origs.get(&att.media_id))
                    .cloned();
                let disk_candidates: Vec<PathBuf> = Vec::new();
                let local_disk_path = (!is_private)
                    .then(|| {
                        orig_key_opt
                            .as_ref()
                            .and_then(|k| k.as_disk_path())
                            .map(std::path::Path::to_path_buf)
                    })
                    .flatten();
                let ext_override = orig_key_opt
                    .as_ref()
                    .and_then(|k| state.media.get_private_bytes(k))
                    .and_then(|b| {
                        crate::model::store::verify_image_bytes(&b)
                            .or_else(|| crate::model::store::verify_mp4_bytes(&b).then_some("mp4"))
                    });
                let suggested_filename = media_tasks::suggested_saved_media_filename(
                    &post,
                    eff_idx,
                    &att,
                    local_disk_path.as_deref(),
                    ext_override,
                );

                let store_opt = (!is_private).then(|| self.store().cloned()).flatten();
                let has_remote = store_opt.is_some()
                    || (matches!(att.kind, XMediaKind::Video | XMediaKind::Gif)
                        && (att.video_mp4_url.is_some() || !att.full_urls.is_empty()))
                    || !att.full_urls.is_empty()
                    || !att.thumb_url.is_empty();
                let remote_fetcher = has_remote.then(|| {
                    let client = self.client.clone();
                    let att_for_fetch = att.clone();
                    let post_status_id = post.status_id;
                    MediaBytesFetcher::new(move || {
                        let client = client.clone();
                        let att = att_for_fetch.clone();
                        let store_for_task = store_opt.clone();
                        async move {
                            // Check XStore SQLite/disk tiers off the GUI thread first.
                            if let Some(store) = store_for_task {
                                let mid = att.media_id.clone();
                                let disk_hit = match tokio::runtime::Handle::try_current() {
                                    Ok(h) => h
                                        .spawn_blocking(move || {
                                            store
                                                .find_orig_media_path(&mid)
                                                .and_then(|p| std::fs::read(p).ok())
                                                .filter(|b| !b.is_empty())
                                        })
                                        .await
                                        .ok()
                                        .flatten(),
                                    Err(_) => store
                                        .find_orig_media_path(&mid)
                                        .and_then(|p| std::fs::read(p).ok())
                                        .filter(|b| !b.is_empty()),
                                };
                                if let Some(bytes) = disk_hit {
                                    return Ok(bytes);
                                }
                            }
                            let fetched = if matches!(att.kind, XMediaKind::Video | XMediaKind::Gif)
                            {
                                if let Some(ref mp4_url) = att.video_mp4_url {
                                    fetch_verified_mp4_bytes(
                                        &client,
                                        mp4_url,
                                        RequestPriority::Interactive,
                                    )
                                    .await
                                    .map(|(b, _)| b)
                                } else if !att.full_urls.is_empty() {
                                    fetch_verified_image_bytes(
                                        &client,
                                        &att.full_urls,
                                        RequestPriority::Interactive,
                                    )
                                    .await
                                    .map(|(b, _)| b)
                                } else {
                                    None
                                }
                            } else if !att.full_urls.is_empty() {
                                fetch_verified_image_bytes(
                                    &client,
                                    &att.full_urls,
                                    RequestPriority::Interactive,
                                )
                                .await
                                .map(|(b, _)| b)
                            } else if !att.thumb_url.is_empty() {
                                fetch_verified_image_bytes(
                                    &client,
                                    std::slice::from_ref(&att.thumb_url),
                                    RequestPriority::Interactive,
                                )
                                .await
                                .map(|(b, _)| b)
                            } else {
                                None
                            };
                            fetched.ok_or_else(|| {
                                format!(
                                    "Failed to load media attachment {eff_idx} for post {post_status_id}"
                                )
                            })
                        }
                    })
                });

                PluginOutcome::none().with_saved_media_export(SavedMediaExportRequest {
                    tab_id: Some(tab_id),
                    cached_key: orig_key_opt,
                    fallback_key: None,
                    disk_candidates,
                    remote_fetcher,
                    suggested_filename,
                    save_as,
                    from_lightbox: false,
                })
            }
            other => self
                .handle_composer_message(ctx.is_private, &mut state, other)
                .unwrap_or_else(PluginOutcome::none),
        };
        if !self.pending_open_tab_focus.is_empty() {
            self.pending_open_tab_focus
                .retain(|&tid, _| state.route(tid).is_some());
            let settings_snap = self.settings.clone();
            let pending: Vec<(TabId, u64)> = self
                .pending_open_tab_focus
                .iter()
                .map(|(&tid, &key)| (tid, key))
                .collect();
            for (tid, item_key) in pending {
                if let Some(tab) = state.tab_mut(tid)
                    && let Some(intent) =
                        try_focus_x_tab_item(tid, tab, item_key, &settings_snap)
                {
                    self.pending_open_tab_focus.remove(&tid);
                    outcome.scroll_intents.push(intent);
                }
            }
        }
        outcome
    }

    fn on_event(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        event: PluginEvent<Self::Route>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        if self.media_store.is_none() {
            self.media_store = Some(state.media.shallow_static_clone());
        }
        match event {
            PluginEvent::WindowResized {
                content_width,
                content_height,
                ..
            } => {
                if content_width.is_finite()
                    && content_width > 0.0
                    && content_height.is_finite()
                    && content_height > 0.0
                {
                    self.last_content_size = Some((content_width, content_height));
                }
                for (_, tab) in state.tabs.iter_live_mut() {
                    tab.stream.set_viewport_size(content_width, content_height);
                }
                PluginOutcome::none()
            }
            PluginEvent::ProfilePathsChanged(pctx) => {
                self.data_dir = Some(pctx.plugin_data_dir.clone());
                self.default_rolling_cache_dir = Some(pctx.rolling_cache_dir.clone());
                self.saved_media_dir = pctx.saved_media_dir.clone();
                self.default_saved_media_dir = Some(pctx.saved_media_dir.clone());
                self.sync_storage_and_stepper_drafts();
                self.rebuild_store();
                self.cached_store_stats = XStoreStats::default();
                self.is_sandboxed = pctx.is_sandboxed;
                self.external_player_command = pctx.external_player_command.clone();
                self.yt_dlp_command = pctx.yt_dlp_command.clone();
                self.cookie_store =
                    XCookieStore::load_from_path(pctx.plugin_data_dir.join("cookies.json"));
                self.cookie_store
                    .shared()
                    .set_default_user_agent(pctx.default_user_agent.clone());
                self.cookie_store
                    .shared()
                    .set_use_account_cookies_in_private_tabs(
                        pctx.use_account_cookies_in_private_tabs,
                    );
                self.ops_registry
                    .set_cache_path(Some(pctx.plugin_data_dir.join("graphql_ops_cache.json")));
                self.load_normal_draft_from_disk();
                self.rebuild_client();
                self.client.set_sandboxed(pctx.is_sandboxed);
                self.on_proxy_policy_changed(&pctx.proxy_policy);
                PluginOutcome::from_task(self.spawn_store_stats_refresh())
            }
            PluginEvent::SessionTreeLoaded(tabs) => {
                let default_mode = self.settings.default_conversation_mode;
                let mut tasks = Vec::new();
                for (tid, route, _badge, is_priv) in tabs {
                    let tab = state.tab_or_default(tid, is_priv);
                    tab.set_display_mode(default_mode);
                    if tid == ctx.active_tab.unwrap_or(tid) {
                        tasks.push(self.spawn_route_load(tid, &route, is_priv, tab));
                    }
                }
                PluginOutcome::from_task(PluginTask::batch(tasks))
            }
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private,
            } => {
                let default_mode = self.settings.default_conversation_mode;
                let topo_unread = state
                    .topology
                    .tab_badge(tab_id)
                    .is_some_and(|b| b.primary_count > 0 || b.highlight_count > 0);
                let eff_priv = is_private || state.is_tab_private(tab_id);
                let tab = state.tab_or_default(tab_id, is_private);
                if let Some((cw, ch)) = self.last_content_size {
                    tab.stream.set_viewport_size(cw, ch);
                }
                let had_unread = !tab.unread_status_ids.is_empty()
                    || !tab.highlighted_status_ids.is_empty()
                    || topo_unread;
                for p in tab.collect_all_posts() {
                    tab.seen_status_ids.insert(p.status_id);
                }
                tab.unread_status_ids.clear();
                tab.highlighted_status_ids.clear();
                let mut out = PluginOutcome::none();
                if had_unread {
                    out = out.with_badge(tab_id, TabBadge::default());
                }
                let mut need_rehydrate = false;
                if !tab.has_loaded_content() && !tab.loading {
                    tab.set_display_mode(default_mode);
                    let task = self.spawn_route_load(tab_id, &route, is_private, tab);
                    out = out.with_task(task);
                } else if !tab.loading {
                    need_rehydrate = true;
                }
                if need_rehydrate {
                    let task = self.rehydrate_evicted_tab_media(tab_id, eff_priv, &mut state);
                    out = out.with_task(task);
                }
                out
            }
            PluginEvent::TabOpenedBackground {
                tab_id,
                ref route,
                is_private,
            }
            | PluginEvent::TabRestored {
                tab_id,
                ref route,
                is_private,
            } => {
                let eff_priv = is_private || state.is_tab_private(tab_id);
                let default_mode = self.settings.default_conversation_mode;
                let tab = state.tab_or_default(tab_id, eff_priv);
                if !tab.has_loaded_content() && !tab.loading {
                    tab.set_display_mode(default_mode);
                    let task = self.spawn_route_load(tab_id, route, eff_priv, tab);
                    return PluginOutcome::from_task(task);
                }
                PluginOutcome::from_task(
                    self.rehydrate_evicted_tab_media(tab_id, eff_priv, &mut state),
                )
            }
            PluginEvent::AllPrivateClosed => {
                self.cookie_store.shared().clear_private_overlay();
                self.client.clear_guest_token();
                self.composer.private = XComposerLane::default();
                scry_plugin_sdk::purge_ephemeral_player_files();
                PluginOutcome::none()
            }
            PluginEvent::ContainerActivated {
                container_id,
                ref descendants,
                is_private,
            }
            | PluginEvent::ContainerChildrenChanged {
                container_id,
                ref descendants,
                is_private,
            }
            | PluginEvent::ContainerInputsChanged {
                container_id,
                ref descendants,
                is_private,
            } => {
                // `ContainerInputsChanged` fires on every child message (including `DiskMediaPruned`
                // and `MediaFetched`), so only rehydrate evicted media on explicit container
                // activation or structural child changes to avoid ping-pong loops.
                let should_rehydrate = !matches!(event, PluginEvent::ContainerInputsChanged { .. });
                let default_mode = self.settings.default_conversation_mode;
                let mut tasks = Vec::new();
                let mut rehydrate_children = Vec::new();
                for (child_id, child_route) in descendants {
                    let child_priv = is_private || state.is_tab_private(*child_id);
                    let child_tab = state.tab_or_default(*child_id, child_priv);
                    if !child_tab.has_loaded_content() && !child_tab.loading {
                        child_tab.set_display_mode(default_mode);
                        tasks.push(self.spawn_route_load(
                            *child_id,
                            child_route,
                            child_priv,
                            child_tab,
                        ));
                    } else if should_rehydrate && !child_tab.loading {
                        rehydrate_children.push((*child_id, child_priv));
                    }
                }
                for (child_id, child_priv) in rehydrate_children {
                    tasks.push(self.rehydrate_evicted_tab_media(child_id, child_priv, &mut state));
                }
                self.rebuild_merged_container_tab(container_id, descendants, &mut state);
                PluginOutcome::from_task(PluginTask::batch(tasks))
            }
            PluginEvent::HeaderAction(action_id) if action_id == X_COMPOSER_PANEL_KEY => {
                PluginOutcome::none().with_panel_action(PluginPanelAction::Toggle {
                    panel_key: X_COMPOSER_PANEL_KEY.to_string(),
                })
            }
            PluginEvent::FileDropped {
                active_tab, path, ..
            } => {
                let is_priv =
                    ctx.is_private || active_tab.is_some_and(|tid| state.is_tab_private(tid));
                self.attach_path_to_draft(is_priv, path);
                PluginOutcome::none().with_panel_action(PluginPanelAction::Open {
                    panel_key: X_COMPOSER_PANEL_KEY.to_string(),
                    pin_to_tab: None,
                })
            }
            PluginEvent::KeybindAction(action_id) => {
                self.handle_keybind_action(ctx, state, &action_id, None)
            }
            PluginEvent::CountedKeybindAction { action_id, count } => {
                self.handle_keybind_action(ctx, state, &action_id, Some(count))
            }
            PluginEvent::SearchQueryChanged { tab_id, query } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.search_cursor = 0;
                    tab.search_query = query;
                }
                PluginOutcome::none()
            }
            PluginEvent::SearchToggleHighlight { tab_id, enabled } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.search_highlight_enabled = enabled;
                }
                PluginOutcome::none()
            }
            PluginEvent::SearchClosed { tab_id } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.search_cursor = 0;
                    tab.search_highlight_enabled = false;
                }
                PluginOutcome::none()
            }
            PluginEvent::SearchStep {
                tab_id,
                forward,
                query,
            } => {
                if let Some(tab) = state.tab_mut(tab_id) {
                    tab.search_query = query.clone();
                }
                let matches = state
                    .tab(tab_id)
                    .map(|t| self.matching_indices_for_tab(t, &query))
                    .unwrap_or_default();
                let settings_snap = self.settings.clone();
                if let Some(tab) = state.tab_mut(tab_id) {
                    let items = tab.projected_items_with_settings(&settings_snap);
                    tab.stream.clamp_focus_index(items.len());
                    let prev_idx = tab.stream.focused_idx;
                    let prev_sub = tab.stream.sub_focus;
                    let prev_scroll_y = tab.stream.scroll_y;
                    if let Some(target) = tab.stream.step_search_match(&matches, forward) {
                        if (tab.stream.focused_idx != prev_idx || prev_sub.is_some())
                            && let Some(prev_item) = items.get(prev_idx)
                        {
                            tab.stream.jump_list.record_jump(StreamJumpEntry::new(
                                prev_item.stream_key(),
                                prev_sub,
                                prev_scroll_y,
                            ));
                        }
                        tab.search_cursor = matches
                            .iter()
                            .position(|&i| i == tab.stream.focused_idx)
                            .unwrap_or(0);
                        if let Some(intent) = stream_scroll_target_to_intent(
                            tab_id,
                            StreamScrollerKind::Primary,
                            target,
                            |idx| items.get(idx).map(XStreamItem::stream_key),
                            keybinds::x_sub_key_path,
                        ) {
                            return PluginOutcome::none().with_scroll_intent(intent);
                        }
                    }
                }
                PluginOutcome::none()
            }
            PluginEvent::AuthRecoveryResolved(res) => {
                self.client.reset_circuit_breaker();
                if let Some(tid) = res.tab_id {
                    let tab_is_private = state.is_tab_private(tid);
                    if tab_is_private != res.is_private {
                        return PluginOutcome::none();
                    }
                    if res.imported_count > 0 || res.is_manual_retry {
                        let Some(route) = state.route(tid).cloned() else {
                            if let Some(tab) = state.tab_mut(tid) {
                                tab.auth_recovery = None;
                            }
                            return PluginOutcome::none();
                        };
                        let tab = state.tab_or_default(tid, tab_is_private);
                        tab.auth_recovery = None;
                        return PluginOutcome::from_task(self.spawn_route_load_force_remote(
                            tid,
                            &route,
                            tab_is_private,
                            tab,
                        ));
                    }
                    if let Some(tab) = state.tab_mut(tid)
                        && let Some(ref mut rec) = tab.auth_recovery
                    {
                        rec.set_status_feedback(res.status_feedback);
                    }
                    return PluginOutcome::none();
                }

                // Composer panel or global Session & Privacy cookie import
                if res.imported_count > 0 || res.is_manual_retry {
                    let lane = self.composer_lane_mut(res.is_private);
                    lane.auth_recovery = None;
                    lane.status_error = None;
                    if !res.is_private && !res.is_manual_retry {
                        let live_blocked: Vec<(TabId, XRoute)> = state
                            .topology
                            .open_tabs()
                            .iter()
                            .filter_map(|lt| {
                                if lt.is_private {
                                    return None;
                                }
                                let has_rec = state
                                    .tab(lt.tab_id)
                                    .is_some_and(|t| t.auth_recovery.is_some());
                                has_rec.then(|| (lt.tab_id, lt.route.clone()))
                            })
                            .collect();
                        let mut tasks = Vec::new();
                        for (tid, route) in live_blocked {
                            let tab = state.tab_or_default(tid, false);
                            tab.auth_recovery = None;
                            tasks.push(self.spawn_route_load_force_remote(tid, &route, false, tab));
                        }
                        if !tasks.is_empty() {
                            return PluginOutcome::from_task(PluginTask::batch(tasks));
                        }
                    }
                } else if let Some(ref mut rec) =
                    self.composer_lane_mut(res.is_private).auth_recovery
                {
                    rec.set_status_feedback(res.status_feedback);
                }
                PluginOutcome::none()
            }
            _ => PluginOutcome::none(),
        }
    }

    fn on_input(
        &mut self,
        ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
        input: PluginInputEvent,
    ) -> Option<PluginOutcome<Self::Route, Self::Message>> {
        match input {
            PluginInputEvent::CloseOverlay { is_input_focused } => {
                if is_input_focused {
                    return None;
                }
                let tab_id = ctx.active_tab?;
                let settings_snap = self.settings.clone();
                let tab = state.tab_mut(tab_id)?;
                if tab.pending_repost_confirm.take().is_some() {
                    return Some(PluginOutcome::none());
                }
                if tab.pending_delete_confirm.take().is_some() {
                    return Some(PluginOutcome::none());
                }
                if tab.location_picker_open {
                    tab.location_picker_open = false;
                    return Some(PluginOutcome::none());
                }
                if tab.stream.clear_selection() {
                    self.clamp_tab_focus_after_filter_change(tab);
                    return Some(PluginOutcome::none());
                }
                let items = tab.projected_items_with_settings(&settings_snap);
                if let Some(XStreamItem::Post { post, .. }) = items.get(tab.stream.focused_idx) {
                    let count = post.media.len().min(4);
                    let any_exp = (0..count).any(|i| {
                        tab.stream
                            .media_expansion_mode(post.status_id, Some(&XSubKey::MediaTile(i as u8)))
                            .is_expanded()
                    });
                    if any_exp {
                        for i in 0..count {
                            tab.stream.set_media_expansion_mode(
                                clamp_stream_item_key(post.status_id),
                                Some(XSubKey::MediaTile(i as u8)),
                                scry_core::MediaExpansionMode::Thumbnail,
                            );
                        }
                        return Some(PluginOutcome::none());
                    }
                }
                None
            }
            PluginInputEvent::RawKeyPress { .. } => None,
            PluginInputEvent::MouseNav { forward } => {
                let action = if forward {
                    SharedStreamAction::JumpForward.as_action_id()
                } else {
                    SharedStreamAction::JumpBack.as_action_id()
                };
                Some(self.handle_keybind_action(ctx, state, action, None))
            }
        }
    }

    fn search_status(
        &self,
        tab_id: TabId,
        query: &str,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> SearchStatus {
        let Some(tab) = snap.tab(tab_id) else {
            return SearchStatus::default();
        };
        let matches = self.matching_indices_for_tab(tab, query);
        SearchStatus {
            match_count: matches.len(),
            current_match_idx: (!matches.is_empty())
                .then(|| tab.search_cursor.min(matches.len() - 1)),
        }
    }

    fn feed_items(
        &self,
        tab_id: TabId,
        _route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<FeedItem> {
        self.build_feed_items(tab_id, snap)
    }

    fn has_feed_items(
        &self,
        tab_id: TabId,
        _route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> bool {
        self.tab_has_feed_items(tab_id, snap)
    }

    fn preferred_card_width(&self) -> Option<(scry_core::CardWidthMode, f32)> {
        Some((
            self.settings.card_width_mode,
            self.settings.max_card_width as f32,
        ))
    }

    fn on_tab_closed(&mut self, tab_id: TabId, is_private: bool) {
        if !is_private
            && let Some(ref ms) = self.media_store
        {
            let _ = ms.purge_tab_ephemeral_originals(tab_id);
        }
    }

    fn tab_scroll_restore(
        &self,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        tab_id: TabId,
    ) -> Option<(scry_plugin_sdk::StreamScrollerKind, f32)> {
        let tab = state.tab(tab_id)?;
        Some((
            scry_plugin_sdk::StreamScrollerKind::Primary,
            tab.stream.scroll_y.max(0.0),
        ))
    }

    fn tab_refresh_wave(
        &self,
        tab_id: TabId,
        snapshot: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> scry_core::RefreshWave {
        snapshot
            .tabs
            .get(tab_id)
            .map_or_else(scry_core::RefreshWave::default, |s| {
                s.effective_manual_refresh_wave()
            })
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        self.build_settings_sections()
    }

    fn settings_section_spec(&self, section_id: &str) -> SettingsSectionSpec<Self::Message> {
        self.build_settings_section_spec(section_id)
    }

    fn subscriptions(
        &self,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> PluginSubscriptions<Self::Message> {
        let any_auto = snap.tabs.iter_live().any(|(_, t)| t.auto_refresh);
        if !any_auto {
            return PluginSubscriptions::none();
        }
        let secs = u64::from(self.settings.auto_refresh_interval_secs.max(15));
        PluginSubscriptions::new().with_timer(PluginTimerSpec::new(
            "x_auto_refresh",
            Duration::from_secs(secs),
            || XMessage::AutoRefreshTick,
        ))
    }

    fn supports_custom_container(&self) -> bool {
        true
    }

    fn cookie_store(&self) -> Option<SharedCookieStore> {
        Some(self.cookie_store.shared())
    }

    fn cookie_domains(&self) -> Vec<CookieDomainSpec> {
        x_cookie_domain_specs()
    }

    fn on_cookies_updated(&mut self) {
        self.client.reset_circuit_breaker();
    }

    fn on_proxy_policy_changed(&mut self, policy: &scry_core::ProxyPolicy) {
        if let Err(err) = self.client.set_proxy_policy(policy) {
            tracing::warn!(
                plugin = "x",
                proxy = %policy.redacted_display(),
                error = %err,
                "Failed to apply live ProxyPolicy; x client failing closed"
            );
        }
    }

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.cookie_store
            .shared()
            .sync_shell_privacy_policy(settings);
        self.merged_newest_first = settings.unified_feed_newest_first;
        self.external_player_command = settings.external_player_command.clone();
        self.yt_dlp_command = settings.yt_dlp_command.clone();
        self.global_archive = settings.archive;
        self.global_card_layout = settings.card_layout;
        self.settings
            .sync_effective_card_layout(self.global_card_layout);
        if self.settings.card_layout_override.inherit_global {
            self.max_card_width_draft = self.global_card_layout.max_card_width.to_string();
        }
        if let Some(ref override_dir) = settings.saved_media_dir_override
            && !override_dir.as_os_str().is_empty()
        {
            self.saved_media_dir = override_dir.clone();
        } else if let Some(ref default_dir) = self.default_saved_media_dir {
            self.saved_media_dir = default_dir.clone();
        }
        if self.settings.archive_override.inherit_global {
            self.archive_drafts.sync_from(self.global_archive);
        }
    }

    fn archive_screenshot_dir(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Option<PathBuf> {
        if snap.is_tab_private(tab_id) {
            return None;
        }
        if let XRoute::ConversationThread { status_id, .. } = route {
            let tab_pinned = snap.tab(tab_id).is_some_and(|t| t.is_archived());
            if let Some(store) = self.store() {
                if tab_pinned {
                    return Some(store.thread_screenshots_dir(*status_id));
                }
                return store.pinned_thread_screenshots_dir(*status_id);
            }
            if tab_pinned {
                return self
                    .data_dir
                    .as_ref()
                    .map(|d| d.join("threads").join(status_id.to_string()).join("screenshots"));
            }
        }
        None
    }

    fn prepare_screenshot(
        &mut self,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        tab_id: TabId,
        scope: ScreenshotCaptureScope,
        render_width_override: Option<u32>,
        effective_theme: CustomColors,
    ) -> Result<PreparedStreamScreenshot, String> {
        let Some(tab) = state.tab(tab_id) else {
            return Err("Tab is not open or has no loaded X stream".to_string());
        };
        let is_private = ctx.is_private || state.is_tab_private(tab_id);
        let route_opt = state.route(tab_id).cloned();

        let base_items = tab.projected_items_unfiltered_by_selection(&self.settings);
        let visible_items = tab.projected_items_with_settings(&self.settings);

        let promote_item = |item: XStreamItem| -> Option<XStreamItem> {
            match item {
                p @ XStreamItem::Post { .. } | p @ XStreamItem::Trend { .. } => Some(p),
                XStreamItem::CollapsedFilterStub { post, depth, .. } => Some(XStreamItem::Post {
                    post,
                    depth,
                    is_focal: false,
                    is_ancestor: false,
                }),
                XStreamItem::ShowMoreReplies { .. } | XStreamItem::LoadMoreTimeline { .. } => None,
            }
        };

        let captured_items: Vec<XStreamItem> = match scope {
            ScreenshotCaptureScope::SelectedOrFocused => {
                if tab.stream.selected_count() > 0 {
                    base_items
                        .into_iter()
                        .filter(|item| match item {
                            XStreamItem::Post { post, .. }
                            | XStreamItem::CollapsedFilterStub { post, .. } => {
                                tab.stream.is_card_selected(post.status_id)
                            }
                            XStreamItem::Trend { .. } => {
                                tab.stream.is_card_selected(item.stream_key())
                            }
                            XStreamItem::ShowMoreReplies { .. }
                            | XStreamItem::LoadMoreTimeline { .. } => false,
                        })
                        .filter_map(promote_item)
                        .collect()
                } else {
                    visible_items
                        .get(tab.stream.focused_idx)
                        .cloned()
                        .and_then(promote_item)
                        .into_iter()
                        .collect()
                }
            }
            ScreenshotCaptureScope::FullStream => visible_items
                .iter()
                .filter(|item| {
                    matches!(
                        item,
                        XStreamItem::Post { .. }
                            | XStreamItem::Trend { .. }
                            | XStreamItem::CollapsedFilterStub { .. }
                    )
                })
                .cloned()
                .collect(),
        };

        if captured_items.is_empty() {
            return Err("No posts or cards available to screenshot on this tab".to_string());
        }

        let item_ids: Vec<u64> = captured_items
            .iter()
            .map(|item| match item {
                XStreamItem::Post { post, .. }
                | XStreamItem::CollapsedFilterStub { post, .. } => post.status_id,
                XStreamItem::Trend { trend } => trend.rank as u64,
                _ => item.stream_key(),
            })
            .collect();

        let author = captured_items
            .iter()
            .find_map(|item| match item {
                XStreamItem::Post { post, .. } => Some(post.author.handle.clone()),
                _ => None,
            })
            .unwrap_or_default();

        let tab_title = state
            .topology
            .tab_title(tab_id)
            .unwrap_or_default()
            .to_string();

        let (collection, stream_slug, is_container) = if tab.is_merged_container {
            (
                "container".to_string(),
                scry_core::sanitize_filename_slug(&tab_title),
                true,
            )
        } else {
            match &route_opt {
                Some(XRoute::ConversationThread {
                    status_id,
                    author_hint,
                }) => {
                    let handle = author_hint
                        .clone()
                        .or_else(|| {
                            tab.thread
                                .as_ref()
                                .and_then(|t| t.focal_post.as_ref().map(|fp| fp.author.handle.clone()))
                        })
                        .filter(|h| !h.is_empty())
                        .unwrap_or_else(|| "thread".to_string());
                    (handle, status_id.to_string(), false)
                }
                Some(XRoute::UserProfile { handle, tab: ptab }) => {
                    let sub = match ptab {
                        UserProfileTab::Posts => "posts",
                        UserProfileTab::Replies => "replies",
                        UserProfileTab::Media => "media",
                    };
                    ("profile".to_string(), format!("{handle}_{sub}"), false)
                }
                Some(XRoute::HomeTimeline { mode }) => {
                    let sub = match mode {
                        HomeTimelineMode::Following => "following",
                        HomeTimelineMode::ForYou => "for_you",
                    };
                    ("home".to_string(), sub.to_string(), false)
                }
                Some(XRoute::Search { query, .. }) => (
                    "search".to_string(),
                    scry_core::sanitize_filename_slug(query),
                    false,
                ),
                Some(XRoute::Bookmarks) => ("bookmarks".to_string(), "saved".to_string(), false),
                Some(XRoute::List { list_id }) => ("list".to_string(), list_id.to_string(), false),
                Some(XRoute::Trends { woeid, explore_tab }) => (
                    "trends".to_string(),
                    explore_tab
                        .map(|c| c.canonical_slug().to_string())
                        .unwrap_or_else(|| woeid.to_string()),
                    false,
                ),
                None => ("stream".to_string(), tab_id.to_string(), false),
            }
        };

        let mode_slug = match tab.display_mode {
            ConversationDisplayMode::ThreadedTree => "nested",
            ConversationDisplayMode::FlatChronological => "flat",
        };

        let metadata = ScreenshotFilenameContext {
            plugin: X_PLUGIN_ID.to_string(),
            site: "x".to_string(),
            collection,
            stream: stream_slug,
            author,
            title: tab_title,
            mode: mode_slug.to_string(),
            scope,
            item_ids,
            is_container,
        };

        let archive_screenshots_dir = if !is_private
            && let Some(XRoute::ConversationThread { status_id, .. }) = &route_opt
        {
            let tab_pinned = tab.is_archived();
            if let Some(store) = self.store() {
                if tab_pinned {
                    Some(store.thread_screenshots_dir(*status_id))
                } else {
                    store.pinned_thread_screenshots_dir(*status_id)
                }
            } else if tab_pinned {
                self.data_dir
                    .as_ref()
                    .map(|d| d.join("threads").join(status_id.to_string()).join("screenshots"))
            } else {
                None
            }
        } else {
            None
        };

        let render_width = render_width_override
            .map(|w| (w as f32).clamp(240.0, 4096.0))
            .unwrap_or_else(|| {
                if tab.stream.viewport_width >= 240.0 {
                    tab.stream.viewport_width.clamp(240.0, 4096.0)
                } else {
                    960.0
                }
            });
        let render_height = if tab.stream.viewport_height >= 240.0 {
            tab.stream.viewport_height.clamp(240.0, 4096.0)
        } else {
            720.0
        };

        let mut own_author_ids = HashSet::new();
        if let Some(twid) = self.cookie_store.logged_in_twid(is_private) {
            own_author_ids.insert(twid);
        }

        let mut tab_state = tab.clone();
        tab_state.stream.sub_focus = None;
        tab_state.pending_repost_confirm = None;
        tab_state.pending_delete_confirm = None;
        tab_state.stream.viewport_width = render_width;
        tab_state.stream.viewport_height = render_height;

        let crop_to_content_width =
            self.settings.card_width_mode != CardWidthMode::Expand
                && render_width_override.is_none();

        let job = XScreenshotJob {
            tab_id,
            tab_state,
            captured_items,
            settings: self.settings.clone(),
            own_author_ids,
            is_private,
            render_width,
            render_height,
            font_scale: ctx.effective_post_font_scale(),
            timestamp_display_mode: ctx.timestamp_display_mode,
            crop_to_content_width,
            effective_theme,
        };

        Ok(PreparedStreamScreenshot {
            plugin_id: X_PLUGIN_ID.to_string(),
            tab_id,
            is_private,
            metadata,
            preformatted_filename: None,
            archive_screenshots_dir,
            payload: Box::new(job),
        })
    }

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
        X_CLI_SUBCOMMAND_SPECS
    }

    fn claims_cli_url(&self, ctx: &PluginContext, url: &str) -> bool {
        if XRoute::parse_claimed_url_with_web_origin(url, &self.endpoints.web_origin).is_some() {
            return true;
        }
        if ctx.config_file.exists()
            && let Ok(raw) = std::fs::read_to_string(&ctx.config_file)
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            let cfg_origin = val
                .get("web_origin")
                .and_then(serde_json::Value::as_str)
                .or_else(|| {
                    val.get("endpoints")
                        .and_then(|e| e.get("web_origin"))
                        .and_then(serde_json::Value::as_str)
                });
            if let Some(origin) = cfg_origin.map(str::trim).filter(|s| !s.is_empty()) {
                return XRoute::parse_claimed_url_with_web_origin(url, origin).is_some();
            }
        }
        false
    }

    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        crate::execute_x_cli_with_context(
            ctx,
            &self.endpoints,
            self.settings.default_trend_woeid,
            subcommand,
            args,
        )
    }

    fn agent_ops(&self) -> Option<Arc<dyn scry_plugin_sdk::PluginAgentOps>> {
        Some(Arc::new(XAgentOps {
            endpoints: self.endpoints.clone(),
        }))
    }

    fn search_open_tab(
        &self,
        tab_id: TabId,
        _route: &Self::Route,
        _is_private: bool,
        matcher: &scry_plugin_sdk::CompiledTextMatcher,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_plugin_sdk::OpenTabMatch> {
        let mut out = Vec::new();
        if let Some(tab) = snap.tab(tab_id) {
            if let Some(th) = tab.thread() {
                for p in &th.ancestors {
                    match_x_post_for_open_tab(p, 95, matcher, &mut out);
                }
                if let Some(ref fp) = th.focal_post {
                    match_x_post_for_open_tab(fp, 115, matcher, &mut out);
                }
                for (p, _) in &th.replies {
                    match_x_post_for_open_tab(p, 95, matcher, &mut out);
                }
                return out;
            }
            if let Some(tl) = tab.timeline() {
                for p in &tl.posts {
                    match_x_post_for_open_tab(p, 100, matcher, &mut out);
                }
                return out;
            }
        }
        out
    }

    fn spawn_cold_open_tab_search_task(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        is_private: bool,
        query: String,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Option<
        std::pin::Pin<
            Box<dyn std::future::Future<Output = Vec<scry_plugin_sdk::OpenTabMatch>> + Send>,
        >,
    > {
        if is_private {
            return None;
        }
        if let Some(tab) = snap.tab(tab_id)
            && (tab.thread().is_some() || tab.timeline().is_some())
        {
            return None;
        }
        let XRoute::ConversationThread { status_id, .. } = route else {
            return None;
        };
        let store = self.store().cloned()?;
        let status_id = *status_id;
        Some(Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let Ok(Some(rec)) = store.load_thread(status_id) else {
                    return Vec::new();
                };
                let matcher = scry_plugin_sdk::CompiledTextMatcher::compile_search(&query);
                let mut out = Vec::new();
                for p in &rec.thread.ancestors {
                    match_x_post_for_open_tab(p, 90, &matcher, &mut out);
                }
                if let Some(ref fp) = rec.thread.focal_post {
                    match_x_post_for_open_tab(fp, 110, &matcher, &mut out);
                }
                for (p, _) in &rec.thread.replies {
                    match_x_post_for_open_tab(p, 90, &matcher, &mut out);
                }
                out
            })
            .await
            .unwrap_or_default()
        }))
    }

    fn focus_item_in_tab(
        &mut self,
        tab_id: TabId,
        item_key: u64,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let settings_snap = self.settings.clone();
        if let Some(tab) = state.tab_mut(tab_id)
            && let Some(intent) = try_focus_x_tab_item(tab_id, tab, item_key, &settings_snap)
        {
            self.pending_open_tab_focus.remove(&tab_id);
            return PluginOutcome::none().with_scroll_intent(intent);
        }
        self.pending_open_tab_focus.insert(tab_id, item_key);
        PluginOutcome::none()
    }

    fn context_sidebar_capabilities(
        &self,
        _tab_id: TabId,
        route: Option<&Self::Route>,
    ) -> (bool, bool) {
        (false, !matches!(route, Some(XRoute::Search { .. })))
    }

    fn project_context_sidebar(
        &self,
        tab_id: TabId,
        route: Option<&Self::Route>,
        _is_private: bool,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_core::ContextSidebarPanelSpec> {
        if matches!(route, Some(XRoute::Search { .. })) {
            return Vec::new();
        }
        let Some(tab) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let items_raw = tab.projected_items_with_settings(&self.settings);
        if items_raw.is_empty() {
            return Vec::new();
        }
        let total = items_raw.len();
        let search_q = if tab.search_highlight_enabled && !tab.search_query.trim().is_empty() {
            tab.search_query.trim().to_ascii_lowercase()
        } else {
            String::new()
        };
        let items: Vec<scry_core::MinimapItem> = items_raw
            .iter()
            .enumerate()
            .map(|(idx, it)| {
                let item_key = scry_core::clamp_stream_item_key(it.stream_key());
                let (has_media, is_search_match, is_highlight, density, preview) = match it {
                    crate::model::post::XStreamItem::Post {
                        post,
                        depth,
                        is_focal,
                        ..
                    } => {
                        let matched = !search_q.is_empty()
                            && (post.text.to_ascii_lowercase().contains(&search_q)
                                || post.author.handle.to_ascii_lowercase().contains(&search_q));
                        let label = if post.text.trim().is_empty() {
                            format!("@{}", post.author.handle)
                        } else {
                            format!("@{}: {}", post.author.handle, post.text.trim())
                        };
                        (
                            !post.media.is_empty(),
                            matched,
                            *is_focal || idx == 0,
                            (*depth as f32 / 6.0).clamp(0.0, 1.0),
                            label,
                        )
                    }
                    crate::model::post::XStreamItem::Trend { trend } => {
                        let matched = !search_q.is_empty()
                            && trend.name.to_ascii_lowercase().contains(&search_q);
                        (false, matched, false, 0.0, trend.name.clone())
                    }
                    _ => (false, false, false, 0.0, String::new()),
                };
                scry_core::MinimapItem {
                    item_key,
                    has_media,
                    is_search_match,
                    is_highlight,
                    density,
                    tooltip: scry_core::MinimapItem::format_tooltip(idx, total, &preview),
                }
            })
            .collect();
        vec![scry_core::ContextSidebarPanelSpec::minimap(
            scry_core::MinimapSpec::from_stream_items(
                items,
                Some(tab.stream.focused_idx),
                tab.stream.scroll_y,
                tab.stream.viewport_height,
                tab.stream.content_height,
                140.0,
                None,
            ),
        )]
    }

    fn on_context_sidebar_action(
        &mut self,
        tab_id: TabId,
        route: Option<&Self::Route>,
        _is_private: bool,
        action: &scry_core::ContextSidebarAction,
        mut state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        if matches!(route, Some(XRoute::Search { .. })) {
            return PluginOutcome::none();
        }
        let scry_core::ContextSidebarAction::MinimapScrubRatio(ratio) = *action else {
            return PluginOutcome::none();
        };
        let Some(tab) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };
        let total = tab.projected_items_with_settings(&self.settings).len();
        if total == 0 {
            return PluginOutcome::none();
        }
        let clamped = if ratio.is_finite() {
            ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let target_idx = ((clamped * total.saturating_sub(1) as f32).round() as usize)
            .min(total.saturating_sub(1));
        let _ = tab.stream.set_focus(target_idx, None);
        let target_y = tab.stream.scroll_y_for_minimap_ratio(clamped, total, 140.0);
        PluginOutcome::none().with_scroll_intent(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Primary,
            op: ScrollOp::ScrollToY(target_y),
        })
    }

    fn collect_visible_hint_targets(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        _is_private: bool,
        viewport_width: f32,
        viewport_height: f32,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_core::HintCandidate> {
        let Some(tab) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let scroll_y = tab.stream.scroll_y.max(0.0);
        let vp_h = if tab.stream.viewport_height > 120.0 {
            tab.stream.viewport_height
        } else {
            viewport_height.max(240.0)
        };
        let mut out = Vec::new();

        if route.supports_catalog_view()
            && tab.effective_listing_view_mode(route, &self.settings)
                == scry_core::ListingViewMode::Catalog
        {
            let items = tab.projected_items_with_settings(&self.settings);
            let posts: Vec<&XPost> = items
                .iter()
                .filter_map(|it| match it {
                    XStreamItem::Post { post, .. } => Some(post.as_ref()),
                    _ => None,
                })
                .collect();
            let has_load_more = items
                .iter()
                .any(|it| matches!(it, XStreamItem::LoadMoreTimeline { .. }));
            let range = scry_core::visible_catalog_grid_range(
                posts.len(),
                viewport_width,
                vp_h,
                scroll_y,
                1.0,
            );
            let end = range.end;
            for post in &posts[range] {
                let item_key = scry_core::clamp_stream_item_key(post.status_id);
                let copy_url = Some(
                    XRoute::ConversationThread {
                        status_id: post.status_id,
                        author_hint: Some(post.author.handle.clone()),
                    }
                    .canonical_url(),
                );
                out.push(scry_core::HintCandidate::plugin_action(
                    format!("cat:{item_key}"),
                    self.id(),
                    tab_id,
                    format!("cat:{}", post.status_id),
                    copy_url,
                ));
            }
            if end >= posts.len() && has_load_more {
                out.push(scry_core::HintCandidate::plugin_action(
                    "cat:load_more",
                    self.id(),
                    tab_id,
                    "cat:load_more",
                    None,
                ));
            }
            return out;
        }

        let items = tab.projected_items_with_settings(&self.settings);

        // Emit HintMode candidates for visible Trends cards on Explore/Trends routes.
        let trend_items: Vec<(u64, &crate::XTrendItem)> = items
            .iter()
            .filter_map(|it| match it {
                XStreamItem::Trend { trend } => Some((it.stream_key(), trend)),
                _ => None,
            })
            .collect();
        if !trend_items.is_empty() {
            let range =
                scry_core::visible_stream_hint_range(&tab.stream, trend_items.len(), vp_h, 150.0);
            for &(item_key, trend) in &trend_items[range] {
                let query = if trend.query.trim().is_empty() {
                    trend.name.clone()
                } else {
                    trend.query.clone()
                };
                let copy_url = Some(
                    XRoute::Search {
                        query: query.clone(),
                        tab: SearchTab::Top,
                    }
                    .canonical_url(),
                );
                out.push(scry_core::HintCandidate::plugin_action(
                    scry_core::stream_card_hint_id("x", item_key),
                    self.id(),
                    tab_id,
                    format!("trend:{query}"),
                    copy_url,
                ));
            }
        }

        let posts: Vec<&XPost> = items
            .iter()
            .filter_map(|it| match it {
                XStreamItem::Post { post, .. } => Some(post.as_ref()),
                _ => None,
            })
            .collect();
        if posts.is_empty() {
            return out;
        }
        let range = scry_core::visible_stream_hint_range(&tab.stream, posts.len(), vp_h, 150.0);

        let (by_id, backlinks_map) = nested_replies::build_tab_reply_index_filtered(
            tab,
            self.settings.hide_posts_before_op,
        );
        fn push_profile_hint(
            out: &mut Vec<scry_core::HintCandidate>,
            id: String,
            handle: &str,
        ) {
            if let Some(clean) = crate::core::normalize_x_handle(handle) {
                let url = XRoute::UserProfile {
                    handle: clean.to_string(),
                    tab: UserProfileTab::Posts,
                }
                .canonical_url();
                out.push(scry_core::HintCandidate::open_url(id, url));
            }
        }
        fn push_nested_author_hints(
            nodes: &[crate::core::nested_replies::ProjectedXNestedNode],
            out: &mut Vec<scry_core::HintCandidate>,
        ) {
            for node in nodes {
                if let Some(ref post) = node.post {
                    push_profile_hint(
                        out,
                        crate::core::nested_author_hint_id(node.path.as_slice()),
                        &post.author.handle,
                    );
                }
                push_nested_author_hints(&node.children, out);
            }
        }

        for post in &posts[range] {
            let sid = post.status_id;
            if let Some(ref reposter) = post.reposted_by {
                push_profile_hint(
                    &mut out,
                    crate::core::reposter_hint_id(sid),
                    &reposter.handle,
                );
            }
            push_profile_hint(
                &mut out,
                crate::core::author_hint_id(sid),
                &post.author.handle,
            );
            let mut link_idx = 0usize;
            for span in crate::build_x_rich_spans(&post.text, &[]) {
                if let Some(link) = span.link {
                    let id = format!("x:span:{sid}:{link_idx}");
                    match link {
                        crate::XRichLink::Url(u) => {
                            out.push(scry_core::HintCandidate::open_url(id, u));
                        }
                        crate::XRichLink::Mention(handle) => {
                            let url = XRoute::UserProfile {
                                handle,
                                tab: UserProfileTab::Posts,
                            }
                            .canonical_url();
                            out.push(scry_core::HintCandidate::open_url(id, url));
                        }
                        crate::XRichLink::Hashtag(tag) => {
                            let url = XRoute::Search {
                                query: format!("#{tag}"),
                                tab: SearchTab::Top,
                            }
                            .canonical_url();
                            out.push(scry_core::HintCandidate::open_url(id, url));
                        }
                    }
                    link_idx += 1;
                }
            }
            if let Some(ref qp) = post.quoted_post {
                push_profile_hint(
                    &mut out,
                    crate::core::quoted_author_hint_id(sid),
                    &qp.author.handle,
                );
                let copy_url = Some(
                    XRoute::ConversationThread {
                        status_id: qp.status_id,
                        author_hint: Some(qp.author.handle.clone()),
                    }
                    .canonical_url(),
                );
                out.push(scry_core::HintCandidate::plugin_action(
                    format!("x:quote:{sid}"),
                    self.id(),
                    tab_id,
                    format!("quote:{}", qp.status_id),
                    copy_url,
                ));
            }
            // Expanded inline nested reply authors under this root post.
            let nested_nodes =
                nested_replies::project_x_nested_replies(tab, sid, &by_id, &backlinks_map);
            push_nested_author_hints(&nested_nodes, &mut out);
        }
        out
    }

    fn activate_hint_target(
        &mut self,
        tab_id: TabId,
        _route: &Self::Route,
        is_private: bool,
        target_id: &str,
        kind: scry_core::HintActivationKind,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let update_ctx = scry_plugin_sdk::PluginUpdateContext {
            active_tab: Some(tab_id),
            is_private,
            current_window: None,
            window_size: scry_core::Size2D::new(1200.0, 800.0),
            modifiers: scry_core::KeyModifiers::default(),
            ..Default::default()
        };
        if target_id == "cat:load_more" {
            return self.update(update_ctx, state, XMessage::LoadMoreFocal(tab_id));
        }
        if let Some(query) = target_id.strip_prefix("trend:") {
            let bg = matches!(
                kind,
                scry_core::HintActivationKind::Secondary | scry_core::HintActivationKind::Background
            );
            let target_route = XRoute::Search {
                query: query.to_string(),
                tab: SearchTab::Top,
            };
            let title = target_route.default_title();
            let nav = if bg {
                scry_core::NavAction::OpenBackground {
                    route: target_route,
                    title,
                }
            } else {
                scry_core::NavAction::OpenNew {
                    route: target_route,
                    title,
                }
            };
            return PluginOutcome::none().with_nav(Some(tab_id), nav);
        }
        if let Some(sid_str) = target_id
            .strip_prefix("cat:")
            .or_else(|| target_id.strip_prefix("quote:"))
            && let Ok(status_id) = sid_str.parse::<u64>()
        {
            let author_handle = state
                .tab(tab_id)
                .and_then(|t| {
                    let items = t.projected_items_with_settings(&self.settings);
                    items.iter().find_map(|it| match it {
                        XStreamItem::Post { post, .. } if post.status_id == status_id => {
                            Some(post.author.handle.clone())
                        }
                        XStreamItem::Post { post, .. } => post
                            .quoted_post
                            .as_ref()
                            .filter(|q| q.status_id == status_id)
                            .map(|q| q.author.handle.clone()),
                        _ => None,
                    })
                })
                .unwrap_or_default();
            let bg = matches!(
                kind,
                scry_core::HintActivationKind::Secondary | scry_core::HintActivationKind::Background
            );
            let target_route = XRoute::ConversationThread {
                author_hint: (!author_handle.is_empty()).then_some(author_handle.clone()),
                status_id,
            };
            let title = if author_handle.is_empty() {
                format!("X Thread {status_id}")
            } else {
                format!("@{author_handle} — Thread")
            };
            let nav = if bg {
                scry_core::NavAction::OpenBackground {
                    route: target_route,
                    title,
                }
            } else {
                scry_core::NavAction::FocusOrOpen {
                    route: target_route,
                    title,
                    focus: true,
                }
            };
            return PluginOutcome::none().with_nav(Some(tab_id), nav);
        }
        PluginOutcome::none()
    }
}

fn match_x_post_for_open_tab(
    post: &XPost,
    base_score: i32,
    matcher: &scry_plugin_sdk::CompiledTextMatcher,
    out: &mut Vec<scry_plugin_sdk::OpenTabMatch>,
) {
    if let Some(m) = matcher.first_match_range(&post.text) {
        out.push(scry_plugin_sdk::OpenTabMatch {
            item_key: scry_core::clamp_stream_item_key(post.status_id),
            author: format!("@{}", post.author.handle),
            snippet: scry_core::build_search_snippet(&post.text, Some(m.0), 140),
            score: base_score,
        });
    } else if matcher.is_match(&post.author.handle) || matcher.is_match(&post.author.name) {
        out.push(scry_plugin_sdk::OpenTabMatch {
            item_key: scry_core::clamp_stream_item_key(post.status_id),
            author: format!("@{}", post.author.handle),
            snippet: scry_core::build_search_snippet(&post.text, None, 140),
            score: base_score - 15,
        });
    }
}

fn try_focus_x_tab_item(
    tab_id: TabId,
    tab: &mut XTabSession,
    item_key: u64,
    settings: &XSettings,
) -> Option<ScrollIntent> {
    let items = tab.projected_items_with_settings(settings);
    let pos = items
        .iter()
        .position(|it| scry_core::clamp_stream_item_key(it.stream_key()) == item_key)?;
    let _ = tab.stream.set_focus(pos, None);
    Some(ScrollIntent {
        tab_id,
        scroller: StreamScrollerKind::Primary,
        op: ScrollOp::AlignItem {
            item_key,
            sub_path: None,
            slot: ScrollSlot::Card,
            mode: ScrollAlignMode::AlignEdge { align_top: true },
        },
    })
}

struct XAgentOps {
    endpoints: XEndpoints,
}

impl scry_plugin_sdk::PluginAgentOps for XAgentOps {
    fn agent_fetch(
        &self,
        ctx: &PluginContext,
        url: &str,
        opts: &scry_plugin_sdk::AgentFetchOptions,
    ) -> Result<scry_plugin_sdk::AgentDocument, String> {
        agent_bridge::agent_fetch(ctx, &self.endpoints, url, opts)
    }

    fn agent_search(
        &self,
        ctx: &PluginContext,
        opts: &scry_plugin_sdk::AgentSearchOptions,
    ) -> Result<Vec<scry_plugin_sdk::AgentSearchHit>, String> {
        agent_bridge::agent_search(ctx, &self.endpoints, opts)
    }

    fn agent_list_archives(
        &self,
        ctx: &PluginContext,
        opts: &scry_plugin_sdk::PluginArchiveScanOptions,
    ) -> Result<Vec<scry_plugin_sdk::AgentArchiveEntry>, String> {
        agent_bridge::agent_list_archives(ctx, opts)
    }

    fn agent_save_media(
        &self,
        ctx: &PluginContext,
        url: &str,
        post_id: Option<&str>,
        attachment_idx: usize,
        output: Option<&std::path::Path>,
    ) -> Result<scry_plugin_sdk::AgentSaveMediaResult, String> {
        agent_bridge::agent_save_media(ctx, &self.endpoints, url, post_id, attachment_idx, output)
    }

    fn agent_archive_thread(
        &self,
        ctx: &PluginContext,
        url: &str,
    ) -> Result<scry_plugin_sdk::AgentArchiveEntry, String> {
        agent_bridge::agent_archive_thread(ctx, &self.endpoints, url)
    }

    fn delete_archive_entry(
        &self,
        ctx: &PluginContext,
        _site: &str,
        _container: &str,
        thread_id: &str,
    ) -> Result<(), String> {
        agent_bridge::delete_archive_entry(ctx, thread_id)
    }
}

const fn is_private_flag(is_priv: bool) -> bool {
    is_priv
}

#[cfg(test)]
mod context_sidebar_capability_tests {
    use super::*;

    #[test]
    fn x_search_tab_omits_minimap_while_other_tabs_offer_it() {
        let core = XCore::new();
        let search_route = XRoute::Search {
            query: "rustlang".to_string(),
            tab: crate::model::route::SearchTab::Top,
        };
        let thread_route = XRoute::ConversationThread {
            status_id: 42,
            author_hint: None,
        };
        assert_eq!(
            core.context_sidebar_capabilities(1, Some(&search_route)),
            (false, false),
            "X search tab must not offer Minimap"
        );
        assert_eq!(
            core.context_sidebar_capabilities(1, Some(&thread_route)),
            (false, true),
            "X thread tab should offer Minimap"
        );
    }
}

