pub(crate) mod board;
pub(crate) mod commands;
pub(crate) mod media;
pub(crate) mod navigation;
pub(crate) mod post_stream;
pub(crate) mod quick_reply;
pub(crate) mod search;
pub(crate) mod settings;

use bough_core::PluginTabStore;
use iced::widget::Id;
use iced::widget::operation::scrollable::{AbsoluteOffset, scroll_by, scroll_to};
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::state::{PendingFrameRequest, TabSession};
use crate::gui::app::{ChanOutcome, ChanPlugin, ChanTopology};
use crate::gui::components::board_view::BOARD_SCROLLABLE_ID;
use crate::gui::components::thread_view::THREAD_SCROLLABLE_ID;
use bough_iced::scroll_ops::{
    ExpandedMediaPlacement, ScrollAlignmentMode, WidgetPlacement,
    compute_expanded_media_scroll_delta, compute_placement_scroll_delta, find_bounds,
    find_expanded_media_bounds,
};
use crate::model::tab::{ChanRoute, TabId, TabKind};

impl ChanPlugin {
    pub(crate) fn update_inner(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        media: &mut bough_iced::MediaCache,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        message: Message,
    ) -> Task<Message> {
        match message {
            Message::Noop | Message::AnimationTick => Task::none(),
            Message::AutoUpdateTick => {
                let global_default = self.settings.auto_update_threads;
                let interval_secs = self.settings.effective_auto_update_interval_secs();
                let now = std::time::Instant::now();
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
                    let b = board_code;
                    let t_no = thread_no;
                    let client = self.client.clone();
                    let store = (!is_private).then(|| self.archive.clone());
                    tasks.push(Task::perform(
                        async move {
                            let res = client
                                .fetch_thread(&b, t_no, store.as_ref())
                                .await
                                .map_err(|e| e.to_string());
                            (tab_id, b, t_no, res)
                        },
                        |(tab_id, board_code, thread_no, result)| Message::ThreadAutoUpdated {
                            tab_id,
                            board_code,
                            thread_no,
                            result,
                        },
                    ));
                }

                Task::batch(tasks)
            }
            Message::MediaDownloadTick => {
                self.archive.invalidate_negative_caches();
                let _ = self.client.take_media_updated();
                Task::none()
            }
            Message::GifLoaded { key, animation } => {
                if let Ok(anim) = animation {
                    let is_private = key.is_ephemeral();
                    media.insert_gif(key, anim, is_private);
                    for (id, state) in tabs.iter_live() {
                        if !state.is_media_expansion_empty()
                            && let Some(vc) = self.view_caches.get(id)
                            && let Ok(mut guard) = vc.measured_layout_cache.write()
                        {
                            guard.card_heights.clear();
                            guard.card_widths.clear();
                        }
                    }
                }
                Task::none()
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
                if let Some(state) = tabs.get(tab_id)
                    && let Some(vc) = self.view_caches.get(tab_id)
                    && let Ok(mut guard) = vc.measured_layout_cache.write()
                {
                    if state.archive_threads().is_some() {
                        guard.card_heights.clear();
                        guard.card_widths.clear();
                    } else {
                        guard.card_heights.remove(&post_no);
                        guard.card_widths.remove(&post_no);
                    }
                }
                if let Ok(key) = &result {
                    media.invalidate_handle(key);
                    if key
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("gif"))
                    {
                        let _ = media.ensure_gif(key);
                    }
                }
                if result.is_ok()
                    && Some(tab_id) == topo.active_tab
                    && let Some(tab_kind) = Self::tab_kind(topo, tab_id)
                    && let Some(state) = tabs.get_mut(tab_id)
                    && let Some(exp_path) = state
                        .expanded_media_paths()
                        .into_iter()
                        .find(|p| p.last() == Some(&post_no))
                    && state.is_focused_media_path(&tab_kind, &exp_path, &self.compiled_filters)
                {
                    state.set_pending_media_check(exp_path);
                }
                Task::none()
            }
            Message::CopyMediaReady {
                result,
                clipboard_content,
                ..
            } => {
                self.archive.invalidate_negative_caches();
                if let Ok(key) = &result {
                    media.invalidate_handle(key);
                    if key
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("gif"))
                    {
                        let _ = media.ensure_gif(key);
                    }
                }
                if let Some(content) = clipboard_content {
                    self.last_clipboard_content = Some(content.clone());
                    out.clipboard_write = Some(content);
                }
                Task::none()
            }
            Message::PostBoundsResolved {
                placement,
                is_nav_down,
                scroller_id,
            } => self.apply_resolved_scroll_bounds(
                tabs,
                topo,
                placement,
                scroller_id,
                ScrollAlignmentMode::FocusStep {
                    is_down: is_nav_down,
                },
                true,
            ),
            Message::ProcessPendingFrameLifecycle | Message::ProcessPendingScroll => {
                self.process_pending_frame_request(tabs, topo)
            }
            Message::CheckMediaExpandedBounds(path) => {
                if let Some((id, tab_kind)) = Self::active_tab_kind(topo) {
                    return self.check_expanded_media_bounds_task(tabs, id, &tab_kind, path);
                }
                let target_id = crate::gui::components::post_card::post_media_id(&path);
                iced::advanced::widget::operate(find_bounds(target_id))
                    .map(Message::MediaExpandedBoundsResolved)
            }
            Message::MediaExpandedBoundsResolved(placement) => {
                let scroller_id = Self::active_tab_kind(topo)
                    .and_then(|(_, kind)| Self::scroller_id_for_kind(&kind))
                    .unwrap_or_else(|| Id::new(THREAD_SCROLLABLE_ID));
                self.apply_resolved_scroll_bounds(
                    tabs,
                    topo,
                    placement,
                    scroller_id,
                    ScrollAlignmentMode::ExpandedMedia,
                    false,
                )
            }
            Message::ExpandedMediaPlacementResolved {
                placement,
                is_expanded,
                is_selected_post,
                scroller_id,
            } => self.apply_resolved_expanded_media_bounds(
                tabs,
                topo,
                placement,
                is_expanded,
                is_selected_post,
                scroller_id,
            ),
            Message::ExpandBoundsResolved {
                placement,
                scroller_id,
            } => self.apply_resolved_scroll_bounds(
                tabs,
                topo,
                placement,
                scroller_id,
                ScrollAlignmentMode::ExpandedCard,
                false,
            ),
            Message::CollapseBoundsResolved {
                placement,
                scroller_id,
            } => self.apply_resolved_scroll_bounds(
                tabs,
                topo,
                placement,
                scroller_id,
                ScrollAlignmentMode::CollapsedCard,
                false,
            ),
            Message::ScrollSelectedToTopResolved {
                placement,
                scroller_id,
            } => self.apply_resolved_scroll_bounds(
                tabs,
                topo,
                placement,
                scroller_id,
                ScrollAlignmentMode::AlignEdge { align_top: true },
                true,
            ),
            Message::ScrollSelectedToBottomResolved {
                placement,
                scroller_id,
            } => self.apply_resolved_scroll_bounds(
                tabs,
                topo,
                placement,
                scroller_id,
                ScrollAlignmentMode::AlignEdge { align_top: false },
                true,
            ),
            Message::ScreenshotCompleted {
                tab_id,
                filename,
                copy_to_clipboard,
                result,
            } => {
                let expire_task = Task::perform(
                    async move {
                        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                        tab_id
                    },
                    Message::ExpireScreenshotStatus,
                );
                match result {
                    Ok(rendered) => {
                        if let Some(state) = tabs.get_mut(tab_id) {
                            let status = match (rendered.saved_path.is_some(), copy_to_clipboard) {
                                (true, true) => Some(format!("📸 Saved & Copied ({})", filename)),
                                (true, false) => Some(format!("📸 Saved {}", filename)),
                                (false, true) => Some("📸 Copied to clipboard".to_string()),
                                (false, false) => None,
                            };
                            state.set_screenshot_status(status);
                        }
                        if copy_to_clipboard
                            && let Some(content) = rendered.to_clipboard_content()
                        {
                            self.last_clipboard_content = Some(content.clone());
                            out.clipboard_write = Some(content);
                        }
                        expire_task
                    }
                    Err(err) => {
                        if let Some(state) = tabs.get_mut(tab_id) {
                            state.set_screenshot_status(Some(format!("⚠ {}", err)));
                        }
                        expire_task
                    }
                }
            }
            Message::ExpireScreenshotStatus(tab_id) => {
                if let Some(state) = tabs.get_mut(tab_id) {
                    state.expire_screenshot_status_if_older_than(
                        std::time::Instant::now(),
                        std::time::Duration::from_millis(2800),
                    );
                }
                Task::none()
            }
            Message::CommandTriggered(cmd) => self.handle_command(tabs, media, topo, out, cmd),
            Message::Settings(settings_msg) => {
                self.handle_settings_message(tabs, topo, out, settings_msg)
            }
            Message::RefreshCurrentTab => self.manual_refresh_active_tab(tabs, topo),
            Message::BoardLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(data) = result {
                    if let Some(TabKind::View(ChanRoute::Board { board_code, .. })) =
                        Self::tab_kind(topo, tab_id)
                        && let Some(store) = self.archive_for_tab(tabs, topo, tab_id)
                    {
                        for thread in &data.threads {
                            for post in &thread.posts {
                                if post.has_file() {
                                    let _ = store.resolve_board_thumbnail(&board_code, post);
                                }
                            }
                        }
                    }
                    self.load_you_posts_for_tab(tabs, topo, out, tab_id);
                    let is_private = self.is_tab_private(tabs, topo, tab_id);
                    {
                        let state = tabs.entry_or_default(tab_id, is_private);
                        state.set_board_data(Some(data));
                        self.view_caches
                            .entry_mut(tab_id, is_private)
                            .ensure_comment_contents(state);
                        state.scroll_y = 0.0;
                    }
                    self.ensure_focused_item_visible(tabs, topo, tab_id);
                    return scroll_to(
                        Id::new(BOARD_SCROLLABLE_ID),
                        AbsoluteOffset { x: 0.0, y: 0.0 },
                        iced::widget::operation::Animation::Instant,
                    );
                }
                Task::none()
            }
            Message::ThreadLoaded { tab_id, result } => {
                self.apply_thread_fetch_result(tabs, topo, out, tab_id, result, false)
            }
            Message::MergedLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(posts) = result {
                    self.load_you_posts_for_tab(tabs, topo, out, tab_id);
                    let is_private = self.is_tab_private(tabs, topo, tab_id);
                    let state = tabs.entry_or_default(tab_id, is_private);
                    state.set_merged_posts(posts);
                }
                Task::none()
            }
            Message::CatalogLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(catalog) = result {
                    let all_threads: Vec<_> =
                        crate::model::api::CatalogExt::all_threads(catalog.as_slice())
                            .into_iter()
                            .cloned()
                            .collect();
                    if let Some(TabKind::View(ChanRoute::Catalog { board_code, .. })) =
                        Self::tab_kind(topo, tab_id)
                        && let Some(store) = self.archive_for_tab(tabs, topo, tab_id)
                    {
                        let clean_board =
                            crate::model::archive_store::ArchiveStore::clean_board(&board_code);
                        for ct in &all_threads {
                            if let Some(tim) = ct.tim {
                                let ym = crate::model::archive_store::ArchiveStore::year_month_from_timestamp(ct.time);
                                let fname = format!("{}s.jpg", tim);
                                let p1 = store
                                    .board_index_thumbnails_dir(&clean_board, &ym)
                                    .join(&fname);
                                if !store.is_valid_media(&p1) {
                                    let p2 = store
                                        .thread_thumbnails_dir(&clean_board, ct.time, ct.no)
                                        .join(&fname);
                                    let _ = store.is_valid_media(&p2);
                                }
                            }
                        }
                    }
                    let is_private = self.is_tab_private(tabs, topo, tab_id);
                    {
                        let state = tabs.entry_or_default(tab_id, is_private);
                        state.set_catalog_data(Some(all_threads));
                        self.view_caches
                            .entry_mut(tab_id, is_private)
                            .ensure_comment_contents(state);
                        state.scroll_y = 0.0;
                    }
                    self.ensure_focused_item_visible(tabs, topo, tab_id);
                    return scroll_to(
                        Id::new(crate::gui::components::catalog_view::CATALOG_SCROLLABLE_ID),
                        AbsoluteOffset { x: 0.0, y: 0.0 },
                        iced::widget::operation::Animation::Instant,
                    );
                }
                Task::none()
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
                    return scroll_to(
                        Id::new(crate::gui::components::catalog_view::CATALOG_SCROLLABLE_ID),
                        AbsoluteOffset { x: 0.0, y: 0.0 },
                        iced::widget::operation::Animation::Instant,
                    );
                }
                Task::none()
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
                    out.route_updates.push(bough_iced::RouteInPlaceUpdate {
                        tab_id: active_id,
                        route: new_route,
                        new_title: Some(new_title),
                        record_history: true,
                    });
                    if already_same_catalog {
                        self.switch_to_tab_kind(tabs, topo, out, active_id, &new_kind)
                    } else {
                        Task::none()
                    }
                } else {
                    let new_title = format!("/{}/ - Catalog", clean_board);
                    out.nav_actions.push((
                        None,
                        bough_core::NavAction::OpenNew {
                            route: ChanRoute::Catalog {
                                board_code: clean_board,
                                site: self.settings.site.name.clone(),
                            },
                            title: new_title,
                        },
                    ));
                    Task::none()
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
                    bough_core::NavAction::OpenNew {
                        route: ChanRoute::Archive {
                            board_code: clean_board,
                        },
                        title,
                    },
                ));
                Task::none()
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
                        self.view_caches
                            .entry_mut(tab_id, is_private)
                            .ensure_comment_contents(state);
                    }
                    Err(e) => {
                        tracing::error!(tab_id, error = %e, "Failed to load archive threads");
                    }
                }
                Task::none()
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
                        self.view_caches
                            .entry_mut(tab_id, is_private)
                            .ensure_comment_contents(state);
                    }
                    Err(e) => {
                        tracing::error!(tab_id, error = %e, "Archive rescan failed");
                        state.archive_session_mut().scan_status_message =
                            Some(format!("Scan error: {}", e));
                    }
                }
                Task::none()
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
        }
    }

    pub(crate) fn handle_catalog_message(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        media: &mut bough_iced::MediaCache,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        msg: crate::gui::components::catalog_view::CatalogMessage,
    ) -> Task<Message> {
        use crate::gui::components::catalog_view::CatalogMessage;
        match msg {
            CatalogMessage::OpenThread {
                board_code,
                thread_no,
                title,
            } => {
                if self.current_modifiers.control() {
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
                Task::none()
            }
            CatalogMessage::ThreadFocused(idx) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private).focused_idx = idx;
                }
                Task::none()
            }
            CatalogMessage::Refresh => self.manual_refresh_active_tab(tabs, topo),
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
                    out.route_updates.push(bough_iced::RouteInPlaceUpdate {
                        tab_id: active_id,
                        route: new_route,
                        new_title: Some(new_title),
                        record_history: true,
                    });
                }
                Task::none()
            }
            CatalogMessage::ToggleQuickReply => self.update_inner(
                tabs,
                media,
                topo,
                out,
                Message::CommandTriggered(crate::model::command::AppCommand::ToggleQuickReply),
            ),
        }
    }

    pub(crate) fn handle_archive_message(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        out: &mut ChanOutcome,
        msg: crate::gui::components::archive_view::ArchiveMessage,
    ) -> Task<Message> {
        use crate::gui::components::archive_view::ArchiveMessage;
        match msg {
            ArchiveMessage::OpenThread {
                board_code,
                thread_no,
                title,
            } => {
                if self.current_modifiers.control() {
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
                Task::none()
            }
            ArchiveMessage::FilterChanged(q) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    tabs.entry_or_default(id, is_private).search_filter = q;
                }
                Task::none()
            }
            ArchiveMessage::ToggleFullMediaOnly => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    let next = !state.archive_full_media_only();
                    state.archive_session_mut().full_media_only = next;
                    state.focused_idx = 0;
                }
                Task::none()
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
                Task::none()
            }
            ArchiveMessage::CloseBoardPicker => {
                if let Some(id) = topo.active_tab
                    && let Some(state) = tabs.get_mut(id)
                {
                    state.archive_session_mut().board_picker_open = false;
                }
                Task::none()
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
                        return Task::none();
                    }
                    let new_title = if let Some(ref b) = board_code {
                        format!("/{}/ - Archive", b)
                    } else {
                        "Local Archive".to_string()
                    };
                    let new_route = ChanRoute::Archive {
                        board_code: board_code.clone(),
                    };
                    out.route_updates.push(bough_iced::RouteInPlaceUpdate {
                        tab_id: id,
                        route: new_route,
                        new_title: Some(new_title),
                        record_history: true,
                    });
                    let scroll_task = scroll_to(
                        Id::new(crate::gui::components::archive_view::ARCHIVE_SCROLLABLE_ID),
                        AbsoluteOffset { x: 0.0, y: 0.0 },
                        iced::widget::operation::Animation::Instant,
                    );
                    if current_board == board_code {
                        self.is_refreshing = true;
                        return Task::batch([
                            scroll_task,
                            crate::gui::app::tasks::fetch_archive_threads(
                                self.archive.clone(),
                                id,
                                board_code,
                            ),
                        ]);
                    }
                    return scroll_task;
                }
                Task::none()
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
                    return crate::gui::app::tasks::rescan_archive_task(
                        self.archive.clone(),
                        id,
                        board_code,
                        false,
                    );
                }
                Task::none()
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
                    return crate::gui::app::tasks::rescan_archive_task(
                        self.archive.clone(),
                        id,
                        board_code,
                        true,
                    );
                }
                Task::none()
            }
            ArchiveMessage::ThreadFocused(idx) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.focused_idx = idx;
                    self.view_caches
                        .entry_mut(id, is_private)
                        .ensure_comment_content_at(state, idx);
                }
                Task::none()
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
                Task::none()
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
                Task::none()
            }
            ArchiveMessage::ToggleExpandComment(thread_no) => {
                if let Some(id) = topo.active_tab {
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let state = tabs.entry_or_default(id, is_private);
                    state.toggle_comment_expansion(thread_no);
                    self.view_caches
                        .entry_mut(id, is_private)
                        .ensure_comment_content_for_post_no(state, thread_no);
                }
                Task::none()
            }
            ArchiveMessage::CommentAction {
                path,
                thread_no,
                action,
            } => {
                if let Some(id) = topo.active_tab {
                    let active_kind = Self::tab_kind(topo, id);
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let outcome = {
                        let state = tabs.entry_or_default(id, is_private);
                        self.view_caches.entry_mut(id, is_private).apply_comment_action(
                            state,
                            active_kind.as_ref(),
                            path,
                            thread_no,
                            action,
                        )
                    };
                    match outcome {
                        crate::gui::app::state::CommentInteractionOutcome::QuoteClicked(
                            crate::model::api::post::QuoteTarget::Url(url),
                        ) => {
                            out.cross_url_actions.push(bough_iced::CrossUrlRequest {
                                source_tab: Some(id),
                                url,
                                mode: bough_iced::CrossUrlMode::OpenChild,
                            });
                        }
                        crate::gui::app::state::CommentInteractionOutcome::ScrollDelta(delta) => {
                            return scroll_by(
                                Id::new(
                                    crate::gui::components::archive_view::ARCHIVE_SCROLLABLE_ID,
                                ),
                                AbsoluteOffset { x: 0.0, y: delta },
                                iced::widget::operation::Animation::Instant,
                            );
                        }
                        _ => {}
                    }
                }
                Task::none()
            }
            ArchiveMessage::CommentBodyEvent {
                path,
                thread_no,
                event,
            } => {
                if let Some(id) = topo.active_tab {
                    let active_kind = Self::tab_kind(topo, id);
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let outcome = {
                        let state = tabs.entry_or_default(id, is_private);
                        self.view_caches
                            .entry_mut(id, is_private)
                            .apply_comment_body_event(
                                state,
                                active_kind.as_ref(),
                                path,
                                thread_no,
                                event,
                            )
                    };
                    match outcome {
                        crate::gui::app::state::CommentInteractionOutcome::QuoteClicked(
                            crate::model::api::post::QuoteTarget::Url(url),
                        ) => {
                            out.cross_url_actions.push(bough_iced::CrossUrlRequest {
                                source_tab: Some(id),
                                url,
                                mode: bough_iced::CrossUrlMode::OpenChild,
                            });
                        }
                        crate::gui::app::state::CommentInteractionOutcome::ScrollDelta(delta) => {
                            return scroll_by(
                                Id::new(
                                    crate::gui::components::archive_view::ARCHIVE_SCROLLABLE_ID,
                                ),
                                AbsoluteOffset { x: 0.0, y: delta },
                                iced::widget::operation::Animation::Instant,
                            );
                        }
                        _ => {}
                    }
                }
                Task::none()
            }
            ArchiveMessage::Scrolled(viewport) => {
                if let Some(id) = topo.active_tab {
                    let active_kind = Self::tab_kind(topo, id);
                    let font_scale = self.settings.post_font_scale;
                    let is_private = self.is_tab_private(tabs, topo, id);
                    let (realign_nav, view_mode) = {
                        let state = tabs.entry_or_default(id, is_private);
                        let vcache = self.view_caches.entry_mut(id, is_private);
                        let new_y = viewport.absolute_offset().y;
                        let new_content_h = if viewport.content.height > 0.0 {
                            viewport.content.height
                        } else {
                            vcache
                                .measured_layout_cache
                                .read()
                                .ok()
                                .map(|g| g.total_content_height)
                                .filter(|&h| h > 0.0)
                                .unwrap_or(state.content_height)
                        };
                        if state.pending_scroll_realign.is_none()
                            && state.stream.is_within_scroll_deadband(
                                new_y,
                                viewport.bounds.width,
                                viewport.bounds.height,
                                new_content_h,
                            )
                        {
                            return Task::none();
                        }
                        let y_unchanged = (state.scroll_y - new_y).abs() < 0.5;
                        let suppress_clamp =
                            std::mem::take(&mut state.suppress_next_scroll_focus_clamp);
                        state.scroll_y = new_y;
                        state.viewport_y = viewport.bounds.y;
                        state.viewport_height = viewport.bounds.height;
                        state.viewport_width = viewport.bounds.width;
                        state.content_height = new_content_h;
                        let inserted = vcache.ensure_comment_contents_for_scroll(state);
                        let nav = state.take_pending_scroll_realign_nav().filter(|_| inserted);
                        if !suppress_clamp
                            && !y_unchanged
                            && nav.is_none()
                            && state.pending_scroll_realign.is_none()
                        {
                            let clamped_orig_idx = if let Some(records) = state.archive_threads() {
                                let filtered: Vec<(usize, &crate::model::db::ArchivedThreadRecord)> =
                                    records
                                        .iter()
                                        .enumerate()
                                        .filter(|(_, r)| state.is_archive_record_visible_in_view(r))
                                        .collect();
                                if filtered.is_empty() {
                                    None
                                } else {
                                    let vis_heights: Vec<f32> = {
                                        let guard = vcache.measured_layout_cache.read().ok();
                                        filtered
                                            .iter()
                                            .map(|(_, r)| {
                                                let k = crate::gui::components::archive_view::archive_card_cache_key(
                                                    &r.board,
                                                    r.thread_no,
                                                );
                                                guard
                                                    .as_ref()
                                                    .and_then(|g| {
                                                        g.card_heights
                                                            .get(&k)
                                                            .or_else(|| g.estimated_heights.get(&k))
                                                            .copied()
                                                    })
                                                    .unwrap_or_else(|| {
                                                        crate::gui::components::archive_view::ArchiveView::fast_archive_card_height_estimate(
                                                            r,
                                                            font_scale,
                                                        )
                                                    })
                                            })
                                            .collect()
                                    };
                                    let mut raw_bounds = Vec::with_capacity(filtered.len());
                                    let mut cursor = 12.0f32;
                                    for (vis_i, &(orig_i, _)) in filtered.iter().enumerate() {
                                        let h = vis_heights[vis_i];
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
                                        Some(state.focused_idx)
                                    } else {
                                        None
                                    }
                                }
                            } else {
                                None
                            };
                            if let Some(new_orig_idx) = clamped_orig_idx {
                                state.set_focused_nested_path(None);
                                vcache.ensure_comment_content_at(state, new_orig_idx);
                            }
                        }
                        (nav, state.view_mode)
                    };
                    if let (Some(kind), Some(nav)) = (active_kind, realign_nav) {
                        return self.scroll_to_nav_target(tabs, topo, out, &kind, view_mode, nav);
                    }
                }
                Task::none()
            }
        }
    }

    pub(crate) fn apply_resolved_scroll_bounds(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        placement: Option<WidgetPlacement>,
        scroller_id: Id,
        mode: ScrollAlignmentMode,
        clear_realign: bool,
    ) -> Task<Message> {
        if let Some(placement) = placement
            && let Some(delta) = compute_placement_scroll_delta(&placement, mode)
        {
            if let Some(id) = topo.active_tab {
                let is_private = self.is_tab_private(tabs, topo, id);
                let state = tabs.entry_or_default(id, is_private);
                let cached_h = self
                    .view_caches
                    .get(id)
                    .and_then(|vc| vc.measured_layout_cache.read().ok())
                    .map(|g| g.total_content_height)
                    .filter(|&h| h > 0.0);
                if let Some(h) = cached_h {
                    state.content_height = h;
                }
                let max_scroll = (state.content_height - state.viewport_height).max(0.0);
                let base_y =
                    if state.content_height > 0.0 && state.scroll_y >= state.content_height {
                        max_scroll
                    } else {
                        state.scroll_y
                    };
                state.scroll_y = if max_scroll > 0.0 && delta > 0.0 {
                    (base_y + delta).clamp(0.0, max_scroll)
                } else {
                    (base_y + delta).max(0.0)
                };
                if clear_realign {
                    state.set_pending_scroll_realign_nav(None);
                }
                state.suppress_next_scroll_focus_clamp = true;
            }
            return scroll_by(
                scroller_id,
                AbsoluteOffset { x: 0.0, y: delta },
                iced::widget::operation::Animation::Instant,
            );
        }
        if clear_realign
            && let Some(id) = topo.active_tab
            && let Some(state) = tabs.get_mut(id)
        {
            state.set_pending_scroll_realign_nav(None);
            state.suppress_next_scroll_focus_clamp = false;
        }
        Task::none()
    }

    pub(crate) fn check_expanded_media_bounds_task(
        &self,
        tabs: &PluginTabStore<TabSession>,
        tab_id: TabId,
        tab_kind: &TabKind,
        path: Vec<u64>,
    ) -> Task<Message> {
        let scroller_id =
            Self::scroller_id_for_kind(tab_kind).unwrap_or_else(|| Id::new(THREAD_SCROLLABLE_ID));
        let (view_mode, is_expanded, is_selected_post, post_target) =
            if let Some(state) = tabs.get(tab_id) {
                let vm = state.view_mode;
                let expanded = state.is_media_path_expanded(&path);
                let selected =
                    state.is_focused_media_path(tab_kind, &path, &self.compiled_filters);
                let p_target = if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
                    if let Some(nested) = state.focused_nested_path()
                        && nested.len() > 1
                        && (path == nested
                            || (path.len() == 1 && nested.last() == path.first()))
                    {
                        Some(crate::gui::components::thread_view::post_path_card_id(
                            nested,
                        ))
                    } else {
                        path.first()
                            .and_then(|&no| Self::card_body_id_for_kind(tab_kind, vm, no, None))
                    }
                } else {
                    path.first().and_then(|&no| {
                        Self::card_body_id_for_kind(tab_kind, vm, no, Some(&path))
                    })
                };
                (vm, expanded, selected, p_target)
            } else {
                let p_target = path.first().and_then(|&no| {
                    Self::card_body_id_for_kind(
                        tab_kind,
                        crate::gui::components::thread_view::ThreadViewMode::All,
                        no,
                        Some(&path),
                    )
                });
                (
                    crate::gui::components::thread_view::ThreadViewMode::All,
                    false,
                    false,
                    p_target,
                )
            };
        let _ = view_mode;
        let media_target = crate::gui::components::post_card::post_media_id(&path);
        iced::advanced::widget::operate(find_expanded_media_bounds(media_target, post_target)).map(
            move |placement| Message::ExpandedMediaPlacementResolved {
                placement,
                is_expanded,
                is_selected_post,
                scroller_id: scroller_id.clone(),
            },
        )
    }

    pub(crate) fn apply_resolved_expanded_media_bounds(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        placement: Option<ExpandedMediaPlacement>,
        is_expanded: bool,
        is_selected_post: bool,
        scroller_id: Id,
    ) -> Task<Message> {
        if let Some(placement) = placement
            && let Some(delta) =
                compute_expanded_media_scroll_delta(&placement, is_expanded, is_selected_post)
        {
            if let Some(id) = topo.active_tab {
                let is_private = self.is_tab_private(tabs, topo, id);
                let state = tabs.entry_or_default(id, is_private);
                if let Some(live_content_h) = placement.content_height.filter(|&h| h > 0.0) {
                    state.content_height = live_content_h;
                } else {
                    let cached_h = self
                        .view_caches
                        .get(id)
                        .and_then(|vc| vc.measured_layout_cache.read().ok())
                        .map(|g| g.total_content_height)
                        .filter(|&h| h > 0.0);
                    if let Some(h) = cached_h {
                        state.content_height = h;
                    }
                }
                if placement.viewport_screen_bounds.height > 0.0 {
                    state.viewport_height = placement.viewport_screen_bounds.height;
                }
                let max_scroll = (state.content_height - state.viewport_height).max(0.0);
                let base_y =
                    if state.content_height > 0.0 && state.scroll_y >= state.content_height {
                        max_scroll
                    } else {
                        state.scroll_y
                    };
                state.scroll_y = if max_scroll > 0.0 && delta > 0.0 {
                    (base_y + delta).clamp(0.0, max_scroll)
                } else {
                    (base_y + delta).max(0.0)
                };
                state.suppress_next_scroll_focus_clamp = true;
            }
            return scroll_by(
                scroller_id,
                AbsoluteOffset { x: 0.0, y: delta },
                iced::widget::operation::Animation::Instant,
            );
        }
        Task::none()
    }

    pub(crate) fn process_pending_frame_request(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
    ) -> Task<Message> {
        let Some((id, tab_kind)) = Self::active_tab_kind(topo) else {
            return Task::none();
        };
        let (request, view_mode) = {
            let Some(state) = tabs.get_mut(id) else {
                return Task::none();
            };
            (state.take_pending_frame_request(), state.view_mode)
        };
        let Some(request) = request else {
            return Task::none();
        };
        match request {
            PendingFrameRequest::ScrollToPost(post_no) => {
                if let (Some(target_id), Some(scroller_id)) = (
                    Self::card_id_for_kind(&tab_kind, view_mode, post_no, None),
                    Self::scroller_id_for_kind(&tab_kind),
                ) {
                    return iced::advanced::widget::operate(find_bounds(target_id)).map(
                        move |placement| Message::ScrollSelectedToTopResolved {
                            placement,
                            scroller_id: scroller_id.clone(),
                        },
                    );
                }
            }
            PendingFrameRequest::CheckExpandedMedia(path) => {
                return self.check_expanded_media_bounds_task(tabs, id, &tab_kind, path);
            }
            PendingFrameRequest::CheckExpandedCard(path) => {
                if let Some(&item_no) = path.first()
                    && let (Some(target_id), Some(scroller_id)) = (
                        Self::card_id_for_kind(&tab_kind, view_mode, item_no, Some(&path)),
                        Self::scroller_id_for_kind(&tab_kind),
                    )
                {
                    return iced::advanced::widget::operate(find_bounds(target_id)).map(
                        move |placement| Message::ExpandBoundsResolved {
                            placement,
                            scroller_id: scroller_id.clone(),
                        },
                    );
                }
            }
            PendingFrameRequest::CheckCollapsedCard(path) => {
                if let Some(&item_no) = path.first()
                    && let (Some(target_id), Some(scroller_id)) = (
                        Self::card_id_for_kind(&tab_kind, view_mode, item_no, Some(&path)),
                        Self::scroller_id_for_kind(&tab_kind),
                    )
                {
                    return iced::advanced::widget::operate(find_bounds(target_id)).map(
                        move |placement| Message::CollapseBoundsResolved {
                            placement,
                            scroller_id: scroller_id.clone(),
                        },
                    );
                }
            }
        }
        Task::none()
    }
}
