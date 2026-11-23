pub(crate) mod board;
pub(crate) mod commands;
pub(crate) mod media;
pub(crate) mod navigation;
pub(crate) mod post_stream;
pub(crate) mod quick_reply;
pub(crate) mod search;
pub(crate) mod settings;

use std::time::{Duration, Instant};

use bough_core::{NavAction, PluginTabStore};
use bough_runtime::{
    MediaStore, PluginTask, RouteInPlaceUpdate, ScrollIntent, ScrollOp, StreamScrollerKind,
};

use crate::core::geometry::fast_archive_card_height_estimate;
use crate::core::message::{ArchiveMessage, CatalogMessage, Message};
use crate::core::tasks::{
    fetch_archive_threads, fetch_thread_auto_update, rescan_archive_task,
};
use crate::core::{ChanCore, ChanOutcome, ChanTopology, TabSession, ViewSyncHint};
use crate::model::api::CatalogExt;
use crate::model::archive_store::ArchiveStore;
use crate::model::command::AppCommand;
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
                    let state = tabs.entry_or_default(tab_id, is_private);
                    if !state.is_auto_update_due(global_default, interval_secs, now) {
                        continue;
                    }
                    state.reset_refresh_timer();
                    state.set_is_auto_updating(true);
                    let existing_in_ram = state.thread_data().cloned();
                    let client = self.client.for_tab(is_private);
                    let store = (!is_private).then(|| self.archive.clone());
                    tasks.push(fetch_thread_auto_update(
                        client,
                        store,
                        existing_in_ram,
                        tab_id,
                        &board_code,
                        thread_no,
                        crate::model::api::RequestPriority::Background,
                    ));
                }

                PluginTask::batch(tasks)
            }
            Message::MediaDownloadTick => {
                self.archive.invalidate_negative_caches();
                let _ = self.client.take_media_updated();
                PluginTask::none()
            }
            Message::GifLoaded { key, animation } => {
                if let Ok(anim) = animation {
                    let is_private = key.is_ephemeral();
                    media.insert_gif(key.clone(), anim, is_private);
                    self.push_view_hint(ViewSyncHint::SyncGif(key));
                    self.push_view_hint(ViewSyncHint::InvalidateAllExpandedMediaLayouts);
                }
                PluginTask::none()
            }
            Message::ThreadAutoUpdated { tab_id, result, .. } => {
                self.apply_thread_fetch_result(tabs, topo, out, tab_id, result, true)
            }
            Message::OriginalMediaDownloaded {
                tab_id,
                post_no,
                result,
            } => {
                self.archive.invalidate_negative_caches();
                if result.is_err() {
                    let is_private = self.is_tab_private(tabs, topo, tab_id);
                    let matches_key = |p: &crate::model::api::post::Post| {
                        p.stream_key() == post_no || (p.subnum == 0 && p.no == post_no)
                    };
                    let is_archive_backed =
                        |ext_src: Option<&String>, p: &crate::model::api::post::Post| {
                            ext_src.is_some()
                                || p.archive_media_url.is_some()
                                || p.archive_thumb_url.is_some()
                        };

                    if !is_private {
                        for th_arc in self.public_cross_threads.values_mut() {
                            if th_arc.posts.iter().any(|p| {
                                matches_key(p)
                                    && is_archive_backed(th_arc.external_archive_source.as_ref(), p)
                            }) {
                                let th_mut = std::sync::Arc::make_mut(th_arc);
                                let ext_src = th_mut.external_archive_source.clone();
                                for p in &mut th_mut.posts {
                                    if matches_key(p) && is_archive_backed(ext_src.as_ref(), p) {
                                        p.archive_media_unavailable = true;
                                    }
                                }
                            }
                        }
                    }

                    if let Some(state) = tabs.get_mut(tab_id) {
                        let mut changed_any = false;
                        if let Some(td) = state.thread_data_mut() {
                            let ext_src = td.external_archive_source.clone();
                            for p in &mut td.posts {
                                if matches_key(p) && is_archive_backed(ext_src.as_ref(), p) {
                                    p.archive_media_unavailable = true;
                                    changed_any = true;
                                }
                            }
                        }
                        for th_arc in state.cross_threads.values_mut() {
                            if th_arc.posts.iter().any(|p| {
                                matches_key(p)
                                    && is_archive_backed(th_arc.external_archive_source.as_ref(), p)
                            }) {
                                let th_mut = std::sync::Arc::make_mut(th_arc);
                                let ext_src = th_mut.external_archive_source.clone();
                                for p in &mut th_mut.posts {
                                    if matches_key(p) && is_archive_backed(ext_src.as_ref(), p) {
                                        p.archive_media_unavailable = true;
                                        changed_any = true;
                                    }
                                }
                            }
                        }

                        if changed_any {
                            let cross_keys: Vec<u64> = state
                                .cross_quote_states
                                .iter()
                                .filter_map(|(&ck, cs)| {
                                    let raw_ck_post =
                                        crate::model::api::post::decode_archive_subpost_key(
                                            cs.post_key(),
                                        )
                                        .map(|(n, _)| n)
                                        .unwrap_or(cs.post_key());
                                    (cs.post_key() == post_no || raw_ck_post == post_no)
                                        .then_some(ck)
                                })
                                .collect();
                            state.retain_media_paths(|p| {
                                p.last()
                                    .is_none_or(|&tip| tip != post_no && !cross_keys.contains(&tip))
                            });
                            state.bump_body_pool_clear_epoch();
                            self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
                        }
                    }
                }
                if let Some(state) = tabs.get(tab_id) {
                    if state.archive_threads().is_some() {
                        self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
                    } else {
                        self.push_view_hint(ViewSyncHint::InvalidateTabPostLayout {
                            tab_id,
                            post_no,
                        });
                        if state
                            .expanded_media_paths()
                            .iter()
                            .any(|p| p.len() > 1)
                        {
                            self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
                        }
                    }
                }
                if let Ok(key) = &result {
                    media.invalidate_handle(key.clone());
                    if key
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("gif"))
                    {
                        let _ = media.ensure_gif(key.clone());
                        self.push_view_hint(ViewSyncHint::SyncGif(key.clone()));
                    }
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
                                .and_then(|ts| ts.get(state.focused_idx).or_else(|| ts.first()))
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
                                        .cross_quote_states
                                        .get(&last_k)
                                        .is_some_and(|cs| cs.post_key() == post_no)
                            })
                        })
                    {
                        let matches_pending_check = match &state.stream.pending_post_layout_check {
                            Some(bough_core::StreamPostLayoutCheck::ExpandedMedia {
                                item_key,
                                sub_key,
                                is_expanded: true,
                                ..
                            }) => {
                                let pending_path =
                                    sub_key.clone().unwrap_or_else(|| vec![*item_key]);
                                pending_path == exp_path
                            }
                            _ => false,
                        };
                        if state.is_focused_media_path(&tab_kind, &exp_path, &self.compiled_filters)
                            || matches_pending_check
                        {
                            state.set_pending_media_check(exp_path);
                        }
                    }
                }
                PluginTask::none()
            }
            Message::CopyMediaReady {
                result,
                clipboard_payload,
                ..
            } => {
                self.archive.invalidate_negative_caches();
                if let Ok(key) = &result {
                    media.invalidate_handle(key.clone());
                    if key
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("gif"))
                    {
                        let _ = media.ensure_gif(key.clone());
                        self.push_view_hint(ViewSyncHint::SyncGif(key.clone()));
                    }
                }
                if let Some(payload) = clipboard_payload {
                    self.last_clipboard_payload = Some(payload.clone());
                    out.clipboard_write = Some(payload);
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
            Message::BoardLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(mut data) = result {
                    for thread in &mut data.threads {
                        thread.warm_index();
                    }
                    let board_opt = match Self::tab_kind(topo, tab_id) {
                        Some(TabKind::View(ChanRoute::Board { board_code, .. })) => {
                            if let Some(store) = self.archive_for_tab(tabs, topo, tab_id) {
                                for thread in &data.threads {
                                    for post in &thread.posts {
                                        if post.has_file() {
                                            let _ = store.resolve_board_thumbnail(&board_code, post);
                                        }
                                    }
                                }
                            }
                            Some(board_code)
                        }
                        _ => None,
                    };
                    let is_private = self.is_tab_private(tabs, topo, tab_id);
                    let board_you_posts = board_opt
                        .as_deref()
                        .filter(|_| !is_private)
                        .map(|b| {
                            let clean_b = ArchiveStore::clean_board(b);
                            self.public_board_you_posts
                                .get(&clean_b)
                                .cloned()
                                .unwrap_or_else(|| self.archive.get_user_posts_for_board(&clean_b))
                        });
                    self.apply_board_page_loaded(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        board_opt.as_deref(),
                        crate::core::message::PreparedBoardData {
                            page: data,
                            board_you_posts,
                        },
                    );
                }
                PluginTask::none()
            }
            Message::PreparedBoardLoaded {
                tab_id,
                board_code,
                page,
                result,
            } => {
                let route_matches = match Self::tab_kind(topo, tab_id) {
                    Some(TabKind::View(ChanRoute::Board {
                        board_code: ref cur_b,
                        page: cur_page,
                        ..
                    })) => {
                        ArchiveStore::clean_board(cur_b) == ArchiveStore::clean_board(&board_code)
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
                self.is_refreshing = false;
                if let Ok(prepared) = result {
                    self.apply_board_page_loaded(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        Some(&board_code),
                        prepared,
                    );
                }
                PluginTask::none()
            }
            Message::ThreadLoaded { tab_id, result } => {
                self.apply_thread_fetch_result(tabs, topo, out, tab_id, result, false)
            }
            Message::PreparedThreadLoaded {
                tab_id,
                board_code,
                thread_no,
                is_auto_update,
                result,
            } => self.apply_prepared_thread_fetch_result(
                tabs,
                topo,
                out,
                post_stream::PreparedThreadLoad {
                    tab_id,
                    expected_route: Some((&board_code, thread_no)),
                    actual_thread_no_override: None,
                    result,
                    is_auto_update,
                },
            ),
            Message::CrossQuoteResolved {
                tab_id,
                child_key,
                board_code,
                post_key,
                outcome,
            } => {
                use crate::core::message::CrossQuoteFetchOutcome;
                use crate::model::api::post::decode_archive_subpost_key;
                use crate::model::session::CrossQuoteState;

                let is_private = self.is_tab_private(tabs, topo, tab_id);
                let clean_board = ArchiveStore::clean_board(&board_code);
                let raw_no = decode_archive_subpost_key(post_key)
                    .map(|(n, _)| n)
                    .unwrap_or(post_key);

                match outcome {
                    CrossQuoteFetchOutcome::Resolved {
                        thread_no,
                        thread,
                        board_you_posts,
                    } => {
                        let arc_thread = std::sync::Arc::new(thread);
                        if !is_private {
                            self.index_public_thread(&clean_board, thread_no, &arc_thread);
                            self.public_board_you_posts
                                .insert(clean_board.clone(), board_you_posts.clone());
                        }
                        if let Some(state) = tabs.get_mut(tab_id)
                            && state.cross_quote_states.contains_key(&child_key)
                        {
                            if !is_private {
                                let mut single = std::collections::HashMap::with_capacity(1);
                                single.insert(clean_board.clone(), board_you_posts);
                                state.merge_background_you_posts(single);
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
                            // Also resolve any sibling Loading or CloudflareChallenge cross-quotes in this tab that belong to the newly fetched thread
                            let sibling_keys: Vec<(u64, u64)> = state
                                .cross_quote_states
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
                            self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                            self.push_view_hint(ViewSyncHint::RebuildComments {
                                tab_id,
                                is_private,
                            });
                            self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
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
                            self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                            self.push_view_hint(ViewSyncHint::RebuildComments {
                                tab_id,
                                is_private,
                            });
                            self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
                        }
                    }
                    CrossQuoteFetchOutcome::NotFound => {
                        if !is_private {
                            self.public_negative_cross_posts
                                .insert((clean_board.clone(), raw_no));
                        }
                        if let Some(state) = tabs.get_mut(tab_id) {
                            if is_private {
                                state
                                    .negative_cross_posts
                                    .insert((clean_board.clone(), raw_no));
                            }
                            state.set_cross_quote_state(
                                child_key,
                                CrossQuoteState::NotFound {
                                    board_code: clean_board,
                                    post_key,
                                },
                            );
                            self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                            self.push_view_hint(ViewSyncHint::RebuildComments {
                                tab_id,
                                is_private,
                            });
                            self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
                        }
                    }
                }
                PluginTask::none()
            }
            Message::CrossThreadRightClickResolved {
                source_tab_id,
                board_code,
                post_key,
                resolved_thread_no,
            } => {
                let clean_board = ArchiveStore::clean_board(&board_code);
                let raw_no = crate::model::api::post::decode_archive_subpost_key(post_key)
                    .map(|(n, _)| n)
                    .unwrap_or(post_key);
                let is_private = self.is_tab_private(tabs, topo, source_tab_id);
                if let Some(t_no) = resolved_thread_no {
                    if !is_private {
                        self.public_post_to_thread
                            .insert((clean_board.clone(), raw_no), t_no);
                    }
                    self.open_cross_thread_tab_from(
                        topo,
                        out,
                        Some(source_tab_id),
                        clean_board,
                        t_no,
                        Some(post_key),
                    )
                } else {
                    self.open_cross_thread_tab_from(
                        topo,
                        out,
                        Some(source_tab_id),
                        clean_board,
                        raw_no,
                        Some(post_key),
                    )
                }
            }
            Message::ArchivePostThreadResolved {
                tab_id,
                board_code,
                post_no,
                resolved_thread_no,
                result,
            } => {
                let prepared = self.prepare_legacy_thread_result(
                    tabs,
                    topo,
                    tab_id,
                    Some((&board_code, resolved_thread_no)),
                    result,
                );
                self.apply_archive_post_thread_resolved(
                    tabs,
                    topo,
                    out,
                    ArchivePostResolveSpec {
                        tab_id,
                        board_code: &board_code,
                        post_no,
                        resolved_thread_no,
                        enforce_route_guard: false,
                    },
                    prepared,
                )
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
                    enforce_route_guard: true,
                },
                result,
            ),
            Message::MergedLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(posts) = result {
                    let is_private = self.is_tab_private(tabs, topo, tab_id);
                    let per_board_you_posts = (!is_private).then(|| {
                        let mut per_board = std::collections::HashMap::new();
                        for item in &posts {
                            let cb = ArchiveStore::clean_board(&item.board_code);
                            if !cb.is_empty() && !per_board.contains_key(&cb) {
                                let bm = self
                                    .public_board_you_posts
                                    .get(&cb)
                                    .cloned()
                                    .unwrap_or_else(|| self.archive.get_user_posts_for_board(&cb));
                                per_board.insert(cb, bm);
                            }
                        }
                        for child in Self::collect_child_threads(topo, tab_id) {
                            if child.is_private {
                                continue;
                            }
                            let cb = ArchiveStore::clean_board(&child.board_code);
                            if !cb.is_empty() && !per_board.contains_key(&cb) {
                                let bm = self
                                    .public_board_you_posts
                                    .get(&cb)
                                    .cloned()
                                    .unwrap_or_else(|| self.archive.get_user_posts_for_board(&cb));
                                per_board.insert(cb, bm);
                            }
                        }
                        per_board
                    });
                    self.apply_merged_posts_loaded(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        None,
                        crate::core::message::PreparedMergedData {
                            posts,
                            public_threads: Vec::new(),
                            per_board_you_posts,
                        },
                    );
                }
                PluginTask::none()
            }
            Message::PreparedMergedLoaded {
                tab_id,
                expected_child_ids,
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
                self.is_refreshing = false;
                if let Ok(prepared) = result {
                    self.apply_merged_posts_loaded(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        Some(expected_child_ids),
                        prepared,
                    );
                }
                PluginTask::none()
            }
            Message::CatalogLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(catalog) = result {
                    let all_threads: Vec<_> = CatalogExt::all_threads(catalog.as_slice())
                        .into_iter()
                        .cloned()
                        .collect();
                    let board_opt = match Self::tab_kind(topo, tab_id) {
                        Some(TabKind::View(ChanRoute::Catalog { board_code, .. })) => {
                            if let Some(store) = self.archive_for_tab(tabs, topo, tab_id) {
                                let clean_board = ArchiveStore::clean_board(&board_code);
                                for ct in &all_threads {
                                    store.probe_catalog_thumbnail(&clean_board, ct);
                                }
                            }
                            Some(board_code)
                        }
                        _ => None,
                    };
                    let is_private = self.is_tab_private(tabs, topo, tab_id);
                    let board_you_posts = board_opt
                        .as_deref()
                        .filter(|_| !is_private)
                        .map(|b| {
                            let clean_b = ArchiveStore::clean_board(b);
                            self.public_board_you_posts
                                .get(&clean_b)
                                .cloned()
                                .unwrap_or_else(|| self.archive.get_user_posts_for_board(&clean_b))
                        });
                    self.apply_catalog_threads_loaded(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        board_opt.as_deref(),
                        crate::core::message::PreparedCatalogData {
                            threads: all_threads,
                            board_you_posts,
                        },
                    );
                }
                PluginTask::none()
            }
            Message::PreparedCatalogLoaded {
                tab_id,
                board_code,
                result,
            } => {
                let route_matches = match Self::tab_kind(topo, tab_id) {
                    Some(TabKind::View(ChanRoute::Catalog {
                        board_code: ref cur_b,
                        ..
                    })) => {
                        ArchiveStore::clean_board(cur_b) == ArchiveStore::clean_board(&board_code)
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
                self.is_refreshing = false;
                if let Ok(prepared) = result {
                    self.apply_catalog_threads_loaded(
                        tabs,
                        topo,
                        out,
                        tab_id,
                        Some(&board_code),
                        prepared,
                    );
                }
                PluginTask::none()
            }
            Message::PreparedYouPostsLoaded {
                tab_id,
                expected_kind,
                expected_container_child_ids,
                mut per_board_you_posts,
            } => {
                let route_matches = match (Self::tab_kind(topo, tab_id), &expected_kind) {
                    (Some(TabKind::View(cur_route)), TabKind::View(exp_route)) => {
                        bough_runtime::PluginCore::routes_match(self, &cur_route, exp_route)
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
                    for (b, db_map) in &mut per_board_you_posts {
                        let cb = ArchiveStore::clean_board(b);
                        if let Some(authoritative_ram) = self.public_board_you_posts.get(&cb) {
                            *db_map = authoritative_ram.clone();
                        }
                    }
                }
                self.apply_prepared_multi_board_you_posts(
                    tabs,
                    topo,
                    out,
                    tab_id,
                    Some(per_board_you_posts),
                );
                PluginTask::none()
            }
            Message::CatalogSortChanged(sort) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    {
                        let state = tabs.entry_or_default(id, is_private);
                        state.set_catalog_sort(sort);
                        state.focused_idx = 0;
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
                    let (site, already_same_catalog) = match Self::tab_kind(topo, active_id) {
                        Some(TabKind::View(ChanRoute::Board { site, .. })) => (site, false),
                        Some(TabKind::View(ChanRoute::Catalog {
                            board_code: cur_b,
                            site,
                        })) => {
                            let same = cur_b.eq_ignore_ascii_case(&clean_board);
                            (site, same)
                        }
                        _ => (self.settings.site.name.clone(), false),
                    };
                    let new_title = format!("/{}/ - Catalog", clean_board);
                    let new_route = ChanRoute::Catalog {
                        board_code: clean_board,
                        site,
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
                    let new_title = format!("/{}/ - Catalog", clean_board);
                    out.nav_actions.push((
                        None,
                        NavAction::OpenNew {
                            route: ChanRoute::Catalog {
                                board_code: clean_board,
                                site: self.settings.site.name.clone(),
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
                let title = if let Some(ref b) = clean_board {
                    format!("/{}/ - Archive", b)
                } else {
                    "Local Archive".to_string()
                };
                let replace_target = topo
                    .active_tab
                    .filter(|&id| Self::is_replaceable_blank(topo, id));
                out.nav_actions.push((
                    replace_target,
                    NavAction::OpenNew {
                        route: ChanRoute::Archive {
                            board_code: clean_board,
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
                        let state = tabs.entry_or_default(tab_id, is_private);
                        {
                            let arch = state.archive_session_mut();
                            arch.threads = Some(threads);
                            arch.boards = boards;
                        }
                        state.bump_body_pool_clear_epoch();
                        self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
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
                state.archive_session_mut().is_scanning = false;
                match result {
                    Ok((report, threads, boards)) => {
                        {
                            let arch = state.archive_session_mut();
                            arch.threads = Some(threads);
                            arch.boards = boards;
                            arch.scan_status_message = Some(format!(
                                "Scan complete: {} threads indexed in {:.2?}",
                                report.threads_found, report.duration
                            ));
                        }
                        state.bump_body_pool_clear_epoch();
                        self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
                    }
                    Err(e) => {
                        tracing::error!(tab_id, error = %e, "Archive rescan failed");
                        state.archive_session_mut().scan_status_message =
                            Some(format!("Scan error: {}", e));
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
                self.sync_cookie_and_privacy_to_client();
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
                self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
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
                self.push_view_hint(ViewSyncHint::InvalidateTabAllLayouts(tab_id));
                if imported_count > 0 {
                    return self.trigger_cf_retry(tabs, topo, out, tab_id, cross_child_key);
                }
                PluginTask::none()
            }
            Message::SettingsDomainClipboardRead { domain, text } => {
                let Some(raw) = text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
                    out.settings_status = Some(bough_runtime::SettingsStatus::Error(
                        "Clipboard does not contain cookie text, headers, or cURL command."
                            .to_string(),
                    ));
                    return PluginTask::none();
                };
                self.sync_cookie_and_privacy_to_client();
                let (imported_count, extracted_ua) =
                    self.cookie_store.import_for_domain(&raw, Some(&domain));
                if imported_count > 0 || extracted_ua.is_some() {
                    self.cookie_store.save_nonblocking(self.is_sandboxed());
                    self.settings_state.sync_cookies(&self.cookie_store);
                    out.settings_status = Some(bough_runtime::SettingsStatus::Success(format!(
                        "Imported {imported_count} cookie(s) for {domain}."
                    )));
                } else {
                    out.settings_status = Some(bough_runtime::SettingsStatus::Error(format!(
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
                    out.settings_status = Some(bough_runtime::SettingsStatus::Success(format!(
                        "Imported {imported_count} cookie(s) for {domain} from local browser profiles."
                    )));
                } else {
                    out.settings_status = Some(bough_runtime::SettingsStatus::Error(format!(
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
                        state.search_filter = query;
                        state.focused_idx = 0;
                    }
                    self.ensure_focused_item_visible(tabs, topo, id);
                }
                PluginTask::none()
            }
            CatalogMessage::ThreadFocused(idx) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private).focused_idx = idx;
                }
                PluginTask::none()
            }
            CatalogMessage::Refresh => self.manual_refresh_active_tab(tabs, topo, out),
            CatalogMessage::BackToBoard => {
                if let Some((active_id, TabKind::View(ChanRoute::Catalog { board_code, site }))) =
                    Self::active_tab_kind(topo)
                {
                    let clean_board = board_code.trim_matches('/').to_lowercase();
                    let new_title = format!("/{}/ - Board", clean_board);
                    let new_route = ChanRoute::Board {
                        board_code: clean_board,
                        page: 1,
                        site,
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
                Message::CommandTriggered(AppCommand::ToggleQuickReply),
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
            ArchiveMessage::OpenThreadBackground {
                board_code,
                thread_no,
                title,
            } => self.open_child_thread_tab_in_background(topo, out, board_code, thread_no, title),
            ArchiveMessage::DeleteThread {
                board_code,
                thread_no,
            } => {
                self.archive.delete_thread(&board_code, thread_no);
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    let arch = state.archive_session_mut();
                    if let Some(ref mut threads) = arch.threads {
                        threads.retain(|t| !(t.board == board_code && t.thread_no == thread_no));
                    }
                    arch.scan_status_message = Some(format!(
                        "Deleted /{}/#{} and local files",
                        board_code, thread_no
                    ));
                }
                PluginTask::none()
            }
            ArchiveMessage::FilterChanged(q) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private).search_filter = q;
                }
                PluginTask::none()
            }
            ArchiveMessage::ToggleFullMediaOnly => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    let next = !state.archive_full_media_only();
                    state.archive_session_mut().full_media_only = next;
                    state.focused_idx = 0;
                }
                PluginTask::none()
            }
            ArchiveMessage::ToggleBoardPicker => {
                if let Some(id) = topo.active_tab {
                    let current_board = match Self::tab_kind(topo, id) {
                        Some(TabKind::View(ChanRoute::Archive { board_code })) => board_code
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
                    state.archive_session_mut().board_picker_open = false;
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
                    let current_board = match Self::tab_kind(topo, id) {
                        Some(TabKind::View(ChanRoute::Archive { board_code })) => board_code
                            .as_ref()
                            .map(|b| b.trim_start_matches('/').to_lowercase()),
                        _ => None,
                    };
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let already_loaded = {
                        let state = tabs.entry_or_default(id, is_private);
                        state.archive_session_mut().board_picker_open = false;
                        current_board == board_code && state.archive_threads().is_some()
                    };
                    if already_loaded {
                        return PluginTask::none();
                    }
                    let new_title = if let Some(ref b) = board_code {
                        format!("/{}/ - Archive", b)
                    } else {
                        "Local Archive".to_string()
                    };
                    let new_route = ChanRoute::Archive {
                        board_code: board_code.clone(),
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
                        return fetch_archive_threads(self.archive.clone(), id, board_code);
                    }
                }
                PluginTask::none()
            }
            ArchiveMessage::RescanArchive => {
                if let Some(id) = topo.active_tab {
                    let board_code = match Self::tab_kind(topo, id) {
                        Some(TabKind::View(ChanRoute::Archive { board_code })) => board_code,
                        _ => None,
                    };
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    {
                        let arch = state.archive_session_mut();
                        arch.is_scanning = true;
                        arch.scan_status_message =
                            Some("Scanning archive directory...".to_string());
                    }
                    return rescan_archive_task(self.archive.clone(), id, board_code, false);
                }
                PluginTask::none()
            }
            ArchiveMessage::RebuildDatabase => {
                if let Some(id) = topo.active_tab {
                    let board_code = match Self::tab_kind(topo, id) {
                        Some(TabKind::View(ChanRoute::Archive { board_code })) => board_code,
                        _ => None,
                    };
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    {
                        let arch = state.archive_session_mut();
                        arch.is_scanning = true;
                        arch.scan_status_message =
                            Some("Rebuilding archive database...".to_string());
                    }
                    return rescan_archive_task(self.archive.clone(), id, board_code, true);
                }
                PluginTask::none()
            }
            ArchiveMessage::ThreadFocused(idx) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.focused_idx = idx;
                    self.push_view_hint(ViewSyncHint::EnsurePostAt {
                        tab_id: id,
                        is_private,
                        idx,
                    });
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
                    let state = tabs.entry_or_default(id, is_private);
                    state.toggle_comment_expansion(thread_no);
                    self.push_view_hint(ViewSyncHint::EnsurePostNo {
                        tab_id: id,
                        is_private,
                        post_no: thread_no,
                    });
                }
                PluginTask::none()
            }
            ArchiveMessage::Scrolled(vp) => {
                if let Some(id) = topo.active_tab {
                    let active_kind = Self::tab_kind(topo, id);
                    let font_scale = self.settings.effective_post_font_scale();
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let (realign_nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_private);
                        let new_y = vp.scroll_y;
                        let new_content_h = if vp.content_height > 0.0 {
                            vp.content_height
                        } else {
                            state.content_height
                        };
                        if state.pending_scroll_realign.is_none()
                            && state.stream.is_within_scroll_deadband(
                                new_y,
                                vp.viewport_width,
                                vp.viewport_height,
                                new_content_h,
                            )
                        {
                            return PluginTask::none();
                        }
                        let y_unchanged = (state.scroll_y - new_y).abs() < 0.5;
                        let suppress_clamp =
                            std::mem::take(&mut state.suppress_next_scroll_focus_clamp)
                                || vp.suppress_focus_clamp;
                        state.scroll_y = new_y;
                        state.viewport_y = vp.viewport_y;
                        state.viewport_height = vp.viewport_height;
                        state.viewport_width = vp.viewport_width;
                        state.content_height = new_content_h;
                        let nav = state
                            .take_pending_scroll_realign_nav()
                            .filter(|_| !suppress_clamp);
                        if !suppress_clamp
                            && !y_unchanged
                            && nav.is_none()
                            && state.pending_scroll_realign.is_none()
                        {
                            if let Some(resolved_idx) = vp.clamped_focused_idx {
                                if resolved_idx != state.focused_idx {
                                    state.focused_idx = resolved_idx;
                                    state.set_focused_nested_path(None);
                                }
                            } else if let Some(records) = state.archive_threads() {
                                let filtered: Vec<(usize, &crate::model::db::ArchivedThreadRecord)> =
                                    records
                                        .iter()
                                        .enumerate()
                                        .filter(|(_, r)| state.is_archive_record_visible_in_view(r))
                                        .collect();
                                if !filtered.is_empty() {
                                    let mut raw_bounds = Vec::with_capacity(filtered.len());
                                    let mut cursor = 12.0f32;
                                    for &(orig_i, rec) in &filtered {
                                        let h = fast_archive_card_height_estimate(rec, font_scale);
                                        let top = cursor;
                                        let bottom = cursor + h;
                                        raw_bounds.push((orig_i, top, bottom));
                                        cursor = bottom + 12.0;
                                    }
                                    let raw_total_h = cursor.max(1.0);
                                    if state
                                        .stream
                                        .clamp_focus_to_viewport_bounds(&raw_bounds, raw_total_h)
                                    {
                                        state.set_focused_nested_path(None);
                                    }
                                }
                            }
                        }
                        (nav, state.view_mode)
                    };
                    self.push_view_hint(ViewSyncHint::EnsureTab {
                        tab_id: id,
                        is_private,
                    });
                    if let (Some(kind), Some(nav)) = (active_kind, realign_nav) {
                        return self.scroll_to_nav_target(tabs, topo, out, &kind, view_mode, nav);
                    }
                }
                PluginTask::none()
            }
        }
    }

    fn apply_board_page_loaded(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        board_code: Option<&str>,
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
        {
            let state = tabs.entry_or_default(tab_id, is_private);
            state.set_board_data(Some(prepared.page));
            state.scroll_y = 0.0;
        }
        self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
        self.ensure_focused_item_visible(tabs, topo, tab_id);
        out.scroll_intents.push(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Board,
            op: ScrollOp::ScrollToY(0.0),
        });
    }

    fn apply_catalog_threads_loaded(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        board_code: Option<&str>,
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
        {
            let state = tabs.entry_or_default(tab_id, is_private);
            state.set_catalog_data(Some(prepared.threads));
            state.scroll_y = 0.0;
        }
        self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
        self.ensure_focused_item_visible(tabs, topo, tab_id);
        out.scroll_intents.push(ScrollIntent {
            tab_id,
            scroller: StreamScrollerKind::Catalog,
            op: ScrollOp::ScrollToY(0.0),
        });
    }

    fn apply_merged_posts_loaded(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        tab_id: TabId,
        expected_child_ids: Option<Vec<TabId>>,
        prepared: crate::core::message::PreparedMergedData,
    ) {
        let is_private = self.is_tab_private(tabs, topo, tab_id);
        if !is_private {
            for (b_code, t_no, arc_t) in &prepared.public_threads {
                self.index_public_thread(b_code, *t_no, arc_t);
            }
        }
        self.apply_prepared_multi_board_you_posts(
            tabs,
            topo,
            out,
            tab_id,
            prepared.per_board_you_posts,
        );
        let state = tabs.entry_or_default(tab_id, is_private);
        if let Some(ids) = expected_child_ids {
            state.merged_session_mut().thread_ids = ids;
        }
        state.set_merged_posts(prepared.posts);
        self.push_view_hint(ViewSyncHint::EnsureTab { tab_id, is_private });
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
        let clean_b = ArchiveStore::clean_board(spec.board_code);
        let lookup_key = (clean_b.clone(), post_no);
        if spec.enforce_route_guard {
            let route_matches = match Self::tab_kind(topo, tab_id) {
                Some(TabKind::View(ChanRoute::Thread {
                    board_code: ref cur_b,
                    thread_no: cur_t,
                    ..
                })) => {
                    ArchiveStore::clean_board(cur_b) == clean_b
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
            st.show_archive_subposts = self.settings.show_archive_subposts;
            st.set_pending_target_post(Some(target_post));
        }
        let current_route_thread_no = match Self::tab_kind(topo, tab_id) {
            Some(TabKind::View(ChanRoute::Thread { thread_no, .. })) => thread_no,
            _ => post_no,
        };
        if resolved_thread_no != post_no {
            let new_title = match &result {
                Ok(prep) => prep.thread.default_tab_title(&clean_b, resolved_thread_no),
                Err(_) => format!("/{clean_b}/ - #{resolved_thread_no}"),
            };
            tabs.entry_or_default(tab_id, is_private)
                .set_last_auto_thread_title(Some(new_title.clone()));
            out.route_updates.push(RouteInPlaceUpdate {
                tab_id,
                route: ChanRoute::Thread {
                    board_code: clean_b.clone(),
                    thread_no: resolved_thread_no,
                    title: String::new(),
                    site: self.settings.site.name.clone(),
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
                expected_route: spec
                    .enforce_route_guard
                    .then_some((clean_b.as_str(), current_route_thread_no)),
                actual_thread_no_override: Some(resolved_thread_no),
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
    enforce_route_guard: bool,
}
