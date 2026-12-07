pub(crate) mod board;
pub(crate) mod commands;
pub(crate) mod media;
pub(crate) mod navigation;
pub(crate) mod post_stream;
pub(crate) mod quick_reply;
pub(crate) mod search;
pub(crate) mod settings;

use std::time::{Duration, Instant};

use scry_core::{NavAction, PluginTabStore};
use scry_runtime::{
    MediaStore, PluginTask, RouteInPlaceUpdate, ScrollIntent, ScrollOp, StreamScrollerKind,
};

use crate::core::geometry::fast_archive_card_height_estimate;
use crate::core::message::{ArchiveMessage, CatalogMessage, IngestionPhase, Message};
use crate::core::tasks::{
    delete_archived_thread_for_site_task, fetch_archive_threads_filtered, fetch_board_remote,
    fetch_catalog_remote, fetch_container_remote,
    rescan_archive_filtered_task,
};
use crate::core::{ChanCore, ChanOutcome, ChanTopology, TabSession};
use crate::model::command::ChanCommand;
use crate::model::repository::ChanRepository;
use crate::model::tab::{ChanRoute, TabId, TabKind};

impl ChanCore {
    pub(crate) fn update_inner(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        media: &mut MediaStore,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        message: Message,
    ) -> PluginTask<Message> {
        match message {
            Message::Noop => PluginTask::none(),
            Message::UserPostToggleReconciled {
                site_id,
                board_code,
                post_no,
                is_now_you,
                password,
            } => {
                let clean_b = ChanRepository::clean_board(&board_code);
                let shared_arc = self
                    .repo
                    .get_public_board_you_posts_arc_for_site(&site_id, &clean_b);
                let has_board_in_ram = shared_arc.is_some();
                self.propagate_public_you_post_change_in_ram(
                    tabs,
                    topo,
                    None,
                    &site_id,
                    &clean_b,
                    post_no,
                    is_now_you,
                    &password,
                    has_board_in_ram,
                    shared_arc,
                );
                let live_ids: Vec<TabId> = tabs.iter_live().map(|(tid, _)| tid).collect();
                for tid in live_ids {
                    if !self.is_tab_private(tabs, topo, tid) {
                        self.sync_tab_unread_badges(tabs, topo, out, tid);
                    }
                }
                PluginTask::none()
            }
            Message::AutoUpdateTick => {
                let global_default = self.settings.auto_update_threads;
                let interval_secs = self.settings.effective_auto_update_interval_secs();
                let now = Instant::now();
                let mut tasks = Vec::new();

                let candidates: Vec<(TabId, String, u64, bool)> = topo
                    .open_tabs()
                    .into_iter()
                    .filter_map(|t| {
                        if t.badge.alert_label.as_deref() == Some("404") {
                            return None;
                        }
                        if let ChanRoute::Thread {
                            board_code,
                            thread_no,
                            ..
                        } = t.route
                        {
                            Some((t.tab_id, board_code.clone(), *thread_no, t.is_private))
                        } else {
                            None
                        }
                    })
                    .collect();

                for (tab_id, board_code, thread_no, tab_is_priv) in candidates {
                    let is_private = tab_is_priv || self.is_tab_private(tabs, topo, tab_id);
                    let tab_repo = self.scoped_repo_for_tab(tabs, topo, tab_id);
                    let state = tabs.entry_or_default(tab_id, is_private);
                    if !state.is_auto_update_due(global_default, interval_secs, now) {
                        continue;
                    }
                    state.reset_refresh_timer();
                    state.set_is_auto_updating(true);
                    let existing_in_ram = state.thread_data().cloned();
                    let explicitly_unarchived = state.explicitly_unarchived();
                    tasks.push(crate::core::tasks::fetch_thread_auto_update_with_opt_out(
                        tab_repo,
                        existing_in_ram,
                        tab_id,
                        &board_code,
                        thread_no,
                        crate::model::api::RequestPriority::Background,
                        explicitly_unarchived,
                    ));
                }

                PluginTask::batch(tasks)
            }
            Message::MediaDownloadTick => {
                let _ = self.repo.take_media_updated();
                PluginTask::none()
            }
            Message::GifLoaded { key, animation } => {
                if let Ok(anim) = animation {
                    let is_private = key.is_ephemeral();
                    media.insert_gif(key, anim, is_private);
                    for (_, st) in tabs.iter_live_mut() {
                        st.invalidate_expanded_media_layouts();
                    }
                }
                PluginTask::none()
            }
            Message::OriginalMediaDownloaded {
                tab_id,
                post_no,
                result,
            } => {
                self.repo.maintenance().invalidate_negative_caches();
                if result.is_err() {
                    let is_private = self.is_tab_private(tabs, topo, tab_id);
                    if is_private {
                        if let Some(state) = tabs.get_mut(tab_id) {
                            state.mark_archive_media_unavailable_scoped(post_no, true);
                        }
                    } else {
                        let updated_arcs =
                            self.repo.mark_public_cross_archive_media_unavailable(post_no);
                        if let Some(state) = tabs.get_mut(tab_id) {
                            state.mark_archive_media_unavailable_scoped(post_no, false);
                        }
                        if !updated_arcs.is_empty() {
                            let live_ids: Vec<TabId> =
                                tabs.iter_live().map(|(tid, _)| tid).collect();
                            for tid in live_ids {
                                if !self.is_tab_private(tabs, topo, tid)
                                    && let Some(st) = tabs.get_mut(tid)
                                {
                                    for (b_code, t_no, arc_t) in &updated_arcs {
                                        st.sync_updated_cross_thread(
                                            b_code,
                                            *t_no,
                                            std::sync::Arc::clone(arc_t),
                                            post_no,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(state) = tabs.get_mut(tab_id) {
                    state.on_original_media_downloaded(post_no);
                }
                if let Ok(key) = &result {
                    self.repo.record_validated_media_key(key);
                    media.invalidate_handle(key.clone());
                    media.pin_tab_expanded(tab_id, key);
                }
                if result.is_ok()
                    && Some(tab_id) == topo.active_tab
                    && let Some(tab_kind) = Self::tab_kind(topo, tab_id)
                    && let Some(state) = tabs.get_mut(tab_id)
                {
                    if state.archive_threads().is_some() {
                        if !state.is_media_expansion_empty()
                            && let Some(t_no) = state
                                .archive_threads()
                                .and_then(|ts| ts.get(state.focused_idx()).or_else(|| ts.first()))
                                .map(|r| r.thread_no)
                        {
                            state.set_pending_scroll_target(t_no);
                        }
                    } else if let Some(exp_path) = state
                        .expanded_media_paths()
                        .into_iter()
                        .find(|p| {
                            p.last().is_some_and(|&last_k| {
                                last_k == post_no
                                    || state
                                        .cross_quote_states()
                                        .get(&last_k)
                                        .is_some_and(|cs| cs.post_key() == post_no)
                            })
                        })
                    {
                        let pending_att_idx = match &state.stream().pending_post_layout_check {
                            Some(scry_core::StreamPostLayoutCheck::ExpandedMedia {
                                item_key,
                                sub_key,
                                attachment_idx,
                                is_expanded: true,
                                ..
                            }) => {
                                let pending_path =
                                    sub_key.clone().unwrap_or_else(|| vec![*item_key]);
                                (pending_path == exp_path).then_some(*attachment_idx)
                            }
                            _ => None,
                        };
                        let interactive_att_idx = state
                            .last_interactively_expanded_media()
                            .filter(|(lp, idx)| {
                                *lp == exp_path.as_slice()
                                    && state
                                        .attachment_expansion_mode_at_path(&exp_path, *idx)
                                        .is_expanded()
                            })
                            .map(|(_, idx)| idx);
                        if state.is_focused_media_path(&tab_kind, &exp_path, &self.compiled_filters)
                            || pending_att_idx.is_some()
                            || interactive_att_idx.is_some()
                        {
                            let target_att_idx = pending_att_idx
                                .or(interactive_att_idx)
                                .unwrap_or_else(|| {
                                    let att_count = exp_path
                                        .last()
                                        .and_then(|&pno| state.post_with_context_by_no(&tab_kind, pno))
                                        .map_or(1, |(p, _, _)| p.attachment_count().max(1));
                                    state.active_attachment_at_path(&exp_path, att_count)
                                });
                            state.set_pending_attachment_media_check(exp_path, target_att_idx);
                        }
                    }
                    self.sync_tab_expanded_media_residency(tabs, topo, tab_id, &tab_kind);
                }
                PluginTask::none()
            }
            Message::CopyMediaReady {
                result,
                clipboard_payload,
                ..
            } => {
                self.repo.maintenance().invalidate_negative_caches();
                if let Ok(key) = &result {
                    self.repo.record_validated_media_key(key);
                    media.invalidate_handle(key.clone());
                }
                if let Some(payload) = clipboard_payload {
                    self.last_clipboard_payload = Some(payload.clone());
                    out.clipboard_write = Some(payload);
                }
                PluginTask::none()
            }
            Message::SaveMediaDialogPicked {
                tab_id,
                path,
                attachment_idx,
                dest,
            } => {
                let Some(dest_path) = dest else {
                    return PluginTask::none();
                };
                let Some(kind) = Self::tab_kind(topo, tab_id) else {
                    return PluginTask::none();
                };
                let Some(&post_no) = path.last() else {
                    return PluginTask::none();
                };
                let is_private = self.is_tab_private(tabs, topo, tab_id);
                let post_ctx = tabs
                    .entry_or_default(tab_id, is_private)
                    .post_with_context_by_no(&kind, post_no)
                    .and_then(|(p, t_no, b_code)| {
                        p.single_attachment_post(attachment_idx)
                            .map(|ap| (ap, t_no, b_code))
                    });
                if let Some((post, thread_no, board_code)) = post_ctx {
                    let scoped_repo = self.scoped_repo_for_post(
                        tabs,
                        topo,
                        tab_id,
                        &board_code,
                        thread_no,
                        Some(&post),
                    );
                    let op_time = self.op_time_for_post(
                        tabs,
                        topo,
                        tab_id,
                        &board_code,
                        thread_no,
                        Some(&post),
                        post.time,
                    );
                    return PluginTask::perform(
                        async move {
                            let bytes = scoped_repo
                                .fetch_or_read_post_original_bytes(
                                    board_code,
                                    thread_no,
                                    op_time,
                                    post,
                                )
                                .await?;
                            tokio::task::spawn_blocking(move || {
                                scry_runtime::write_saved_media_to_path(&dest_path, &bytes)
                            })
                            .await
                            .map_err(|e| format!("Save media task failed: {e}"))?
                        },
                        move |result| Message::SavedMediaComplete { tab_id, result },
                    );
                }
                PluginTask::none()
            }
            Message::SavedMediaComplete { tab_id, result } => {
                let status = match &result {
                    Ok(saved_path) => {
                        let name = saved_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("media");
                        format!("💾 Saved {name}")
                    }
                    Err(err) => format!("⚠ Save failed: {err}"),
                };
                if let Some(state) = tabs.get_mut(tab_id) {
                    state.set_screenshot_status(Some(status));
                    return PluginTask::perform(
                        async move {
                            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                            tab_id
                        },
                        Message::ExpireScreenshotStatus,
                    );
                }
                PluginTask::none()
            }
            Message::ExecuteScreenshotCapture(job_box) => {
                self.enqueue_screenshot_job(tabs, topo, *job_box, out);
                PluginTask::none()
            }
            Message::SequenceScreenshotCompleted(completion) => {
                self.apply_screenshot_completed(tabs, out, completion)
            }
            Message::ScreenshotCompleted {
                tab_id,
                filename,
                copy_to_clipboard,
                result,
            } => self.apply_screenshot_completed(
                tabs,
                out,
                crate::core::message::ScreenshotCompletion {
                    tab_id,
                    seq: None,
                    is_private: false,
                    private_epoch_snapshot: 0,
                    cancelled_by_epoch: false,
                    filename,
                    copy_to_clipboard,
                    result,
                },
            ),
            Message::ExpireScreenshotStatus(tab_id) => {
                if let Some(state) = tabs.get_mut(tab_id) {
                    state.expire_screenshot_status_if_older_than(
                        Instant::now(),
                        Duration::from_millis(2800),
                    );
                }
                PluginTask::none()
            }
            Message::CommandTriggered(cmd) => self.handle_command(tabs, media, topo, out, cmd),
            Message::Settings(settings_msg) => {
                self.handle_settings_message(tabs, topo, out, settings_msg)
            }
            Message::RefreshCurrentTab => self.manual_refresh_active_tab(tabs, topo, out),
            Message::PreparedBoardLoaded {
                tab_id,
                board_code,
                page,
                phase,
                result,
            } => {
                let route_matches = match Self::tab_kind(topo, tab_id) {
                    Some(TabKind::View(ChanRoute::Board {
                        board_code: ref cur_b,
                        page: cur_page,
                        ..
                    })) => {
                        ChanRepository::clean_board(cur_b)
                            == ChanRepository::clean_board(&board_code)
                            && cur_page == page
                    }
                    None => {
                        self.is_refreshing = false;
                        false
                    }
                    _ => false,
                };
                if !route_matches {
                    return PluginTask::none();
                }
                let needs_catchup = phase.needs_remote_catchup() && result.is_ok();
                self.is_refreshing = needs_catchup;
                match result {
                    Ok(prepared) => {
                        self.apply_board_page_loaded(
                            tabs,
                            topo,
                            out,
                            tab_id,
                            Some(&board_code),
                            phase,
                            prepared,
                        );
                        self.settings_state.sync_cookies(&self.cookie_store);
                    }
                    Err(err_str) => {
                        let is_priv = self.is_tab_private(tabs, topo, tab_id);
                        let task_err = crate::model::api::ChanTaskError::from(err_str);
                        tabs.entry_or_default(tab_id, is_priv)
                            .ingest_route_load_error(&task_err);
                        self.settings_state.sync_cookies(&self.cookie_store);
                    }
                }
                if needs_catchup {
                    return fetch_board_remote(
                        self.scoped_repo_for_tab(tabs, topo, tab_id),
                        tab_id,
                        &board_code,
                        page,
                    );
                }
                PluginTask::none()
            }
            Message::PreparedThreadLoaded {
                tab_id,
                board_code,
                thread_no,
                is_auto_update,
                phase,
                result,
            } => self.apply_prepared_thread_fetch_result(
                tabs,
                topo,
                out,
                post_stream::PreparedThreadLoad {
                    tab_id,
                    expected_route: Some((&board_code, thread_no)),
                    actual_thread_no_override: None,
                    phase,
                    result,
                    is_auto_update,
                },
            ),
            Message::CrossQuoteResolved {
                tab_id,
                site_id,
                child_key,
                board_code,
                post_key,
                outcome,
            } => {
                use crate::core::message::CrossQuoteFetchOutcome;
                use crate::model::api::post::decode_archive_subpost_key;
                use crate::model::session::CrossQuoteState;

                let is_private = self.is_tab_private(tabs, topo, tab_id);
                let clean_board = ChanRepository::clean_board(&board_code);
                let raw_no = decode_archive_subpost_key(post_key)
                    .map(|(n, _)| n)
                    .unwrap_or(post_key);

                match outcome {
                    CrossQuoteFetchOutcome::Resolved {
                        thread_no,
                        thread,
                        board_you_posts,
                    } => {
                        let resolved_site = thread
                            .posts
                            .first()
                            .and_then(|p| p.site_id.clone())
                            .unwrap_or_else(|| site_id.clone());
                        let arc_thread = std::sync::Arc::new(thread);
                        let shared_you_arc = if !is_private {
                            self.repo.index_public_thread_for_site(
                                &resolved_site,
                                &clean_board,
                                thread_no,
                                &arc_thread,
                            );
                            self.repo.set_public_board_you_posts_for_site(
                                &resolved_site,
                                &clean_board,
                                board_you_posts.clone(),
                            )
                        } else {
                            None
                        };
                        if let Some(state) = tabs.get_mut(tab_id)
                            && state.cross_quote_states().contains_key(&child_key)
                        {
                            if !is_private {
                                let mut single = std::collections::HashMap::with_capacity(1);
                                single.insert(
                                    (resolved_site.clone(), clean_board.clone()),
                                    board_you_posts,
                                );
                                state.merge_site_board_you_posts(single);
                                if let Some(you_arc) = shared_you_arc {
                                    state.sync_site_board_you_arc(
                                        &resolved_site,
                                        &clean_board,
                                        you_arc,
                                    );
                                }
                            }
                            state.insert_cross_thread(
                                &clean_board,
                                thread_no,
                                std::sync::Arc::clone(&arc_thread),
                            );
                            state.set_cross_quote_state(
                                child_key,
                                CrossQuoteState::Resolved {
                                    board_code: clean_board.clone(),
                                    thread_no,
                                    post_key,
                                },
                            );
                            let sibling_keys: Vec<(u64, u64)> = state
                                .cross_quote_states()
                                .iter()
                                .filter_map(|(&ck, cs)| match cs {
                                    CrossQuoteState::Loading {
                                        board_code: b,
                                        post_key: pk,
                                        ..
                                    }
                                    | CrossQuoteState::CloudflareChallenge {
                                        board_code: b,
                                        post_key: pk,
                                        ..
                                    } if b == &clean_board && arc_thread.find_post(*pk).is_some() => {
                                        Some((ck, *pk))
                                    }
                                    _ => None,
                                })
                                .collect();
                            for (ck, pk) in sibling_keys {
                                state.set_cross_quote_state(
                                    ck,
                                    CrossQuoteState::Resolved {
                                        board_code: clean_board.clone(),
                                        thread_no,
                                        post_key: pk,
                                    },
                                );
                            }
                            self.settings_state.sync_cookies(&self.cookie_store);
                        }
                    }
                    CrossQuoteFetchOutcome::CloudflareChallenge {
                        thread_no,
                        domain,
                        url,
                    } => {
                        self.settings_state.sync_cookies(&self.cookie_store);
                        if let Some(state) = tabs.get_mut(tab_id) {
                            state.set_cross_quote_state(
                                child_key,
                                CrossQuoteState::CloudflareChallenge {
                                    board_code: clean_board,
                                    thread_no,
                                    post_key,
                                    domain,
                                    url,
                                },
                            );
                        }
                    }
                    CrossQuoteFetchOutcome::NotFound => {
                        if !is_private {
                            self.repo.insert_public_negative_cross_post_for_site(
                                &site_id,
                                &clean_board,
                                raw_no,
                            );
                        }
                        if let Some(state) = tabs.get_mut(tab_id) {
                            if is_private {
                                state.insert_negative_cross_post(clean_board.clone(), raw_no);
                            }
                            state.set_cross_quote_state(
                                child_key,
                                CrossQuoteState::NotFound {
                                    board_code: clean_board,
                                    post_key,
                                },
                            );
                        }
                    }
                }
                PluginTask::none()
            }
            Message::CrossThreadRightClickResolved {
                source_tab_id,
                site_id,
                board_code,
                post_key,
                resolved_thread_no,
            } => {
                let clean_board = ChanRepository::clean_board(&board_code);
                let raw_no = crate::model::api::post::decode_archive_subpost_key(post_key)
                    .map(|(n, _)| n)
                    .unwrap_or(post_key);
                let is_private = self.is_tab_private(tabs, topo, source_tab_id);
                if let Some(t_no) = resolved_thread_no {
                    if !is_private {
                        self.repo.record_public_post_to_thread_for_site(
                            &site_id,
                            &clean_board,
                            raw_no,
                            t_no,
                        );
                    }
                    self.open_cross_thread_tab_for_site(
                        topo,
                        out,
                        Some(source_tab_id),
                        Some(site_id),
                        clean_board,
                        t_no,
                        Some(post_key),
                    )
                } else {
                    self.open_cross_thread_tab_for_site(
                        topo,
                        out,
                        Some(source_tab_id),
                        Some(site_id),
                        clean_board,
                        raw_no,
                        Some(post_key),
                    )
                }
            }
            Message::PreparedArchivePostThreadResolved {
                tab_id,
                board_code,
                post_no,
                resolved_thread_no,
                result,
            } => self.apply_archive_post_thread_resolved(
                tabs,
                topo,
                out,
                ArchivePostResolveSpec {
                    tab_id,
                    board_code: &board_code,
                    post_no,
                    resolved_thread_no,
                },
                result,
            ),
            Message::PreparedMergedLoaded {
                tab_id,
                expected_child_ids,
                phase,
                result,
            } => {
                let route_matches = match Self::tab_kind(topo, tab_id) {
                    Some(TabKind::Container) => {
                        let current_ids: Vec<TabId> = Self::collect_child_threads(topo, tab_id)
                            .into_iter()
                            .map(|c| c.tab_id)
                            .collect();
                        current_ids == expected_child_ids
                    }
                    None => {
                        self.is_refreshing = false;
                        false
                    }
                    _ => false,
                };
                if !route_matches {
                    return PluginTask::none();
                }
                let is_private = self.is_tab_private(tabs, topo, tab_id);
                let needs_catchup = phase.needs_remote_catchup() && result.is_ok();
                self.is_refreshing = needs_catchup;
                if let Ok(prepared) = result {
                    self.apply_merged_posts_loaded(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        Some(expected_child_ids),
                        phase,
                        prepared,
                    );
                }
                if needs_catchup {
                    return fetch_container_remote(
                        self.repo.scoped(is_private),
                        tab_id,
                        Self::collect_child_threads(topo, tab_id),
                    );
                }
                PluginTask::none()
            }
            Message::PreparedCatalogLoaded {
                tab_id,
                board_code,
                phase,
                result,
            } => {
                let route_matches = match Self::tab_kind(topo, tab_id) {
                    Some(TabKind::View(ChanRoute::Catalog {
                        board_code: ref cur_b,
                        ..
                    })) => {
                        ChanRepository::clean_board(cur_b)
                            == ChanRepository::clean_board(&board_code)
                    }
                    None => {
                        self.is_refreshing = false;
                        false
                    }
                    _ => false,
                };
                if !route_matches {
                    return PluginTask::none();
                }
                let needs_catchup = phase.needs_remote_catchup() && result.is_ok();
                self.is_refreshing = needs_catchup;
                match result {
                    Ok(prepared) => {
                        self.apply_catalog_threads_loaded(
                            tabs,
                            topo,
                            out,
                            tab_id,
                            Some(&board_code),
                            phase,
                            prepared,
                        );
                        self.settings_state.sync_cookies(&self.cookie_store);
                    }
                    Err(err_str) => {
                        let is_priv = self.is_tab_private(tabs, topo, tab_id);
                        let task_err = crate::model::api::ChanTaskError::from(err_str);
                        tabs.entry_or_default(tab_id, is_priv)
                            .ingest_route_load_error(&task_err);
                        self.settings_state.sync_cookies(&self.cookie_store);
                    }
                }
                if needs_catchup {
                    return fetch_catalog_remote(
                        self.scoped_repo_for_tab(tabs, topo, tab_id),
                        tab_id,
                        &board_code,
                    );
                }
                PluginTask::none()
            }
            Message::PreparedYouPostsLoaded {
                tab_id,
                expected_kind,
                expected_container_child_ids,
                mut per_site_board_you_posts,
            } => {
                let route_matches = match (Self::tab_kind(topo, tab_id), &expected_kind) {
                    (Some(TabKind::View(cur_route)), TabKind::View(exp_route)) => {
                        scry_runtime::PluginCore::routes_match(self, &cur_route, exp_route)
                    }
                    (Some(TabKind::Container), TabKind::Container) => {
                        let current_ids: Vec<TabId> = Self::collect_child_threads(topo, tab_id)
                            .into_iter()
                            .map(|c| c.tab_id)
                            .collect();
                        current_ids == expected_container_child_ids
                    }
                    _ => false,
                };
                if !route_matches {
                    return PluginTask::none();
                }
                if !self.is_tab_private(tabs, topo, tab_id) {
                    for ((sid, b), db_map) in &mut per_site_board_you_posts {
                        let cb = ChanRepository::clean_board(b);
                        if let Some(authoritative_ram) =
                            self.repo.get_public_board_you_posts_for_site(sid, &cb)
                        {
                            *db_map = authoritative_ram;
                        }
                    }
                }
                self.apply_prepared_site_board_you_posts(
                    tabs,
                    topo,
                    out,
                    tab_id,
                    Some(per_site_board_you_posts),
                );
                PluginTask::none()
            }
            Message::CatalogSortChanged(sort) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    {
                        let state = tabs.entry_or_default(id, is_private);
                        state.set_catalog_sort(sort);
                        state.focus_item(0);
                    }
                    self.ensure_focused_item_visible(tabs, topo, id);
                    out.scroll_intents.push(ScrollIntent {
                        tab_id: id,
                        scroller: StreamScrollerKind::Catalog,
                        op: ScrollOp::ScrollToY(0.0),
                    });
                }
                PluginTask::none()
            }
            Message::OpenCatalog { board_code } => {
                let clean_board = board_code.trim_matches('/').to_lowercase();
                if let Some(active_id) = topo.active_tab {
                    let (site_id, already_same_catalog) = match Self::tab_kind(topo, active_id) {
                        Some(TabKind::View(ref r @ ChanRoute::Board { .. })) => {
                            (self.route_site_id(r), false)
                        }
                        Some(TabKind::View(
                            ref r @ ChanRoute::Catalog {
                                board_code: ref cur_b,
                                ..
                            },
                        )) => {
                            let same = cur_b.eq_ignore_ascii_case(&clean_board);
                            (self.route_site_id(r), same)
                        }
                        _ => (self.settings.site_registry.default_site.clone(), false),
                    };
                    let new_title = self
                        .format_site_tab_title(&site_id, &format!("/{}/ - Catalog", clean_board));
                    let new_route = ChanRoute::Catalog {
                        board_code: clean_board,
                        site: site_id.as_str().to_string(),
                    };
                    let new_kind = TabKind::View(new_route.clone());
                    out.route_updates.push(RouteInPlaceUpdate {
                        tab_id: active_id,
                        route: new_route,
                        new_title: Some(new_title),
                        record_history: true,
                    });
                    if already_same_catalog {
                        self.switch_to_tab_kind(tabs, topo, out, active_id, &new_kind)
                    } else {
                        PluginTask::none()
                    }
                } else {
                    let site_id = self.settings.site_registry.default_site.clone();
                    let new_title = self
                        .format_site_tab_title(&site_id, &format!("/{}/ - Catalog", clean_board));
                    out.nav_actions.push((
                        None,
                        NavAction::OpenNew {
                            route: ChanRoute::Catalog {
                                board_code: clean_board,
                                site: site_id.as_str().to_string(),
                            },
                            title: new_title,
                        },
                    ));
                    PluginTask::none()
                }
            }
            Message::OpenArchive { board_code } => {
                let clean_board = board_code
                    .as_deref()
                    .map(|b| b.trim_matches('/').to_lowercase());
                let active_site = topo.active_tab.and_then(|id| topo.route(id)).and_then(|r| {
                    let sid = self.route_site_id(r);
                    (sid != self.settings.site_registry.default_site)
                        .then(|| sid.as_str().to_string())
                });
                let base_title = if let Some(ref b) = clean_board {
                    format!("/{}/ - Archive", b)
                } else {
                    "Local Archive".to_string()
                };
                let title = match &active_site {
                    Some(s) => format!("[{s}] {base_title}"),
                    None => base_title,
                };
                let replace_target = topo
                    .active_tab
                    .filter(|&id| Self::is_replaceable_blank(topo, id));
                out.nav_actions.push((
                    replace_target,
                    NavAction::OpenNew {
                        route: ChanRoute::Archive {
                            board_code: clean_board,
                            site: active_site,
                        },
                        title,
                    },
                ));
                PluginTask::none()
            }
            Message::ArchiveThreadsLoaded { tab_id, result } => {
                self.is_refreshing = false;
                match result {
                    Ok((threads, boards)) => {
                        let is_private = self.is_tab_private(tabs, topo, tab_id);
                        tabs.entry_or_default(tab_id, is_private)
                            .set_archive_loaded(threads, boards);
                    }
                    Err(e) => {
                        tracing::error!(tab_id, error = %e, "Failed to load archive threads");
                    }
                }
                PluginTask::none()
            }
            Message::ArchiveThreadsFilteredLoaded { tab_id, result } => {
                self.is_refreshing = false;
                match result {
                    Ok((threads, sites, boards)) => {
                        let is_private = self.is_tab_private(tabs, topo, tab_id);
                        tabs.entry_or_default(tab_id, is_private)
                            .set_archive_loaded_with_sites(threads, sites, boards);
                    }
                    Err(e) => {
                        tracing::error!(tab_id, error = %e, "Failed to load archive threads");
                    }
                }
                PluginTask::none()
            }
            Message::ArchiveRescanComplete { tab_id, result } => {
                self.is_refreshing = false;
                let is_private = self.is_tab_private(tabs, topo, tab_id);
                let state = tabs.entry_or_default(tab_id, is_private);
                match result {
                    Ok((report, threads, boards)) => {
                        state.complete_archive_scan(Ok((
                            threads,
                            boards,
                            format!(
                                "Scan complete: {} threads indexed in {:.2?}",
                                report.threads_found, report.duration
                            ),
                        )));
                    }
                    Err(e) => {
                        tracing::error!(tab_id, error = %e, "Archive rescan failed");
                        state.complete_archive_scan(Err(format!("Scan error: {}", e)));
                    }
                }
                PluginTask::none()
            }
            Message::ToggleArchiveThread(tab_id) => {
                self.toggle_archive_thread_on_tab(tabs, topo, out, tab_id)
            }
            Message::ArchiveThreadFullMedia(tab_id) => {
                self.archive_thread_full_media_on_tab(tabs, topo, out, tab_id)
            }
            Message::ThreadArchiveToggled {
                tab_id,
                board_code,
                thread_no,
                is_archived,
                is_fully_archived,
                trigger_full_media,
                result,
            } => {
                let is_private = self.is_tab_private(tabs, topo, tab_id);
                if is_private {
                    return PluginTask::none();
                }
                match result {
                    Ok(()) => {
                        let (should_dl_full, thread_opt) = {
                            let state = tabs.entry_or_default(tab_id, false);
                            let arch = state.archive_state_mut();
                            arch.is_archived = is_archived;
                            if is_archived {
                                arch.explicitly_unarchived = false;
                                if trigger_full_media && !is_fully_archived {
                                    arch.is_full_media_archived = true;
                                    arch.full_media_downloading = true;
                                } else {
                                    arch.finish_full_media_download(is_fully_archived);
                                }
                            } else {
                                arch.is_full_media_archived = false;
                                arch.full_media_downloading = false;
                                if self
                                    .effective_archive_settings()
                                    .retention_policy
                                    .archives_all_visited()
                                {
                                    arch.explicitly_unarchived = true;
                                }
                            }
                            let should_dl =
                                is_archived && trigger_full_media && !is_fully_archived;
                            (should_dl, state.thread_data().cloned())
                        };
                        if should_dl_full {
                            if let Some(thread) = thread_opt {
                                let tab_repo = self.scoped_repo_for_tab(tabs, topo, tab_id);
                                return crate::core::tasks::archive_thread_full_media_task(
                                    tab_repo,
                                    tab_id,
                                    &board_code,
                                    thread_no,
                                    thread,
                                );
                            } else {
                                tabs.entry_or_default(tab_id, false)
                                    .archive_state_mut()
                                    .finish_full_media_download(false);
                            }
                        }
                    }
                    Err(e) => {
                        tabs.entry_or_default(tab_id, false)
                            .set_full_media_downloading(false);
                        tracing::warn!(tab_id, board = %board_code, thread_no, error = %e, "Failed toggling thread archive state");
                    }
                }
                PluginTask::none()
            }
            Message::ThreadFullMediaArchived {
                tab_id,
                board_code,
                thread_no,
                result,
            } => {
                let is_private = self.is_tab_private(tabs, topo, tab_id);
                if is_private {
                    return PluginTask::none();
                }
                let state = tabs.entry_or_default(tab_id, false);
                match result {
                    Ok(outcome) => {
                        let arch = state.archive_state_mut();
                        arch.is_archived = true;
                        arch.explicitly_unarchived = false;
                        arch.finish_full_media_download(outcome.is_fully_archived);
                    }
                    Err(e) => {
                        state.archive_state_mut().finish_full_media_download(false);
                        tracing::warn!(tab_id, board = %board_code, thread_no, error = %e, "Failed archiving full thread media");
                    }
                }
                PluginTask::none()
            }
            Message::ArchiveRescanFilteredComplete { tab_id, result } => {
                self.is_refreshing = false;
                let is_private = self.is_tab_private(tabs, topo, tab_id);
                let state = tabs.entry_or_default(tab_id, is_private);
                match result {
                    Ok((report, threads, sites, boards)) => {
                        state.complete_archive_scan_with_sites(Ok((
                            threads,
                            sites,
                            boards,
                            format!(
                                "Scan complete: {} threads indexed in {:.2?}",
                                report.threads_found, report.duration
                            ),
                        )));
                    }
                    Err(e) => {
                        tracing::error!(tab_id, error = %e, "Archive rescan failed");
                        state.complete_archive_scan_with_sites(Err(format!("Scan error: {}", e)));
                    }
                }
                PluginTask::none()
            }
            Message::Catalog(cat_msg) => {
                self.handle_catalog_message(tabs, media, topo, out, cat_msg)
            }
            Message::Archive(archive_msg) => {
                self.handle_archive_message(tabs, topo, out, archive_msg)
            }
            Message::Board(board_msg) => {
                self.handle_board_message(tabs, media, topo, out, board_msg)
            }
            Message::PostStream(post_stream_msg) => {
                self.handle_post_stream_message(tabs, media, topo, out, post_stream_msg)
            }
            Message::QuickReply(qr_msg) => self.handle_quick_reply_message(tabs, topo, out, qr_msg),
            Message::QuickReplyForTab(tab_id, qr_msg) => {
                self.handle_quick_reply_message_for_tab(tabs, topo, out, Some(tab_id), qr_msg)
            }
            Message::CfClipboardRead {
                tab_id,
                cross_child_key,
                domain,
                text,
            } => {
                let Some(raw) = text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
                    return PluginTask::none();
                };
                self.sync_cookie_and_privacy_to_repo();
                let is_private = self.is_tab_private(tabs, topo, tab_id);
                let filter_specs = self.cookie_store.domain_specs_for_target(None);
                let (imported_count, extracted_ua) = self.cookie_store.import_raw_with_specs(
                    &raw,
                    Some(&domain),
                    &filter_specs,
                    is_private,
                );
                if !is_private && (imported_count > 0 || extracted_ua.is_some()) {
                    self.cookie_store.save_nonblocking(self.is_sandboxed());
                }
                self.settings_state.sync_cookies(&self.cookie_store);
                if let Some(st) = tabs.get_mut(tab_id) {
                    st.invalidate_all_layouts();
                }
                if imported_count > 0 || extracted_ua.is_some() {
                    return self.trigger_cf_retry(tabs, topo, out, tab_id, cross_child_key);
                }
                PluginTask::none()
            }
            Message::CfBrowserCookiesImported {
                tab_id,
                cross_child_key,
                report,
            } => {
                let is_private = self.is_tab_private(tabs, topo, tab_id);
                let filter_specs = self.cookie_store.domain_specs_for_target(None);
                let filtered = report.batch.filtered_to_specs(&filter_specs);
                let imported_count = self
                    .cookie_store
                    .shared()
                    .apply_import_batch_with_privacy(&filtered, is_private);
                if !is_private && imported_count > 0 {
                    self.cookie_store.save_nonblocking(self.is_sandboxed());
                }
                self.settings_state.sync_cookies(&self.cookie_store);
                if let Some(st) = tabs.get_mut(tab_id) {
                    st.invalidate_all_layouts();
                }
                if imported_count > 0 {
                    return self.trigger_cf_retry(tabs, topo, out, tab_id, cross_child_key);
                }
                PluginTask::none()
            }
            Message::SettingsDomainClipboardRead { domain, text } => {
                let Some(raw) = text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
                    out.settings_status = Some(scry_runtime::SettingsStatus::Error(
                        "Clipboard does not contain cookie text, headers, or cURL command."
                            .to_string(),
                    ));
                    return PluginTask::none();
                };
                self.sync_cookie_and_privacy_to_repo();
                let (imported_count, extracted_ua) =
                    self.cookie_store.import_for_domain(&raw, Some(&domain));
                if imported_count > 0 || extracted_ua.is_some() {
                    self.cookie_store.save_nonblocking(self.is_sandboxed());
                    self.settings_state.sync_cookies(&self.cookie_store);
                    out.settings_status = Some(scry_runtime::SettingsStatus::Success(format!(
                        "Imported {imported_count} cookie(s) for {domain}."
                    )));
                } else {
                    out.settings_status = Some(scry_runtime::SettingsStatus::Error(format!(
                        "No matching cookies found in clipboard for {domain}."
                    )));
                }
                PluginTask::none()
            }
            Message::SettingsBrowserCookiesImported { domain, report } => {
                let filter_specs = self.cookie_store.domain_specs_for_target(Some(&domain));
                let filtered = report.batch.filtered_to_specs(&filter_specs);
                let imported_count = self.cookie_store.shared().apply_import_batch(&filtered);
                if imported_count > 0 {
                    self.cookie_store.save_nonblocking(self.is_sandboxed());
                    self.settings_state.sync_cookies(&self.cookie_store);
                    out.settings_status = Some(scry_runtime::SettingsStatus::Success(format!(
                        "Imported {imported_count} cookie(s) for {domain} from local browser profiles."
                    )));
                } else {
                    out.settings_status = Some(scry_runtime::SettingsStatus::Error(format!(
                        "No matching cookies found for {domain} in local browser profiles."
                    )));
                }
                PluginTask::none()
            }
        }
    }

    pub(crate) fn handle_catalog_message(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        media: &mut MediaStore,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        msg: CatalogMessage,
    ) -> PluginTask<Message> {
        match msg {
            CatalogMessage::OpenThread {
                board_code,
                thread_no,
                title,
            } => {
                if self.current_modifiers.ctrl {
                    self.open_child_thread_tab_in_background(topo, out, board_code, thread_no, title)
                } else {
                    self.open_child_thread_tab(topo, out, board_code, thread_no, title)
                }
            }
            CatalogMessage::OpenThreadBackground {
                board_code,
                thread_no,
                title,
            } => self.open_child_thread_tab_in_background(topo, out, board_code, thread_no, title),
            CatalogMessage::SortChanged(sort) => {
                self.update_inner(tabs, media, topo, out, Message::CatalogSortChanged(sort))
            }
            CatalogMessage::FilterChanged(query) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    {
                        let state = tabs.entry_or_default(id, is_private);
                        state.set_search_filter(query);
                        state.focus_item(0);
                    }
                    self.ensure_focused_item_visible(tabs, topo, id);
                }
                PluginTask::none()
            }
            CatalogMessage::ThreadFocused(idx) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private).focus_item(idx);
                }
                PluginTask::none()
            }
            CatalogMessage::Refresh => self.manual_refresh_active_tab(tabs, topo, out),
            CatalogMessage::BackToBoard => {
                if let Some((
                    active_id,
                    TabKind::View(
                        ref cur_route @ ChanRoute::Catalog {
                            ref board_code, ..
                        },
                    ),
                )) = Self::active_tab_kind(topo)
                {
                    let site_id = self.route_site_id(cur_route);
                    let clean_board = board_code.trim_matches('/').to_lowercase();
                    let new_title = self
                        .format_site_tab_title(&site_id, &format!("/{}/ - Board", clean_board));
                    let new_route = ChanRoute::Board {
                        board_code: clean_board,
                        page: 1,
                        site: site_id.as_str().to_string(),
                    };
                    out.route_updates.push(RouteInPlaceUpdate {
                        tab_id: active_id,
                        route: new_route,
                        new_title: Some(new_title),
                        record_history: true,
                    });
                }
                PluginTask::none()
            }
            CatalogMessage::ToggleQuickReply => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(ChanCommand::ToggleQuickReply),
            ),
        }
    }

    pub(crate) fn handle_archive_message(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        msg: ArchiveMessage,
    ) -> PluginTask<Message> {
        match msg {
            ArchiveMessage::OpenThread {
                board_code,
                thread_no,
                title,
            } => {
                if self.current_modifiers.ctrl {
                    self.open_child_thread_tab_in_background(topo, out, board_code, thread_no, title)
                } else {
                    self.open_child_thread_tab(topo, out, board_code, thread_no, title)
                }
            }
            ArchiveMessage::OpenThreadOnSite {
                site,
                board_code,
                thread_no,
                title,
            } => {
                let site_id = self.settings.site_registry.site_for_route_str(&site).id.clone();
                if self.current_modifiers.ctrl {
                    self.open_child_thread_tab_in_background_from_site(
                        topo.active_tab,
                        site_id,
                        out,
                        board_code,
                        thread_no,
                        title,
                    )
                } else {
                    self.open_child_thread_tab_from_site(
                        topo.active_tab,
                        site_id,
                        out,
                        board_code,
                        thread_no,
                        title,
                    )
                }
            }
            ArchiveMessage::OpenThreadBackground {
                board_code,
                thread_no,
                title,
            } => self.open_child_thread_tab_in_background(topo, out, board_code, thread_no, title),
            ArchiveMessage::OpenThreadBackgroundOnSite {
                site,
                board_code,
                thread_no,
                title,
            } => {
                let site_id = self.settings.site_registry.site_for_route_str(&site).id.clone();
                self.open_child_thread_tab_in_background_from_site(
                    topo.active_tab,
                    site_id,
                    out,
                    board_code,
                    thread_no,
                    title,
                )
            }
            ArchiveMessage::DeleteThread {
                board_code,
                thread_no,
            } => {
                self.repo.evict_public_thread(&board_code, thread_no);
                let active_archive_tab = if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .remove_archived_thread_record(
                            &board_code,
                            thread_no,
                            format!("Deleted /{}/#{} and local files", board_code, thread_no),
                        );
                    match Self::tab_kind(topo, id) {
                        Some(TabKind::View(ChanRoute::Archive {
                            board_code: ref bf,
                            site: ref sf,
                        })) => Some((
                            id,
                            sf.clone(),
                            bf.as_ref().map(|b| b.trim_start_matches('/').to_string()),
                        )),
                        _ => None,
                    }
                } else {
                    None
                };
                delete_archived_thread_for_site_task(
                    self.repo.maintenance(),
                    active_archive_tab,
                    None,
                    board_code,
                    thread_no,
                )
            }
            ArchiveMessage::DeleteThreadForSite {
                site,
                board_code,
                thread_no,
            } => {
                let site_id = self.settings.site_registry.site_for_route_str(&site).id.clone();
                self.repo
                    .evict_public_thread_for_site(&site_id, &board_code, thread_no);
                let active_archive_tab = if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .remove_archived_thread_record_for_site(
                            Some(site_id.as_str()),
                            &board_code,
                            thread_no,
                            format!(
                                "Deleted {}:/{}/#{} and local files",
                                site_id.as_str(),
                                board_code,
                                thread_no
                            ),
                        );
                    match Self::tab_kind(topo, id) {
                        Some(TabKind::View(ChanRoute::Archive {
                            board_code: ref bf,
                            site: ref sf,
                        })) => Some((
                            id,
                            sf.clone(),
                            bf.as_ref().map(|b| b.trim_start_matches('/').to_string()),
                        )),
                        _ => None,
                    }
                } else {
                    None
                };
                delete_archived_thread_for_site_task(
                    self.repo.maintenance(),
                    active_archive_tab,
                    Some(site_id.as_str().to_string()),
                    board_code,
                    thread_no,
                )
            }
            ArchiveMessage::FilterChanged(q) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private).set_search_filter(q);
                }
                PluginTask::none()
            }
            ArchiveMessage::ToggleFullMediaOnly => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .toggle_archive_full_media_only();
                }
                PluginTask::none()
            }
            ArchiveMessage::ToggleSitePicker => {
                if let Some(id) = topo.active_tab {
                    let current_site = match Self::tab_kind(topo, id) {
                        Some(TabKind::View(ChanRoute::Archive { site, .. })) => site,
                        _ => None,
                    };
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .toggle_archive_site_picker(current_site.as_deref());
                }
                PluginTask::none()
            }
            ArchiveMessage::CloseSitePicker => {
                if let Some(id) = topo.active_tab
                    && let Some(state) = tabs.get_mut(id)
                {
                    state.close_archive_site_picker();
                }
                PluginTask::none()
            }
            ArchiveMessage::SiteSelected(selected) => {
                let site = if selected == "All Sites" || selected == "All" || selected.trim().is_empty()
                {
                    None
                } else {
                    Some(selected.trim().to_string())
                };
                if let Some(id) = topo.active_tab {
                    let (current_site, current_board) = match Self::tab_kind(topo, id) {
                        Some(TabKind::View(ChanRoute::Archive { board_code, site })) => (
                            site.filter(|s| !s.trim().is_empty()),
                            board_code.map(|b| b.trim_start_matches('/').to_lowercase()),
                        ),
                        _ => (None, None),
                    };
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let already_loaded = {
                        let state = tabs.entry_or_default(id, is_private);
                        state.close_archive_site_picker();
                        current_site == site && state.archive_threads().is_some()
                    };
                    if already_loaded {
                        return PluginTask::none();
                    }
                    let base_title = if let Some(ref b) = current_board {
                        format!("/{}/ - Archive", b)
                    } else {
                        "Local Archive".to_string()
                    };
                    let new_title = match &site {
                        Some(s) => format!("[{s}] {base_title}"),
                        None => base_title,
                    };
                    let new_route = ChanRoute::Archive {
                        board_code: current_board.clone(),
                        site: site.clone(),
                    };
                    out.route_updates.push(RouteInPlaceUpdate {
                        tab_id: id,
                        route: new_route,
                        new_title: Some(new_title),
                        record_history: true,
                    });
                    out.scroll_intents.push(ScrollIntent {
                        tab_id: id,
                        scroller: StreamScrollerKind::Archive,
                        op: ScrollOp::ScrollToY(0.0),
                    });
                    if current_site == site {
                        self.is_refreshing = true;
                        return fetch_archive_threads_filtered(
                            self.repo.maintenance(),
                            id,
                            site,
                            current_board,
                        );
                    }
                }
                PluginTask::none()
            }
            ArchiveMessage::ToggleBoardPicker => {
                if let Some(id) = topo.active_tab {
                    let current_board = match Self::tab_kind(topo, id) {
                        Some(TabKind::View(ChanRoute::Archive { board_code, .. })) => board_code
                            .as_ref()
                            .map(|b| b.trim_start_matches('/').to_string()),
                        _ => None,
                    };
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .toggle_archive_board_picker(current_board.as_deref());
                }
                PluginTask::none()
            }
            ArchiveMessage::CloseBoardPicker => {
                if let Some(id) = topo.active_tab
                    && let Some(state) = tabs.get_mut(id)
                {
                    state.close_archive_board_picker();
                }
                PluginTask::none()
            }
            ArchiveMessage::BoardSelected(selected) => {
                let board_code = if selected == "All Boards" || selected == "All" {
                    None
                } else {
                    Some(selected.trim_start_matches('/').to_lowercase())
                };
                if let Some(id) = topo.active_tab {
                    let (current_site, current_board) = match Self::tab_kind(topo, id) {
                        Some(TabKind::View(ChanRoute::Archive { board_code, site })) => (
                            site.filter(|s| !s.trim().is_empty()),
                            board_code
                                .as_ref()
                                .map(|b| b.trim_start_matches('/').to_lowercase()),
                        ),
                        _ => (None, None),
                    };
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let already_loaded = {
                        let state = tabs.entry_or_default(id, is_private);
                        state.close_archive_board_picker();
                        current_board == board_code && state.archive_threads().is_some()
                    };
                    if already_loaded {
                        return PluginTask::none();
                    }
                    let base_title = if let Some(ref b) = board_code {
                        format!("/{}/ - Archive", b)
                    } else {
                        "Local Archive".to_string()
                    };
                    let new_title = match &current_site {
                        Some(s) => format!("[{s}] {base_title}"),
                        None => base_title,
                    };
                    let new_route = ChanRoute::Archive {
                        board_code: board_code.clone(),
                        site: current_site.clone(),
                    };
                    out.route_updates.push(RouteInPlaceUpdate {
                        tab_id: id,
                        route: new_route,
                        new_title: Some(new_title),
                        record_history: true,
                    });
                    out.scroll_intents.push(ScrollIntent {
                        tab_id: id,
                        scroller: StreamScrollerKind::Archive,
                        op: ScrollOp::ScrollToY(0.0),
                    });
                    if current_board == board_code {
                        self.is_refreshing = true;
                        return fetch_archive_threads_filtered(
                            self.repo.maintenance(),
                            id,
                            current_site,
                            board_code,
                        );
                    }
                }
                PluginTask::none()
            }
            ArchiveMessage::RescanArchive => {
                if let Some(id) = topo.active_tab {
                    let (site, board_code) = match Self::tab_kind(topo, id) {
                        Some(TabKind::View(ChanRoute::Archive { board_code, site })) => {
                            (site, board_code)
                        }
                        _ => (None, None),
                    };
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .begin_archive_scan("Scanning archive directory...".to_string());
                    return rescan_archive_filtered_task(
                        self.repo.maintenance(),
                        id,
                        site,
                        board_code,
                        false,
                    );
                }
                PluginTask::none()
            }
            ArchiveMessage::RebuildDatabase => {
                if let Some(id) = topo.active_tab {
                    let (site, board_code) = match Self::tab_kind(topo, id) {
                        Some(TabKind::View(ChanRoute::Archive { board_code, site })) => {
                            (site, board_code)
                        }
                        _ => (None, None),
                    };
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .begin_archive_scan("Rebuilding archive database...".to_string());
                    return rescan_archive_filtered_task(
                        self.repo.maintenance(),
                        id,
                        site,
                        board_code,
                        true,
                    );
                }
                PluginTask::none()
            }
            ArchiveMessage::ThreadFocused(idx) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private).focus_item(idx);
                }
                PluginTask::none()
            }
            ArchiveMessage::ToggleExpandMedia(thread_no) => {
                if let Some((id, tab_kind)) = Self::active_tab_kind(topo) {
                    return self.toggle_media_at_path(
                        tabs,
                        topo,
                        id,
                        &tab_kind,
                        vec![thread_no],
                        false,
                    );
                }
                PluginTask::none()
            }
            ArchiveMessage::ToggleZoomMedia(thread_no) => {
                if let Some((id, tab_kind)) = Self::active_tab_kind(topo) {
                    return self.toggle_media_zoom_at_path(
                        tabs,
                        topo,
                        id,
                        &tab_kind,
                        vec![thread_no],
                        false,
                    );
                }
                PluginTask::none()
            }
            ArchiveMessage::ToggleExpandComment(thread_no) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private)
                        .toggle_comment_expansion(thread_no);
                }
                PluginTask::none()
            }
            ArchiveMessage::Scrolled(vp) => {
                if let Some(id) = topo.active_tab {
                    let active_kind = Self::tab_kind(topo, id);
                    let font_scale = self.settings.effective_post_font_scale();
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let realign_tr = {
                        let state = tabs.entry_or_default(id, is_private);
                        let new_content_h = if vp.content_height > 0.0 {
                            vp.content_height
                        } else {
                            state.content_height()
                        };
                        if state.pending_scroll_realign().is_none()
                            && state.stream().is_within_scroll_deadband(
                                vp.scroll_y,
                                vp.viewport_width,
                                vp.viewport_height,
                                new_content_h,
                            )
                        {
                            return PluginTask::none();
                        }
                        let info = state.record_scrolled_viewport(
                            vp.scroll_y,
                            vp.viewport_y,
                            vp.viewport_width,
                            vp.viewport_height,
                            new_content_h,
                            vp.suppress_focus_clamp,
                        );
                        let tr = active_kind.as_ref().and_then(|kind| {
                            state.resolve_scroll_realign_after_hydration(kind, !info.suppress_clamp)
                        });
                        if !info.suppress_clamp
                            && !info.y_unchanged
                            && tr.is_none()
                            && state.pending_scroll_realign().is_none()
                        {
                            if let Some(resolved_idx) = vp.clamped_focused_idx {
                                state.focus_item(resolved_idx);
                            } else {
                                let raw_bounds_opt = state.archive_threads().and_then(|records| {
                                    let filtered: Vec<(usize, &crate::model::db::ArchivedThreadRecord)> =
                                        records
                                            .iter()
                                            .enumerate()
                                            .filter(|(_, r)| {
                                                state.is_archive_record_visible_in_view(r)
                                            })
                                            .collect();
                                    if filtered.is_empty() {
                                        return None;
                                    }
                                    let mut raw_bounds = Vec::with_capacity(filtered.len());
                                    let mut cursor = 12.0f32;
                                    for &(orig_i, rec) in &filtered {
                                        let h = fast_archive_card_height_estimate(rec, font_scale);
                                        let top = cursor;
                                        let bottom = cursor + h;
                                        raw_bounds.push((orig_i, top, bottom));
                                        cursor = bottom + 12.0;
                                    }
                                    Some((raw_bounds, cursor.max(1.0)))
                                });
                                if let Some((raw_bounds, raw_total_h)) = raw_bounds_opt {
                                    state.clamp_focus_to_bounds(&raw_bounds, raw_total_h);
                                }
                            }
                        }
                        tr
                    };
                    if let (Some(kind), Some(tr)) = (active_kind, realign_tr) {
                        return self.apply_session_transition(tabs, topo, out, &kind, tr);
                    }
                }
                PluginTask::none()
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_board_page_loaded(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        board_code: Option<&str>,
        phase: IngestionPhase,
        prepared: crate::core::message::PreparedBoardData,
    ) {
        if let Some(b_code) = board_code {
            self.apply_prepared_single_board_you_posts(
                tabs,
                topo,
                out,
                tab_id,
                b_code,
                prepared.board_you_posts,
            );
        } else {
            self.apply_prepared_single_board_you_posts(tabs, topo, out, tab_id, "", None);
        }
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let scroll_y = {
            let state = tabs.entry_or_default(tab_id, is_private);
            let preserve_scroll = phase.is_cached_disk() || state.board_data().is_some();
            state.set_board_data(Some(prepared.page));
            state.set_last_refreshed_unix(prepared.refreshed_at_unix);
            if preserve_scroll {
                state.scroll_y()
            } else {
                state.set_scroll_y(0.0);
                0.0
            }
        };
        self.ensure_focused_item_visible(tabs, topo, tab_id);
        out.scroll_intents.push(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Board,
            op: ScrollOp::ScrollToY(scroll_y),
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_catalog_threads_loaded(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        board_code: Option<&str>,
        phase: IngestionPhase,
        prepared: crate::core::message::PreparedCatalogData,
    ) {
        if let Some(b_code) = board_code {
            self.apply_prepared_single_board_you_posts(
                tabs,
                topo,
                out,
                tab_id,
                b_code,
                prepared.board_you_posts,
            );
        } else {
            self.apply_prepared_single_board_you_posts(tabs, topo, out, tab_id, "", None);
        }
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let scroll_y = {
            let state = tabs.entry_or_default(tab_id, is_private);
            let preserve_scroll = phase.is_cached_disk() || state.catalog_data().is_some();
            state.set_catalog_data(Some(prepared.threads));
            state.set_last_refreshed_unix(prepared.refreshed_at_unix);
            if preserve_scroll {
                state.scroll_y()
            } else {
                state.set_scroll_y(0.0);
                0.0
            }
        };
        self.ensure_focused_item_visible(tabs, topo, tab_id);
        out.scroll_intents.push(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Catalog,
            op: ScrollOp::ScrollToY(scroll_y),
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_merged_posts_loaded(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        expected_child_ids: Option<Vec<TabId>>,
        phase: IngestionPhase,
        prepared: crate::core::message::PreparedMergedData,
    ) {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        if !is_private {
            for (site_id, b_code, t_no, arc_t) in &prepared.public_threads {
                self.repo
                    .index_public_thread_for_site(site_id, b_code, *t_no, arc_t);
            }
        }
        self.apply_prepared_site_board_you_posts(
            tabs,
            topo,
            out,
            tab_id,
            prepared.per_site_board_you_posts,
        );
        let scroll_y = {
            let state = tabs.entry_or_default(tab_id, is_private);
            if let Some(ids) = expected_child_ids {
                state.set_merged_container_thread_ids(ids);
            }
            state.set_merged_posts(prepared.posts);
            state.scroll_y()
        };
        if phase.is_cached_disk() && topo.active_tab == Some(tab_id) {
            out.scroll_intents.push(ScrollIntent {
                tab_id,
                scroller: StreamScrollerKind::Container,
                op: ScrollOp::ScrollToY(scroll_y),
            });
        }
    }

    fn apply_archive_post_thread_resolved(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        spec: ArchivePostResolveSpec<'_>,
        result: Result<
            crate::core::message::PreparedThreadData,
            crate::core::message::PreparedThreadError,
        >,
    ) -> PluginTask<Message> {
        let tab_id = spec.tab_id;
        let post_no = spec.post_no;
        let resolved_thread_no = spec.resolved_thread_no;
        let clean_b = ChanRepository::clean_board(spec.board_code);
        let site_id = self.tab_site_id(topo, Some(tab_id));
        let lookup_key = (site_id.clone(), clean_b.clone(), post_no);
        let route_matches = match Self::tab_kind(topo, tab_id) {
            Some(TabKind::View(ChanRoute::Thread {
                board_code: ref cur_b,
                thread_no: cur_t,
                ..
            })) => {
                ChanRepository::clean_board(cur_b) == clean_b
                    && (cur_t == post_no || cur_t == resolved_thread_no)
            }
            None => {
                self.is_refreshing = false;
                false
            }
            _ => false,
        };
        if !route_matches {
            self.pending_route_target_posts.remove(&lookup_key);
            return PluginTask::none();
        }

        let is_private = self.is_tab_private(tabs, topo, tab_id);
        let target_post = self
            .pending_route_target_posts
            .remove(&lookup_key)
            .unwrap_or(post_no);
        if resolved_thread_no == post_no
            && result
                .as_ref()
                .is_err_and(|e| e.error.is_cloudflare_challenge())
        {
            self.pending_post_url_lookups.insert(lookup_key.clone());
            self.pending_route_target_posts
                .insert(lookup_key, target_post);
        }
        {
            let st = tabs.entry_or_default(tab_id, is_private);
            st.set_show_archive_subposts(self.settings.show_archive_subposts);
            st.set_pending_target_post(Some(target_post));
        }
        let current_route_thread_no = match Self::tab_kind(topo, tab_id) {
            Some(TabKind::View(ChanRoute::Thread { thread_no, .. })) => thread_no,
            _ => post_no,
        };
        if resolved_thread_no != post_no {
            let base_title = match &result {
                Ok(prep) => prep.thread.default_tab_title(&clean_b, resolved_thread_no),
                Err(_) => format!("/{clean_b}/ - #{resolved_thread_no}"),
            };
            let new_title = self.format_site_tab_title(&site_id, &base_title);
            tabs.entry_or_default(tab_id, is_private)
                .set_last_auto_thread_title(Some(new_title.clone()));
            out.route_updates.push(RouteInPlaceUpdate {
                tab_id,
                route: ChanRoute::Thread {
                    board_code: clean_b.clone(),
                    thread_no: resolved_thread_no,
                    title: String::new(),
                    site: site_id.as_str().to_string(),
                },
                new_title: Some(new_title),
                record_history: false,
            });
        }
        self.apply_prepared_thread_fetch_result(
            tabs,
            topo,
            out,
            post_stream::PreparedThreadLoad {
                tab_id,
                expected_route: Some((clean_b.as_str(), current_route_thread_no)),
                actual_thread_no_override: Some(resolved_thread_no),
                phase: IngestionPhase::RemoteSynced,
                result,
                is_auto_update: false,
            },
        )
    }
}

struct ArchivePostResolveSpec<'a> {
    tab_id: TabId,
    board_code: &'a str,
    post_no: u64,
    resolved_thread_no: u64,
}
