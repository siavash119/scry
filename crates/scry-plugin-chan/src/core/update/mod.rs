pub(crate) mod board;
pub(crate) mod commands;
pub(crate) mod media;
pub(crate) mod navigation;
pub(crate) mod post_stream;
pub(crate) mod quick_reply;
pub(crate) mod search;
pub(crate) mod settings;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use scry_core::{MediaKey, NavAction, PluginTabStore};
use scry_plugin_sdk::{
    MediaStore, PluginTask, RouteInPlaceUpdate, ScrollIntent, ScrollOp, StreamScrollerKind,
};

use crate::core::message::{CatalogMessage, IngestionPhase, Message};
use crate::core::tasks::{fetch_board_remote, fetch_catalog_remote, fetch_container_remote};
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
                    let mut parent_opt = topo.tab_parent(tab_id);
                    while let Some(pid) = parent_opt {
                        if topo.is_container(pid) {
                            let p_priv = self.is_tab_private(tabs, topo, pid);
                            tabs.entry_or_default(pid, p_priv)
                                .background_refresh_mut()
                                .add_started(1);
                        }
                        parent_opt = topo.tab_parent(pid);
                    }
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
            Message::SoundpostPlaybackResult {
                tab_id,
                post_no: _,
                media_key,
                result,
            } => {
                if media_key.is_some() {
                    self.repo.maintenance().invalidate_negative_caches();
                }
                if let Err(err) = result {
                    out.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::warning(err.to_string()),
                        Some(Duration::from_secs(4)),
                    );
                }
                PluginTask::none()
            }
            Message::FourChanBoardFlagsLoaded(flags_map) => {
                self.fourchan_boards_loading = false;
                if !flags_map.is_empty() {
                    self.fourchan_board_flags = flags_map;
                }
                PluginTask::none()
            }
            Message::ExtraFlagListLoaded { depth, options } => {
                if self.settings_state.extra_flags_loading_level == Some(depth) {
                    self.settings_state.extra_flags_loading_level = None;
                }
                if self.settings_state.extra_flags_level_options.len() <= depth {
                    self.settings_state
                        .extra_flags_level_options
                        .resize(depth + 1, Vec::new());
                }
                if let Some(slot) = self.settings_state.extra_flags_level_options.get_mut(depth) {
                    *slot = options;
                }
                PluginTask::none()
            }
            Message::ExtraFlagSubmitResult { tab_id, result } => {
                if let Err(err) = result {
                    out.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::warning(format!("Extra Flag: {err}")),
                        Some(Duration::from_secs(4)),
                    );
                }
                PluginTask::none()
            }
            Message::ExtraFlagPngDownloaded {
                key,
                ok: _,
                not_found,
            } => {
                if not_found && let MediaKey::Disk(ref p) = key {
                    self.extra_flags_png_404
                        .insert(p.to_string_lossy().to_string());
                }
                PluginTask::none()
            }
            Message::ExtraFlagsLoaded {
                site_id,
                board_code,
                entries,
                queried_post_nos,
                ok,
            } => {
                if !self.settings.extra_flags_enabled {
                    return PluginTask::none();
                }
                if !ok {
                    self.extra_flags_backoff
                        .record_failure(std::time::Instant::now());
                    for pno in queried_post_nos {
                        self.extra_flags_queried
                            .remove(&(site_id.clone(), board_code.clone(), pno));
                    }
                    return PluginTask::none();
                }
                self.extra_flags_backoff.record_success();
                for (pno, _) in &entries {
                    self.extra_flags_queried
                        .insert((site_id.clone(), board_code.clone(), *pno), None);
                }
                // Persist resolved ExtraFlags to archive.db for offline archived threads.
                let db_rows: Vec<(u64, String)> = entries
                    .iter()
                    .map(|(pno, chain)| {
                        (*pno, crate::model::extra_flags::join_region_chain(chain))
                    })
                    .collect();
                if !db_rows.is_empty() {
                    self.repo
                        .maintenance()
                        .upsert_extra_flags(&site_id, &board_code, &db_rows);
                }
                self.apply_extra_flags_to_live_tabs(tabs, topo, &site_id, &board_code, &entries)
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
                    if let Some(exp_path) = state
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
                tab_id,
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
                    out.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::success("Copied media"),
                        Some(std::time::Duration::from_secs(2)),
                    );
                } else {
                    out.push_tab_toast(
                        tab_id,
                        scry_core::TabToast::error("Failed to copy media"),
                        Some(std::time::Duration::from_secs(3)),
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
                    if let Some(state) = tabs.get_mut(tab_id) {
                        state.manual_refresh_mut().clear();
                    }
                    return PluginTask::none();
                }
                let needs_catchup = phase.needs_remote_catchup() && result.is_ok();
                self.is_refreshing = needs_catchup;
                if !needs_catchup
                    && let Some(state) = tabs.get_mut(tab_id)
                {
                    state.manual_refresh_mut().clear();
                }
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
                        let ef_task = self.schedule_extra_flags_for_tab(tabs, topo, tab_id);
                        let embed_task =
                            self.schedule_autoload_link_embeds_for_tab(tabs, topo, tab_id);
                        if needs_catchup {
                            return PluginTask::batch(vec![
                                ef_task,
                                embed_task,
                                fetch_board_remote(
                                    self.scoped_repo_for_tab(tabs, topo, tab_id),
                                    tab_id,
                                    &board_code,
                                    page,
                                ),
                            ]);
                        }
                        return PluginTask::batch(vec![ef_task, embed_task]);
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
            } => {
                let main_task = self.apply_prepared_thread_fetch_result(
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
                );
                let ef_task = self.schedule_extra_flags_for_tab(tabs, topo, tab_id);
                let embed_task = self.schedule_autoload_link_embeds_for_tab(tabs, topo, tab_id);
                PluginTask::batch(vec![main_task, ef_task, embed_task])
            }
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
                    if let Some(state) = tabs.get_mut(tab_id) {
                        state.manual_refresh_mut().clear();
                    }
                    return PluginTask::none();
                }
                let is_private = self.is_tab_private(tabs, topo, tab_id);
                let needs_catchup = phase.needs_remote_catchup() && result.is_ok();
                self.is_refreshing = needs_catchup;
                if !needs_catchup
                    && let Some(state) = tabs.get_mut(tab_id)
                {
                    state.manual_refresh_mut().clear();
                }
                let mut tasks = Vec::new();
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
                    tasks.push(self.schedule_extra_flags_for_tab(tabs, topo, tab_id));
                    tasks.push(self.schedule_autoload_link_embeds_for_tab(tabs, topo, tab_id));
                }
                if needs_catchup {
                    tasks.push(fetch_container_remote(
                        self.repo.scoped(is_private),
                        tab_id,
                        Self::collect_child_threads(topo, tab_id),
                    ));
                }
                PluginTask::batch(tasks)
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
                    if let Some(state) = tabs.get_mut(tab_id) {
                        state.manual_refresh_mut().clear();
                    }
                    return PluginTask::none();
                }
                let needs_catchup = phase.needs_remote_catchup() && result.is_ok();
                self.is_refreshing = needs_catchup;
                if !needs_catchup
                    && let Some(state) = tabs.get_mut(tab_id)
                {
                    state.manual_refresh_mut().clear();
                }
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
                        scry_plugin_sdk::PluginCore::routes_match(self, &cur_route, exp_route)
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
                    if let Some(state) = tabs.get_mut(tab_id) {
                        state.manual_refresh_mut().clear();
                    }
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
                        if is_archived {
                            let msg = if trigger_full_media && !is_fully_archived {
                                "Archiving thread with full media..."
                            } else {
                                "Archived thread"
                            };
                            out.push_tab_toast(
                                tab_id,
                                scry_core::TabToast::success(msg),
                                Some(std::time::Duration::from_secs(2)),
                            );
                        } else {
                            out.push_tab_toast(
                                tab_id,
                                scry_core::TabToast::info("Unarchived thread"),
                                Some(std::time::Duration::from_secs(2)),
                            );
                        }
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
                if !state.archive_state().is_archived {
                    return PluginTask::none();
                }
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
            Message::Catalog(cat_msg) => {
                self.handle_catalog_message(tabs, media, topo, out, cat_msg)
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
                    out.settings_status = Some(scry_plugin_sdk::SettingsStatus::Error(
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
                    out.settings_status = Some(scry_plugin_sdk::SettingsStatus::Success(format!(
                        "Imported {imported_count} cookie(s) for {domain}."
                    )));
                } else {
                    out.settings_status = Some(scry_plugin_sdk::SettingsStatus::Error(format!(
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
                    out.settings_status = Some(scry_plugin_sdk::SettingsStatus::Success(format!(
                        "Imported {imported_count} cookie(s) for {domain} from local browser profiles."
                    )));
                } else {
                    out.settings_status = Some(scry_plugin_sdk::SettingsStatus::Error(format!(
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
                if self.current_modifiers.command() {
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
            CatalogMessage::Scrolled {
                tab_id,
                scroll_y,
                cols: _,
                viewport_width,
                viewport_height,
            } => {
                let is_private = self.is_tab_private(tabs, topo, tab_id);
                let state = tabs.entry_or_default(tab_id, is_private);
                let _ = state.record_scrolled_viewport(
                    scroll_y,
                    0.0,
                    viewport_width,
                    viewport_height,
                    state.content_height(),
                    true,
                );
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

    /// Spawns a cookie-less `flag_list.txt` fetch for the cascading Settings region picker at `depth`.
    pub(crate) fn spawn_load_extra_flags_level(&mut self, depth: usize) -> PluginTask<Message> {
        let prefix: Vec<String> = self
            .settings
            .extra_flags_region
            .iter()
            .take(depth)
            .cloned()
            .collect();
        self.settings_state.extra_flags_loading_level = Some(depth);
        let assets_base = self.settings.extra_flags_assets_base.clone();
        let cache_dir = self.extra_flags_cache_dir.clone();
        let is_sandboxed = self.is_sandboxed();
        let proxy_policy = self.repo.proxy_policy();
        PluginTask::perform(
            async move {
                crate::model::repository::ScopedChanRepo::fetch_extra_flag_list_with_proxy(
                    &assets_base,
                    &cache_dir,
                    &prefix,
                    is_sandboxed,
                    &proxy_policy,
                )
                .await
                .unwrap_or_default()
            },
            move |options| Message::ExtraFlagListLoaded { depth, options },
        )
    }

    /// Schedules background `LinkEmbed` resolution for visible posts when global
    /// `link_embed_mode == AutoLoad` on a non-private tab.
    ///
    /// Always respects `LinkEmbedMode::effective_for_privacy(is_private)`: `PrivateTab`s are
    /// downgraded to `ClickToLoad` and NEVER auto-fetch embeds.
    pub(crate) fn schedule_autoload_link_embeds_for_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> PluginTask<Message> {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        self.schedule_autoload_link_embeds_for_tab_with_privacy(tabs, tab_id, is_private)
    }

    pub(crate) fn schedule_autoload_link_embeds_for_tab_with_privacy(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        tab_id: TabId,
        is_private: bool,
    ) -> PluginTask<Message> {
        if self.link_embed_mode.effective_for_privacy(is_private)
            != scry_core::LinkEmbedMode::AutoLoad
        {
            return PluginTask::none();
        }
        let Some(state) = tabs.get_mut(tab_id) else {
            return PluginTask::none();
        };
        let mut to_fetch: Vec<(scry_core::LinkEmbedKey, u64)> = Vec::new();
        let mut seen = std::collections::HashSet::new();

        // Inspect visible window of posts (cap initial batch to 24 unique embeds).
        let mut post_comments: Vec<(u64, String)> = Vec::new();
        if let Some(thread) = state.thread_data() {
            let vp_h = state.stream().viewport_height.max(600.0);
            let range = scry_core::visible_stream_hint_range(
                state.stream(),
                thread.posts.len(),
                vp_h,
                140.0,
            );
            for post in &thread.posts[range] {
                if let Some(clean) = post.clean_com() {
                    post_comments.push((post.no, clean));
                }
            }
        } else if !state.merged_posts().is_empty() {
            let vp_h = state.stream().viewport_height.max(600.0);
            let range = scry_core::visible_stream_hint_range(
                state.stream(),
                state.merged_posts().len(),
                vp_h,
                140.0,
            );
            for item in &state.merged_posts()[range] {
                if let Some(clean) = item.post.clean_com() {
                    post_comments.push((item.post.no, clean));
                }
            }
        } else if let Some(bp) = state.board_data() {
            for th in bp.threads.iter().take(12) {
                for post in &th.posts {
                    if let Some(clean) = post.clean_com() {
                        post_comments.push((post.no, clean));
                    }
                }
            }
        }

        for (post_no, clean) in post_comments {
            for (key, _raw) in scry_core::extract_embed_keys_from_text(&clean) {
                let ck = key.cache_key();
                if !seen.insert(ck) {
                    continue;
                }
                if state.link_embed_state(&key).is_some() {
                    continue;
                }
                if let Some(cached) = self.link_embed_service.peek_cached(&key, is_private) {
                    state.set_link_embed_state(
                        &key,
                        scry_core::LinkEmbedState::loaded(cached),
                        post_no,
                    );
                    continue;
                }
                state.set_link_embed_state(&key, scry_core::LinkEmbedState::Loading, post_no);
                to_fetch.push((key, post_no));
                if to_fetch.len() >= 24 {
                    break;
                }
            }
            if to_fetch.len() >= 24 {
                break;
            }
        }

        if to_fetch.is_empty() {
            return PluginTask::none();
        }

        let proxy = self.repo.proxy_policy();
        let tasks: Vec<PluginTask<Message>> = to_fetch
            .into_iter()
            .map(|(key, post_no)| {
                let svc = self.link_embed_service.clone();
                let proxy = proxy.clone();
                let req_key = key.clone();
                PluginTask::perform(
                    async move {
                        svc.resolve_with_priority(
                            &req_key,
                            is_private,
                            &proxy,
                            scry_plugin_sdk::RequestPriority::Background,
                        )
                        .await
                    },
                    move |result| {
                        Message::PostStream(
                            crate::core::message::PostStreamMessage::LinkEmbedResolved {
                                tab_id,
                                key,
                                is_private,
                                post_no,
                                result,
                            },
                        )
                    },
                )
            })
            .collect();
        PluginTask::batch(tasks)
    }

    /// Hydrates persisted `archive.db` ExtraFlags for `tab_id` and schedules a cookie-less batch
    /// `get_flags_api2.php` query for unanswered / fresh (`< 60s`) geo-flag posts on 4chan
    /// `/int/`, `/sp/`, `/pol/`, `/bant/` (never in `PrivateTab`s).
    pub(crate) fn schedule_extra_flags_for_tab(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        tab_id: TabId,
    ) -> PluginTask<Message> {
        use crate::model::extra_flags::{
            EXTRA_FLAGS_REQUERY_WINDOW_SECS, is_extra_flags_supported_board,
        };

        if !self.settings.extra_flags_enabled || self.is_tab_private(tabs, topo, tab_id) {
            return PluginTask::none();
        }
        // Collect (site_id, board_code) -> Vec<(post_no, post_time)> across Thread, Board, or Merged Container.
        let mut by_board: HashMap<(String, String), Vec<(u64, u64)>> = HashMap::new();
        if let Some(route) = topo.route(tab_id) {
            if let ChanRoute::Thread {
                site, board_code, ..
            }
            | ChanRoute::Board {
                site, board_code, ..
            } = route
            {
                let clean_b = ChanRepository::clean_board(board_code);
                if is_extra_flags_supported_board(site, &clean_b)
                    && let Some(state) = tabs.get(tab_id)
                {
                    let entry = by_board.entry((site.clone(), clean_b)).or_default();
                    if let Some(thread) = state.thread_data() {
                        for p in &thread.posts {
                            if p.country_name.as_deref().is_some_and(|c| !c.is_empty()) {
                                entry.push((p.no, p.time));
                            }
                        }
                    }
                    if let Some(bp) = state.board_data() {
                        for t in &bp.threads {
                            for p in &t.posts {
                                if p.country_name.as_deref().is_some_and(|c| !c.is_empty()) {
                                    entry.push((p.no, p.time));
                                }
                            }
                        }
                    }
                }
            }
        } else if Self::tab_kind(topo, tab_id) == Some(TabKind::Container)
            && let Some(state) = tabs.get(tab_id)
        {
            for item in state.merged_posts() {
                let clean_b = ChanRepository::clean_board(&item.board_code);
                if is_extra_flags_supported_board(item.site_id.as_str(), &clean_b)
                    && item
                        .post
                        .country_name
                        .as_deref()
                        .is_some_and(|c| !c.is_empty())
                {
                    by_board
                        .entry((item.site_id.as_str().to_string(), clean_b))
                        .or_default()
                        .push((item.post.no, item.post.time));
                }
            }
        }
        if by_board.is_empty() {
            return PluginTask::none();
        }

        let mut tasks = Vec::new();
        let now_inst = std::time::Instant::now();
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        for ((site_id, board_code), post_nos_and_times) in by_board {
            if post_nos_and_times.is_empty() {
                continue;
            }
            let all_nos: Vec<u64> = post_nos_and_times.iter().map(|(no, _)| *no).collect();
            let db_cached = self
                .repo
                .maintenance()
                .get_extra_flags_for_posts(&site_id, &board_code, &all_nos);
            if !db_cached.is_empty() {
                let db_entries: Vec<(u64, Vec<String>)> = db_cached.into_iter().collect();
                for (pno, _) in &db_entries {
                    self.extra_flags_queried
                        .insert((site_id.clone(), board_code.clone(), *pno), None);
                }
                tasks.push(self.apply_extra_flags_to_live_tabs(
                    tabs,
                    topo,
                    &site_id,
                    &board_code,
                    &db_entries,
                ));
            }

            if !self.extra_flags_backoff.can_request(now_inst) {
                continue;
            }

            let mut to_query = Vec::new();
            for (pno, ptime) in post_nos_and_times {
                let key = (site_id.clone(), board_code.clone(), pno);
                let age_secs = now_unix.saturating_sub(ptime);
                match self.extra_flags_queried.get(&key) {
                    None => {
                        to_query.push(pno);
                        let next_marker =
                            (age_secs < EXTRA_FLAGS_REQUERY_WINDOW_SECS).then_some(ptime);
                        self.extra_flags_queried.insert(key, next_marker);
                    }
                    Some(Some(prev_time)) => {
                        if now_unix.saturating_sub(*prev_time) < EXTRA_FLAGS_REQUERY_WINDOW_SECS {
                            to_query.push(pno);
                        }
                        self.extra_flags_queried.insert(key, None);
                    }
                    Some(None) => {}
                }
            }

            if !to_query.is_empty() {
                let api_base = self.settings.extra_flags_api_base.clone();
                let s_clone = site_id.clone();
                let b_for_req = board_code.clone();
                let b_clone = board_code.clone();
                let q_clone = to_query.clone();
                let is_sandboxed = self.is_sandboxed();
                let proxy_policy = self.repo.proxy_policy();
                tasks.push(PluginTask::perform(
                    async move {
                        crate::model::repository::ScopedChanRepo::fetch_extra_flags_batch_with_proxy(
                            &api_base,
                            &b_for_req,
                            &q_clone,
                            is_sandboxed,
                            &proxy_policy,
                        )
                        .await
                    },
                    move |res| match res {
                        Ok(entries) => Message::ExtraFlagsLoaded {
                            site_id: s_clone,
                            board_code: b_clone,
                            entries,
                            queried_post_nos: to_query,
                            ok: true,
                        },
                        Err(_) => Message::ExtraFlagsLoaded {
                            site_id: s_clone,
                            board_code: b_clone,
                            entries: Vec::new(),
                            queried_post_nos: to_query,
                            ok: false,
                        },
                    },
                ));
            }
        }

        PluginTask::batch(tasks)
    }

    /// Applies resolved ExtraFlag region chains onto matching posts in live non-private tabs and
    /// spawns cookie-less PNG downloads for any uncached flag icons.
    pub(crate) fn apply_extra_flags_to_live_tabs(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        site_id: &str,
        board_code: &str,
        entries: &[(u64, Vec<String>)],
    ) -> PluginTask<Message> {
        use crate::model::extra_flags::local_flag_png_path;

        if entries.is_empty() {
            return PluginTask::none();
        }
        let map: HashMap<u64, &Vec<String>> = entries.iter().map(|(no, ch)| (*no, ch)).collect();
        let mut needed_pngs: Vec<(String, Vec<String>, usize, PathBuf)> = Vec::new();
        let mut seen_paths = std::collections::HashSet::new();

        let tab_ids: Vec<TabId> = tabs.iter_live().map(|(id, _)| id).collect();
        for tid in tab_ids {
            if self.is_tab_private(tabs, topo, tid) {
                continue;
            }
            let is_container = Self::tab_kind(topo, tid) == Some(TabKind::Container);
            let matches_board = if is_container {
                true
            } else if let Some(
                ChanRoute::Thread {
                    site,
                    board_code: bc,
                    ..
                }
                | ChanRoute::Board {
                    site,
                    board_code: bc,
                    ..
                },
            ) = topo.route(tid)
            {
                (site.is_empty() || site.eq_ignore_ascii_case(site_id))
                    && ChanRepository::clean_board(bc).eq_ignore_ascii_case(board_code)
            } else {
                false
            };
            if !matches_board {
                continue;
            }
            if let Some(state) = tabs.get_mut(tid) {
                let mut mutated = false;
                let mut collect_for_post = |p: &mut crate::model::api::Post| {
                    if let Some(chain) = map.get(&p.no)
                        && let Some(cname) = p.country_name.as_deref().filter(|s| !s.is_empty())
                    {
                        if p.extra_flag_regions != **chain {
                            p.extra_flag_regions = (*chain).clone();
                            mutated = true;
                        }
                        for lvl in 0..chain.len() {
                            if let Some(local_p) = local_flag_png_path(
                                &self.extra_flags_cache_dir,
                                cname,
                                chain,
                                lvl,
                            ) {
                                let key_str = local_p.to_string_lossy().to_string();
                                if !local_p.is_file()
                                    && !self.extra_flags_png_404.contains(&key_str)
                                    && seen_paths.insert(key_str)
                                {
                                    needed_pngs.push((
                                        cname.to_string(),
                                        (*chain).clone(),
                                        lvl,
                                        local_p,
                                    ));
                                }
                            }
                        }
                    }
                };
                if let Some(thread) = state.thread_data_mut() {
                    for p in &mut thread.posts {
                        collect_for_post(p);
                    }
                }
                if let Some(bp) = state.board_data_mut() {
                    for t in &mut bp.threads {
                        for p in &mut t.posts {
                            collect_for_post(p);
                        }
                    }
                }
                if let Some(merged) = state.merged_posts_mut() {
                    for item in merged.iter_mut() {
                        if (item.site_id.as_str().is_empty()
                            || item.site_id.as_str().eq_ignore_ascii_case(site_id))
                            && ChanRepository::clean_board(&item.board_code)
                                .eq_ignore_ascii_case(board_code)
                        {
                            collect_for_post(&mut item.post);
                        }
                    }
                }
                if mutated {
                    state.bump_stream_items_epoch();
                }
            }
        }

        let assets_base = self.settings.extra_flags_assets_base.clone();
        let cache_dir = self.extra_flags_cache_dir.clone();
        let is_sandboxed = self.is_sandboxed();
        let proxy_policy = self.repo.proxy_policy();
        let tasks: Vec<_> = needed_pngs
            .into_iter()
            .map(|(cname, chain, lvl, local_p)| {
                let ab = assets_base.clone();
                let cd = cache_dir.clone();
                let pp = proxy_policy.clone();
                PluginTask::perform(
                    async move {
                        match crate::model::repository::ScopedChanRepo::fetch_extra_flag_png_with_proxy(
                            &ab,
                            &cd,
                            &cname,
                            &chain,
                            lvl,
                            is_sandboxed,
                            &pp,
                        )
                        .await
                        {
                            Ok(Some(_)) => (MediaKey::Disk(local_p), true, false),
                            Ok(None) => (MediaKey::Disk(local_p), false, true),
                            Err(_) => (MediaKey::Disk(local_p), false, false),
                        }
                    },
                    |(key, ok, not_found)| Message::ExtraFlagPngDownloaded { key, ok, not_found },
                )
            })
            .collect();
        PluginTask::batch(tasks)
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
        let load_task = self.apply_prepared_thread_fetch_result(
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
        );
        let ef_task = self.schedule_extra_flags_for_tab(tabs, topo, tab_id);
        let embed_task = self.schedule_autoload_link_embeds_for_tab(tabs, topo, tab_id);
        PluginTask::batch([load_task, ef_task, embed_task])
    }
}

struct ArchivePostResolveSpec<'a> {
    tab_id: TabId,
    board_code: &'a str,
    post_no: u64,
    resolved_thread_no: u64,
}
