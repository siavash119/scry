pub(crate) mod board;
pub(crate) mod commands;
pub(crate) mod media;
pub(crate) mod navigation;
pub(crate) mod post_stream;
pub(crate) mod quick_reply;
pub(crate) mod search;
pub(crate) mod settings;
pub(crate) mod sidebar;

use iced::widget::operation::scrollable::{scroll_by, scroll_to, AbsoluteOffset};
use iced::widget::Id;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::app::state::PendingFrameRequest;
use crate::gui::app::IcedApp;
use crate::gui::components::board_view::BOARD_SCROLLABLE_ID;
use crate::gui::components::thread_view::THREAD_SCROLLABLE_ID;
use crate::gui::operation::{
    compute_expanded_media_scroll_delta, compute_placement_scroll_delta, find_bounds,
    find_expanded_media_bounds, ExpandedMediaPlacement, ScrollAlignmentMode, WidgetPlacement,
};
use crate::model::api::client::ChanClient;
use crate::model::api::endpoint::ChanSite;
use crate::model::command::{resolve_key_press, KeyPressAction, KeyPressContext};
use crate::model::tab::{ChanRoute, ChanTabNodeExt, ChanTabTreeExt, TabKind};

impl IcedApp {
    pub fn update(&mut self, message: Message) -> Task<Message> {
        let may_mutate_tree = !matches!(
            &message,
            Message::PostStream(crate::gui::components::PostStreamMessage::Scrolled(_))
                | Message::Board(crate::gui::components::board_view::BoardMessage::Scrolled(_))
                | Message::Archive(crate::gui::components::archive_view::ArchiveMessage::Scrolled(
                    _
                ))
                | Message::PostBoundsResolved { .. }
                | Message::ScrollSelectedToTopResolved { .. }
                | Message::ScrollSelectedToBottomResolved { .. }
                | Message::ExpandBoundsResolved { .. }
                | Message::CollapseBoundsResolved { .. }
                | Message::MediaExpandedBoundsResolved(_)
                | Message::ExpandedMediaPlacementResolved { .. }
                | Message::AnimationTick
                | Message::ModifiersChanged(_)
                | Message::WindowResized { .. }
                | Message::DragCursorMoved { .. }
                | Message::DragCursorLeftWindow(_)
                | Message::SidebarResized(_)
        );
        let prev_tree = may_mutate_tree.then(|| self.tab_tree.clone());
        let task = self.update_inner(message);
        if let Some(prev_tree) = prev_tree
            && self.tab_tree != prev_tree
        {
            self.sync_and_save_session();
        }
        task
    }

    fn update_inner(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AutoUpdateTick => {
                let storage_dir = self.settings.storage_directory.clone();
                let global_default = self.settings.auto_update_threads;
                let interval_secs = self.settings.effective_auto_update_interval_secs();
                let now = std::time::Instant::now();
                let mut tasks = Vec::new();

                let candidates: Vec<(crate::model::tab::TabId, String, u64)> = self
                    .tab_tree
                    .nodes
                    .iter()
                    .chain(
                        self.app_windows
                            .values()
                            .flat_map(|w| w.tab_tree.nodes.iter()),
                    )
                    .filter_map(|(&tab_id, node)| {
                        if node.is_dead() {
                            return None;
                        }
                        if let TabKind::View(ChanRoute::Thread {
                            board_code,
                            thread_no,
                            ..
                        }) = &node.kind
                        {
                            Some((tab_id, board_code.clone(), *thread_no))
                        } else {
                            None
                        }
                    })
                    .collect();

                for (tab_id, board_code, thread_no) in candidates {
                    let is_private = self.is_tab_private(tab_id);
                    let state = self.tab_states.entry(tab_id).or_default();
                    if !state.is_auto_update_due(global_default, interval_secs, now) {
                        continue;
                    }
                    state.reset_refresh_timer();
                    state.is_auto_updating = true;
                    let b = board_code;
                    let t_no = thread_no;
                    let s_dir = if is_private {
                        None
                    } else {
                        Some(storage_dir.clone())
                    };
                    tasks.push(Task::perform(
                        async move {
                            let client = ChanClient::new(ChanSite::four_chan());
                            let res = client
                                .fetch_thread(&b, t_no, s_dir.as_deref())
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
            Message::AnimationTick => Task::none(),
            Message::MediaDownloadTick => {
                crate::model::archive_store::ArchiveStore::invalidate_negative_media_caches();
                let _ = crate::model::api::client::take_media_updated();
                Task::none()
            }
            Message::GifLoaded { path, animation } => {
                if let Ok(anim) = animation {
                    self.gif_cache.insert(path, anim);
                    for state in self.tab_states.values() {
                        if !state.expanded_media.is_empty()
                            && let Ok(mut guard) = state.measured_layout_cache.write()
                        {
                            guard.card_heights.clear();
                            guard.card_widths.clear();
                        }
                    }
                }
                Task::none()
            }
            Message::ThreadAutoUpdated { tab_id, result, .. } => {
                self.apply_thread_fetch_result(tab_id, result, true)
            }
            Message::OriginalMediaDownloaded { tab_id, post_no, result } => {
                crate::model::archive_store::ArchiveStore::invalidate_negative_media_caches();
                if let Some(state) = self.tab_states.get(&tab_id)
                    && let Ok(mut guard) = state.measured_layout_cache.write()
                {
                    guard.card_heights.remove(&post_no);
                    guard.card_widths.remove(&post_no);
                }
                if let Ok(path) = &result
                    && path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("gif")).unwrap_or(false)
                        && !self.gif_cache.contains_key(path)
                            && let Ok(anim) = crate::gui::gif::GifAnimation::load_from_file(path) {
                                self.gif_cache.insert(path.clone(), anim);
                            }
                if result.is_ok()
                    && Some(tab_id) == self.tab_tree.active_tab_id
                    && let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone())
                    && let Some(state) = self.tab_states.get_mut(&tab_id)
                    && let Some(exp_path) = state
                        .expanded_media
                        .iter()
                        .find(|p| p.last() == Some(&post_no))
                        .cloned()
                    && state.is_focused_media_path(&tab_kind, &exp_path, &self.compiled_filters)
                {
                    state.pending_media_check_path = Some(exp_path);
                }
                Task::none()
            }
            Message::CopyMediaReady {
                result,
                clipboard_content,
                ..
            } => {
                crate::model::archive_store::ArchiveStore::invalidate_negative_media_caches();
                if let Ok(path) = &result
                    && path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("gif")).unwrap_or(false)
                        && !self.gif_cache.contains_key(path)
                            && let Ok(anim) = crate::gui::gif::GifAnimation::load_from_file(path) {
                                self.gif_cache.insert(path.clone(), anim);
                            }
                if let Some(content) = clipboard_content {
                    self.last_clipboard_content = Some(content.clone());
                    if self.plugin_ctx.is_some() {
                        self.pending_outcome.clipboard_write = Some(content);
                        return Task::none();
                    }
                    return iced::clipboard::write(content).discard();
                }
                Task::none()
            }
            Message::PostBoundsResolved {
                placement,
                is_nav_down,
                scroller_id,
            } => self.apply_resolved_scroll_bounds(
                placement,
                scroller_id,
                ScrollAlignmentMode::FocusStep {
                    is_down: is_nav_down,
                },
                true,
            ),
            Message::ProcessPendingFrameLifecycle | Message::ProcessPendingScroll => {
                self.process_pending_frame_request()
            }
            Message::CheckMediaExpandedBounds(path) => {
                if let Some(id) = self.tab_tree.active_tab_id
                    && let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone())
                {
                    return self.check_expanded_media_bounds_task(id, &tab_kind, path);
                }
                let target_id = crate::gui::components::post_card::post_media_id(&path);
                iced::advanced::widget::operate(find_bounds(target_id))
                    .map(Message::MediaExpandedBoundsResolved)
            }
            Message::MediaExpandedBoundsResolved(placement) => {
                let scroller_id = self
                    .tab_tree
                    .get_active_tab()
                    .and_then(|tab| Self::scroller_id_for_kind(&tab.kind))
                    .unwrap_or_else(|| Id::new(THREAD_SCROLLABLE_ID));
                self.apply_resolved_scroll_bounds(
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
                placement,
                is_expanded,
                is_selected_post,
                scroller_id,
            ),
            Message::ExpandBoundsResolved {
                placement,
                scroller_id,
            } => self.apply_resolved_scroll_bounds(
                placement,
                scroller_id,
                ScrollAlignmentMode::ExpandedCard,
                false,
            ),
            Message::CollapseBoundsResolved {
                placement,
                scroller_id,
            } => self.apply_resolved_scroll_bounds(
                placement,
                scroller_id,
                ScrollAlignmentMode::CollapsedCard,
                false,
            ),
            Message::ScrollSelectedToTopResolved {
                placement,
                scroller_id,
            } => self.apply_resolved_scroll_bounds(
                placement,
                scroller_id,
                ScrollAlignmentMode::AlignEdge { align_top: true },
                true,
            ),
            Message::ScrollSelectedToBottomResolved {
                placement,
                scroller_id,
            } => self.apply_resolved_scroll_bounds(
                placement,
                scroller_id,
                ScrollAlignmentMode::AlignEdge { align_top: false },
                true,
            ),
            Message::KeyPressed {
                key,
                code,
                modifiers,
                is_input_focused,
            } => {
                self.current_modifiers = modifiers;
                let qr_target = self.quick_reply_target_tab_id();
                let (qr_open, qr_captcha_focused, qr_captcha_complete) = qr_target
                    .and_then(|id| self.tab_states.get(&id))
                    .map(|s| {
                        (
                            s.draft.is_open,
                            s.draft.is_open && s.draft.captcha_focused,
                            s.draft.is_captcha_complete(),
                        )
                    })
                    .unwrap_or((false, false, false));
                let delete_confirm_has_file = self
                    .tab_tree
                    .active_tab_id
                    .and_then(|id| self.tab_states.get(&id))
                    .and_then(|s| s.delete_confirm.as_ref())
                    .map(|c| c.has_file);

                let ctx = KeyPressContext {
                    settings_open: self.settings_modal.is_open,
                    delete_confirm_has_file,
                    qr_open,
                    qr_captcha_focused,
                    qr_captcha_complete,
                    is_input_focused,
                };

                use crate::gui::components::quick_reply::QuickReplyMessage;
                use crate::gui::components::settings_modal::{SettingsMessage, SettingsTab};
                let input = crate::gui::app::key_press_input_from_iced(&key, &code, &modifiers);
                match resolve_key_press(&input, ctx, &self.compiled_keybinds) {
                    KeyPressAction::None => Task::none(),
                    KeyPressAction::Command(cmd) => self.update(Message::CommandTriggered(cmd)),
                    KeyPressAction::FocusWidget { reverse } => {
                        if reverse {
                            iced::widget::operation::focus_previous()
                        } else {
                            iced::widget::operation::focus_next()
                        }
                    }
                    KeyPressAction::SettingsCycleTab { next } => {
                        let tab = if next {
                            self.settings_modal.active_tab.next()
                        } else {
                            self.settings_modal.active_tab.prev()
                        };
                        self.update(Message::Settings(SettingsMessage::TabSelected(tab)))
                    }
                    KeyPressAction::SettingsSelectTabIndex(idx) => {
                        if let Some(tab) = SettingsTab::from_index(idx) {
                            self.update(Message::Settings(SettingsMessage::TabSelected(tab)))
                        } else {
                            Task::none()
                        }
                    }
                    KeyPressAction::ConfirmDelete { image_only } => self
                        .handle_quick_reply_message(QuickReplyMessage::ConfirmDelete {
                            image_only,
                        }),
                    KeyPressAction::QrPasteOrAttachClipboard => self
                        .handle_quick_reply_message(QuickReplyMessage::PasteOrAttachClipboard),
                    KeyPressAction::QrToggleSage => {
                        self.handle_quick_reply_message(QuickReplyMessage::ToggleSage)
                    }
                    KeyPressAction::QrToggleSpoiler => {
                        let cur = qr_target
                            .and_then(|id| self.tab_states.get(&id))
                            .map(|s| s.draft.spoiler)
                            .unwrap_or(false);
                        self.handle_quick_reply_message(QuickReplyMessage::ToggleSpoiler(!cur))
                    }
                    KeyPressAction::QrToggleRandomizeFilename => {
                        let cur = qr_target
                            .and_then(|id| self.tab_states.get(&id))
                            .map(|s| s.draft.randomize_filename)
                            .unwrap_or(false);
                        self.handle_quick_reply_message(
                            QuickReplyMessage::ToggleRandomizeFilename(!cur),
                        )
                    }
                    KeyPressAction::QrTogglePin => {
                        self.handle_quick_reply_message(QuickReplyMessage::TogglePin)
                    }
                    KeyPressAction::QrToggleDetach => {
                        if self.quick_reply_window.detached_window_id.is_some() {
                            self.handle_quick_reply_message(QuickReplyMessage::DockToMainWindow)
                        } else {
                            self.handle_quick_reply_message(QuickReplyMessage::DetachToWindow)
                        }
                    }
                    KeyPressAction::CaptchaUnfocus => {
                        self.handle_quick_reply_message(QuickReplyMessage::SetCaptchaFocus(false))
                    }
                    KeyPressAction::CaptchaSelectDigit(digit_1_to_9) => {
                        if let Some(tid) = qr_target {
                            let _ = self
                                .tab_states
                                .entry(tid)
                                .or_default()
                                .draft
                                .select_captcha_digit(digit_1_to_9);
                        }
                        Task::none()
                    }
                    KeyPressAction::CaptchaMoveFocus { dx, dy } => {
                        self.handle_quick_reply_message(QuickReplyMessage::CaptchaMoveFocus {
                            dx,
                            dy,
                        })
                    }
                    KeyPressAction::CaptchaPrevTask => {
                        self.handle_quick_reply_message(QuickReplyMessage::CaptchaPrevTask)
                    }
                    KeyPressAction::CaptchaActivateFocused => {
                        self.handle_quick_reply_message(QuickReplyMessage::CaptchaActivateFocused)
                    }
                    KeyPressAction::CaptchaSubmit => {
                        self.handle_quick_reply_message(QuickReplyMessage::Submit)
                    }
                }
            }
            Message::ModifiersChanged(modifiers) => {
                self.current_modifiers = modifiers;
                Task::none()
            }
            Message::TabBlinkTick => {
                if let Some(ref b) = self.tab_blink
                    && b.start_time.elapsed() >= std::time::Duration::from_millis(700) {
                        self.tab_blink = None;
                    }
                Task::none()
            }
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
                        if let Some(state) = self.tab_states.get_mut(&tab_id) {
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
                            if self.plugin_ctx.is_some() {
                                self.pending_outcome.clipboard_write = Some(content);
                                return expire_task;
                            }
                            return Task::batch([
                                iced::clipboard::write(content).discard(),
                                expire_task,
                            ]);
                        }
                        expire_task
                    }
                    Err(err) => {
                        if let Some(state) = self.tab_states.get_mut(&tab_id) {
                            state.set_screenshot_status(Some(format!("⚠ {}", err)));
                        }
                        expire_task
                    }
                }
            }
            Message::ExpireScreenshotStatus(tab_id) => {
                if let Some(state) = self.tab_states.get_mut(&tab_id) {
                    state.expire_screenshot_status_if_older_than(
                        std::time::Instant::now(),
                        std::time::Duration::from_millis(2800),
                    );
                }
                Task::none()
            }
            Message::CommandTriggered(cmd) => self.handle_command(cmd),
            Message::Sidebar(sidebar_msg) => self.handle_sidebar_message(sidebar_msg),
            Message::TabSelected(tab_id) => {
                self.context_menu_tab = None;
                self.tab_tree.select_tab(tab_id);
                self.switch_to_active_tab()
            }
            Message::SidebarResizeStarted => {
                self.is_resizing_sidebar = true;
                Task::none()
            }
            Message::SidebarResized(x) => {
                if self.is_resizing_sidebar {
                    self.settings.sidebar_width = x.clamp(140.0, 700.0);
                }
                Task::none()
            }
            Message::SidebarResizeEnded => {
                self.is_resizing_sidebar = false;
                let _ = self.settings.save();
                Task::none()
            }
            Message::SidebarResizeReset => {
                self.settings.sidebar_width = 250.0;
                let _ = self.settings.save();
                Task::none()
            }
            Message::Settings(settings_msg) => self.handle_settings_message(settings_msg),
            Message::NavigateBack => self.navigate_tab_back(),
            Message::NavigateForward => self.navigate_tab_forward(),
            Message::RefreshCurrentTab => self.manual_refresh_active_tab(),
            Message::BoardLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(data) = result {
                    self.load_you_posts_for_tab(tab_id);
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.board_data = Some(data);
                    state.ensure_comment_contents();
                    state.scroll_y = 0.0;
                    self.ensure_focused_item_visible(tab_id);
                    return scroll_to(Id::new(BOARD_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                }
                Task::none()
            }
            Message::ThreadLoaded { tab_id, result } => {
                self.apply_thread_fetch_result(tab_id, result, false)
            }
            Message::MergedLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(posts) = result {
                    self.load_you_posts_for_tab(tab_id);
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.merged_posts = posts;
                    state.ensure_comment_contents();
                }
                Task::none()
            }
            Message::CatalogLoaded { tab_id, result } => {
                self.is_refreshing = false;
                if let Ok(catalog) = result {
                    let all_threads: Vec<_> = crate::model::api::CatalogExt::all_threads(catalog.as_slice()).into_iter().cloned().collect();
                    let state = self.tab_states.entry(tab_id).or_default();
                    state.catalog_data = Some(all_threads);
                    state.ensure_comment_contents();
                    state.scroll_y = 0.0;
                    self.ensure_focused_item_visible(tab_id);
                    return scroll_to(Id::new(crate::gui::components::catalog_view::CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                }
                Task::none()
            }
            Message::CatalogSortChanged(sort) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.catalog_sort = sort;
                    state.focused_idx = 0;
                    self.ensure_focused_item_visible(id);
                    return scroll_to(Id::new(crate::gui::components::catalog_view::CATALOG_SCROLLABLE_ID), AbsoluteOffset { x: 0.0, y: 0.0 }, iced::widget::operation::Animation::Instant);
                }
                Task::none()
            }
            Message::OpenCatalog { board_code } => {
                let clean_board = board_code.trim_matches('/').to_lowercase();
                if let Some(active_id) = self.tab_tree.active_tab_id {
                    let (site, was_non_page_one_board) = match self
                        .tab_tree
                        .get_node(active_id)
                        .map(|n| &n.kind)
                    {
                        Some(TabKind::View(ChanRoute::Board { page, site, .. })) => (site.clone(), *page != 1),
                        Some(TabKind::View(ChanRoute::Catalog { site, .. })) => (site.clone(), false),
                        _ => ("4chan".to_string(), false),
                    };
                    let new_title = format!("/{}/ - Catalog", clean_board);
                    let new_route = ChanRoute::Catalog {
                        board_code: clean_board,
                        site,
                    };
                    self.tab_tree.replace_tab_in_place(
                        active_id,
                        new_title.clone(),
                        TabKind::View(new_route.clone()),
                    );
                    self.last_activated_route.insert(active_id, new_route.clone());
                    if self.plugin_ctx.is_some() {
                        self.pending_outcome.route_updates.push(
                            bough_iced::RouteInPlaceUpdate {
                                tab_id: active_id,
                                route: new_route,
                                new_title: Some(new_title),
                                record_history: false,
                            },
                        );
                    }
                    if let Some(state) = self.tab_states.get_mut(&active_id) {
                        if was_non_page_one_board {
                            state.board_data = None;
                        }
                        state.scroll_y = 0.0;
                        state.focused_idx = 0;
                        state.focused_nested_path = None;
                    }
                } else if self.plugin_ctx.is_some() {
                    let new_title = format!("/{}/ - Catalog", clean_board);
                    self.pending_outcome.nav_actions.push((
                        None,
                        bough_core::NavAction::OpenNew {
                            route: ChanRoute::Catalog {
                                board_code: clean_board,
                                site: "4chan".to_string(),
                            },
                            title: new_title,
                        },
                    ));
                    return Task::none();
                } else {
                    self.tab_tree.add_tab(
                        None,
                        format!("/{}/ - Catalog", clean_board),
                        TabKind::View(ChanRoute::Catalog {
                            board_code: clean_board,
                            site: "4chan".to_string(),
                        }),
                    );
                }
                self.switch_to_active_tab()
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
                let replace_target = self
                    .tab_tree
                    .active_tab_id
                    .filter(|&id| self.tab_tree.is_replaceable_blank_tab(id));
                if self.plugin_ctx.is_some() {
                    self.pending_outcome.nav_actions.push((
                        replace_target,
                        bough_core::NavAction::OpenNew {
                            route: ChanRoute::Archive {
                                board_code: clean_board,
                            },
                            title,
                        },
                    ));
                    return Task::none();
                }
                let want_private = self.tab_tree.is_private_context(replace_target);
                let tab_id = self.tab_tree.open_or_replace_blank(
                    replace_target,
                    title,
                    TabKind::View(ChanRoute::Archive {
                        board_code: clean_board,
                    }),
                );
                if want_private
                    && let Some(node) = self.tab_tree.nodes.get_mut(&tab_id)
                {
                    node.is_private = true;
                }
                self.tab_states_reset_for_replaced_tab(tab_id);
                self.switch_to_active_tab()
            }
            Message::ArchiveThreadsLoaded { tab_id, result } => {
                self.is_refreshing = false;
                match result {
                    Ok((threads, boards)) => {
                        let state = self.tab_states.entry(tab_id).or_default();
                        state.archive_threads = Some(threads);
                        state.archive_boards = boards;
                        state.ensure_comment_contents();
                    }
                    Err(e) => {
                        tracing::error!(tab_id, error = %e, "Failed to load archive threads");
                    }
                }
                Task::none()
            }
            Message::ArchiveRescanComplete { tab_id, result } => {
                self.is_refreshing = false;
                let state = self.tab_states.entry(tab_id).or_default();
                state.is_scanning = false;
                match result {
                    Ok((report, threads, boards)) => {
                        state.archive_threads = Some(threads);
                        state.archive_boards = boards;
                        state.ensure_comment_contents();
                        state.scan_status_message = Some(format!(
                            "Scan complete: {} threads indexed in {:.2?}",
                            report.threads_found, report.duration
                        ));
                    }
                    Err(e) => {
                        tracing::error!(tab_id, error = %e, "Archive rescan failed");
                        state.scan_status_message = Some(format!("Scan error: {}", e));
                    }
                }
                Task::none()
            }
            Message::Catalog(cat_msg) => self.handle_catalog_message(cat_msg),
            Message::Archive(archive_msg) => self.handle_archive_message(archive_msg),
            Message::Board(board_msg) => self.handle_board_message(board_msg),
            Message::PostStream(post_stream_msg) => self.handle_post_stream_message(post_stream_msg),
            Message::SearchBar(search_msg) => self.handle_search_message(search_msg),
            Message::QuickReply(qr_msg) => self.handle_quick_reply_message(qr_msg),
            Message::MainWindowOpened(id) => {
                self.main_window_id = Some(id);
                if !self.app_window_order.contains(&id) {
                    self.app_window_order.insert(0, id);
                }
                self.query_all_app_window_positions()
            }
            Message::AppWindowOpened(_id) => self.query_all_app_window_positions(),
            Message::WindowPositionUpdated {
                window_id,
                position,
            } => {
                if Some(window_id) == self.main_window_id {
                    if position.is_some() {
                        self.window_position = position;
                    }
                } else if let Some(w) = self.app_windows.get_mut(&window_id)
                    && position.is_some()
                {
                    w.window_position = position;
                }
                Task::none()
            }
            Message::WindowFocused(window_id) => {
                if self.dragged_tab.is_none()
                    && self.is_app_window(window_id)
                    && self.main_window_id != Some(window_id)
                {
                    self.focus_app_window(window_id);
                }
                Task::none()
            }
            Message::WindowScoped(window_id, inner_msg) => {
                if let Message::Sidebar(
                    crate::gui::components::sidebar::SidebarMessage::DragOver(target),
                ) = *inner_msg
                {
                    if let Some(dragged_id) = self.dragged_tab
                        && let Some(target_tree) = self.tab_tree_for_window(window_id)
                        && (target.position
                            == crate::gui::components::sidebar::DropPosition::RootEnd
                            || (dragged_id != target.target_id
                                && !target_tree.is_descendant(dragged_id, target.target_id)))
                    {
                        self.drop_target = Some(target);
                        self.drop_target_window = Some(window_id);
                        self.drag_outside_sidebar = false;
                    }
                    return Task::none();
                }
                if let Message::Sidebar(
                    crate::gui::components::sidebar::SidebarMessage::DragLeave,
                ) = *inner_msg
                {
                    if self.drop_target_window == Some(window_id) {
                        self.drop_target = None;
                    }
                    return Task::none();
                }
                if let Message::Sidebar(crate::gui::components::sidebar::SidebarMessage::Drop) =
                    *inner_msg
                {
                    let target_win = self.drop_target_window.unwrap_or(window_id);
                    if self.is_app_window(target_win) && self.main_window_id != Some(target_win) {
                        self.focus_app_window(target_win);
                    }
                    return self.update(*inner_msg);
                }
                if self.is_app_window(window_id) && self.main_window_id != Some(window_id) {
                    self.focus_app_window(window_id);
                }
                self.update(*inner_msg)
            }
            Message::DragCursorMoved {
                window_id,
                position,
            } => {
                let mut promotion_task = Task::none();
                if self.dragged_tab.is_none()
                    && let Some(pending_id) = self.pending_drag_tab
                    && self.is_app_window(window_id)
                {
                    if let Some(origin) = self.pending_drag_origin {
                        let dx = position.x - origin.x;
                        let dy = position.y - origin.y;
                        if (dx * dx + dy * dy).sqrt() >= 5.0 {
                            self.pending_drag_tab = None;
                            self.pending_drag_origin = None;
                            self.dragged_tab = Some(pending_id);
                            self.drop_target = None;
                            self.drop_target_window = None;
                            self.drag_outside_sidebar = false;
                            promotion_task = self.query_all_app_window_positions();
                        }
                    } else {
                        self.pending_drag_origin = Some(position);
                    }
                }

                if let Some(dragged_id) = self.dragged_tab
                    && self.is_app_window(window_id)
                {
                    let configured_w = if self.settings.sidebar_width < 100.0 {
                        250.0
                    } else {
                        self.settings.sidebar_width
                    };
                    let (sidebar_vis, win_w, win_h, src_win_pos) = self
                        .window_geometry(window_id)
                        .unwrap_or((true, self.window_width, self.window_height, None));
                    let sidebar_w = if sidebar_vis { configured_w } else { 0.0 };
                    let in_window = position.x >= 0.0
                        && position.y >= 0.0
                        && position.x <= win_w
                        && position.y <= win_h;
                    let in_own_sidebar = sidebar_vis && in_window && position.x <= sidebar_w + 16.0;

                    let mut resolved_sidebar: Option<(iced::window::Id, iced::Point, bool)> =
                        if in_own_sidebar {
                            Some((window_id, position, false))
                        } else {
                            None
                        };

                    if resolved_sidebar.is_none()
                        && let Some(src_pos) = src_win_pos
                    {
                        let mut candidate_windows = Vec::new();
                        if let Some(main_id) = self.main_window_id
                            && main_id != window_id
                        {
                            candidate_windows.push(main_id);
                        }
                        for &wid in &self.app_window_order {
                            if wid != window_id && !candidate_windows.contains(&wid) {
                                candidate_windows.push(wid);
                            }
                        }
                        for &wid in self.app_windows.keys() {
                            if wid != window_id && !candidate_windows.contains(&wid) {
                                candidate_windows.push(wid);
                            }
                        }
                        for other_id in candidate_windows {
                            if let Some((other_vis, other_w, other_h, Some(other_pos))) =
                                self.window_geometry(other_id)
                            {
                                let local_pos = iced::Point::new(
                                    position.x + (src_pos.x - other_pos.x),
                                    position.y + (src_pos.y - other_pos.y),
                                );
                                let in_other_win = local_pos.x >= 0.0
                                    && local_pos.y >= 0.0
                                    && local_pos.x <= other_w
                                    && local_pos.y <= other_h;
                                let other_sidebar_w = if other_vis { configured_w } else { 0.0 };
                                if other_vis
                                    && in_other_win
                                    && local_pos.x <= other_sidebar_w + 16.0
                                {
                                    resolved_sidebar = Some((other_id, local_pos, true));
                                    break;
                                }
                            }
                        }
                    }

                    if let Some((target_win_id, local_pos, is_mapped_cross_window)) =
                        resolved_sidebar
                    {
                        self.drag_outside_sidebar = false;
                        let switched_window = self.drop_target_window != Some(target_win_id);
                        self.drop_target_window = Some(target_win_id);
                        if (is_mapped_cross_window || switched_window || self.drop_target.is_none())
                            && let Some(target_tree) = self.tab_tree_for_window(target_win_id)
                        {
                            self.drop_target =
                                crate::gui::components::sidebar::Sidebar::hit_test_drop_target(
                                    target_tree,
                                    dragged_id,
                                    local_pos.y,
                                );
                        }
                    } else {
                        let target_has_screen_pos = self
                            .drop_target_window
                            .and_then(|tw| self.window_geometry(tw))
                            .and_then(|(_, _, _, pos)| pos)
                            .is_some();
                        if self.drop_target_window.is_none()
                            || self.drop_target_window == Some(window_id)
                            || (src_win_pos.is_some() && target_has_screen_pos)
                        {
                            self.drop_target = None;
                            self.drop_target_window = None;
                            self.drag_outside_sidebar = true;
                        }
                    }
                }
                promotion_task
            }
            Message::DragCursorLeftWindow(window_id) => {
                if self.dragged_tab.is_some()
                    && self.is_app_window(window_id)
                    && (self.drop_target_window.is_none()
                        || self.drop_target_window == Some(window_id))
                {
                    self.drop_target = None;
                    self.drop_target_window = None;
                    self.drag_outside_sidebar = true;
                }
                Task::none()
            }
            Message::QuickReplyWindowOpened(id) => {
                self.quick_reply_window.detached_window_id = Some(id);
                iced::widget::operation::focus(Id::new(
                    crate::gui::components::quick_reply::QUICK_REPLY_COMMENT_INPUT_ID,
                ))
            }
            Message::SettingsWindowOpened(id) => {
                self.settings_window_id = Some(id);
                Task::none()
            }
            Message::WindowClosed(id) => {
                if Some(id) == self.settings_window_id {
                    self.settings_window_id = None;
                    self.settings_modal.close();
                    return Task::none();
                }
                if Some(id) == self.quick_reply_window.detached_window_id {
                    self.quick_reply_window.detached_window_id = None;
                    if let Some(target_id) = self.quick_reply_target_tab_id() {
                        self.tab_states.entry(target_id).or_default().draft.is_open = false;
                    }
                    self.quick_reply_window.pinned_tab_id = None;
                    return Task::none();
                }
                if Some(id) == self.main_window_id {
                    if self.app_windows.is_empty() {
                        self.sync_and_save_session();
                        self.clear_all_private_history_and_media();
                        return iced::exit();
                    }
                    let was_private_win = self.tab_tree.is_private_window;
                    let snapshot = self.tab_tree.to_window_snapshot(
                        self.window_width as u32,
                        self.window_height as u32,
                        self.sidebar_visible,
                    );
                    let removed_ids: Vec<_> = self.tab_tree.nodes.keys().copied().collect();
                    for tid in &removed_ids {
                        if let Some(session) = self.tab_states.remove(tid) {
                            self.closed_tab_sessions.insert(*tid, session);
                        }
                        if self.quick_reply_window.pinned_tab_id == Some(*tid) {
                            self.quick_reply_window.pinned_tab_id = None;
                        }
                    }
                    let next_win_id = self
                        .app_window_order
                        .iter()
                        .copied()
                        .find(|wid| *wid != id && self.app_windows.contains_key(wid))
                        .or_else(|| self.app_windows.keys().next().copied());
                    if let Some(next_id) = next_win_id {
                        self.focus_app_window(next_id);
                        self.app_windows.remove(&id);
                        self.app_window_order.retain(|&w| w != id);
                        if was_private_win && !self.has_any_open_private_window() {
                            self.cleanup_private_history_if_last_private_window_closed();
                        } else {
                            self.tab_tree.push_closed_window(snapshot);
                            self.prune_closed_tab_sessions();
                        }
                        self.sync_and_save_session();
                    }
                    return Task::none();
                }
                if let Some(closed_win) = self.app_windows.remove(&id) {
                    let was_private_win = closed_win.tab_tree.is_private_window;
                    self.app_window_order.retain(|&w| w != id);
                    for &tid in closed_win.tab_tree.nodes.keys() {
                        if let Some(session) = self.tab_states.remove(&tid) {
                            self.closed_tab_sessions.insert(tid, session);
                        }
                        if self.quick_reply_window.pinned_tab_id == Some(tid) {
                            self.quick_reply_window.pinned_tab_id = None;
                        }
                    }
                    if was_private_win && !self.has_any_open_private_window() {
                        self.cleanup_private_history_if_last_private_window_closed();
                    } else {
                        let snapshot = closed_win.tab_tree.to_window_snapshot(
                            closed_win.window_width as u32,
                            closed_win.window_height as u32,
                            closed_win.sidebar_visible,
                        );
                        self.tab_tree.push_closed_window(snapshot);
                        self.prune_closed_tab_sessions();
                    }
                    self.sync_and_save_session();
                }
                Task::none()
            }
            Message::FileDropped(path) => {
                if let Some(target_id) = self.quick_reply_target_tab_id() {
                    let is_open = self
                        .tab_states
                        .get(&target_id)
                        .map(|s| s.draft.is_open)
                        .unwrap_or(false);
                    if is_open
                        || self.detached_qr_open
                        || self.quick_reply_window.detached_window_id.is_some()
                    {
                        let draft = &mut self.tab_states.entry(target_id).or_default().draft;
                        draft.clipboard_image_png = None;
                        draft.file_path = Some(path);
                        draft.status_info = Some("✓ Attached dropped file".to_string());
                    }
                }
                Task::none()
            }
            Message::WindowResized {
                window_id,
                width,
                height,
            } => {
                if window_id.is_some() && window_id == self.settings_window_id {
                    let w = width.max(540.0);
                    let h = height.max(420.0);
                    self.settings_window_width = w;
                    self.settings_window_height = h;
                    if (self.settings.settings_window_width - w).abs() > 0.5
                        || (self.settings.settings_window_height - h).abs() > 0.5
                    {
                        self.settings.settings_window_width = w;
                        self.settings.settings_window_height = h;
                        let _ = self.settings.save();
                    }
                    return Task::none();
                }
                if window_id.is_some() && window_id == self.quick_reply_window.detached_window_id {
                    let w = width.max(320.0);
                    let h = height.max(240.0);
                    self.quick_reply_window.width = w;
                    self.quick_reply_window.height = h;
                    if (self.settings.quick_reply_width - w).abs() > 0.5
                        || (self.settings.quick_reply_height - h).abs() > 0.5
                    {
                        self.settings.quick_reply_width = w;
                        self.settings.quick_reply_height = h;
                        let _ = self.settings.save();
                    }
                    return Task::none();
                }
                if let Some(wid) = window_id
                    && let Some(win) = self.app_windows.get_mut(&wid)
                {
                    win.window_width = width;
                    win.window_height = height;
                    let sidebar_w = if win.sidebar_visible {
                        if self.settings.sidebar_width < 100.0 {
                            250.0
                        } else {
                            self.settings.sidebar_width
                        }
                    } else {
                        0.0
                    };
                    let vp_w = (width - sidebar_w).max(400.0);
                    let vp_h = (height - 80.0).max(300.0);
                    for &tid in win.tab_tree.nodes.keys() {
                        if let Some(state) = self.tab_states.get_mut(&tid) {
                            state.viewport_width = vp_w;
                            state.viewport_height = vp_h;
                        }
                    }
                    return Task::none();
                }
                if self.main_window_id.is_some()
                    && window_id.is_some()
                    && window_id != self.main_window_id
                {
                    return Task::none();
                }
                self.window_width = width;
                self.window_height = height;
                let sidebar_w = if self.sidebar_visible {
                    if self.settings.sidebar_width < 100.0 {
                        250.0
                    } else {
                        self.settings.sidebar_width
                    }
                } else {
                    0.0
                };
                let vp_w = (width - sidebar_w).max(400.0);
                let vp_h = (height - 80.0).max(300.0);
                if self.app_windows.is_empty() {
                    for state in self.tab_states.values_mut() {
                        state.viewport_width = vp_w;
                        state.viewport_height = vp_h;
                    }
                } else {
                    for &tid in self.tab_tree.nodes.keys() {
                        if let Some(state) = self.tab_states.get_mut(&tid) {
                            state.viewport_width = vp_w;
                            state.viewport_height = vp_h;
                        }
                    }
                }
                self.default_state.viewport_width = vp_w;
                self.default_state.viewport_height = vp_h;
                Task::none()
            }
        }
    }

    pub(crate) fn handle_catalog_message(&mut self, msg: crate::gui::components::catalog_view::CatalogMessage) -> Task<Message> {
        use crate::gui::components::catalog_view::CatalogMessage;
        match msg {
            CatalogMessage::OpenThread { board_code, thread_no, title } => {
                if self.current_modifiers.control() {
                    self.open_child_thread_tab_in_background(board_code, thread_no, title)
                } else {
                    self.open_child_thread_tab(board_code, thread_no, title)
                }
            }
            CatalogMessage::OpenThreadBackground { board_code, thread_no, title } => {
                self.open_child_thread_tab_in_background(board_code, thread_no, title)
            }
            CatalogMessage::SortChanged(sort) => {
                self.update(Message::CatalogSortChanged(sort))
            }
            CatalogMessage::FilterChanged(query) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.search_filter = query;
                    state.focused_idx = 0;
                    self.ensure_focused_item_visible(id);
                }
                Task::none()
            }
            CatalogMessage::ThreadFocused(idx) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.focused_idx = idx;
                }
                Task::none()
            }
            CatalogMessage::Refresh => {
                self.manual_refresh_active_tab()
            }
            CatalogMessage::BackToBoard => {
                if let Some((active_id, board_code, site)) =
                    self.tab_tree.get_active_tab().and_then(|tab| {
                        if let TabKind::View(ChanRoute::Catalog { board_code, site }) = &tab.kind {
                            Some((tab.id, board_code.clone(), site.clone()))
                        } else {
                            None
                        }
                    })
                {
                    let clean_board = board_code.trim_matches('/').to_lowercase();
                    let new_title = format!("/{}/ - Board", clean_board);
                    let new_route = ChanRoute::Board {
                        board_code: clean_board,
                        page: 1,
                        site,
                    };
                    self.tab_tree.replace_tab_in_place(
                        active_id,
                        new_title.clone(),
                        TabKind::View(new_route.clone()),
                    );
                    self.last_activated_route.insert(active_id, new_route.clone());
                    if self.plugin_ctx.is_some() {
                        self.pending_outcome.route_updates.push(
                            bough_iced::RouteInPlaceUpdate {
                                tab_id: active_id,
                                route: new_route,
                                new_title: Some(new_title),
                                record_history: false,
                            },
                        );
                    }
                    if let Some(state) = self.tab_states.get_mut(&active_id) {
                        state.scroll_y = 0.0;
                        state.focused_idx = 0;
                        state.focused_nested_path = None;
                    }
                    return self.switch_to_active_tab();
                }
                Task::none()
            }
            CatalogMessage::ToggleQuickReply => {
                self.update(Message::CommandTriggered(
                    crate::model::command::AppCommand::ToggleQuickReply,
                ))
            }
        }
    }

    pub(crate) fn handle_archive_message(&mut self, msg: crate::gui::components::archive_view::ArchiveMessage) -> Task<Message> {
        use crate::gui::components::archive_view::ArchiveMessage;
        match msg {
            ArchiveMessage::OpenThread { board_code, thread_no, title } => {
                if self.current_modifiers.control() {
                    self.open_child_thread_tab_in_background(board_code, thread_no, title)
                } else {
                    self.open_child_thread_tab(board_code, thread_no, title)
                }
            }
            ArchiveMessage::OpenThreadBackground { board_code, thread_no, title } => {
                self.open_child_thread_tab_in_background(board_code, thread_no, title)
            }
            ArchiveMessage::DeleteThread { board_code, thread_no } => {
                let store = crate::model::archive_store::ArchiveStore::new(&self.settings.storage_directory);
                store.delete_thread(&board_code, thread_no);
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    if let Some(ref mut threads) = state.archive_threads {
                        threads.retain(|t| !(t.board == board_code && t.thread_no == thread_no));
                    }
                    state.scan_status_message = Some(format!("Deleted /{}/#{} and local files", board_code, thread_no));
                }
                Task::none()
            }
            ArchiveMessage::FilterChanged(q) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.search_filter = q;
                }
                Task::none()
            }
            ArchiveMessage::ToggleFullMediaOnly => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.archive_full_media_only = !state.archive_full_media_only;
                    state.focused_idx = 0;
                }
                Task::none()
            }
            ArchiveMessage::ToggleBoardPicker => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let current_board = self.tab_tree.get_active_tab().and_then(|tab| {
                        if let TabKind::View(ChanRoute::Archive { board_code }) = &tab.kind {
                            board_code.as_ref().map(|b| b.trim_start_matches('/').to_string())
                        } else {
                            None
                        }
                    });
                    let state = self.tab_states.entry(id).or_default();
                    state.toggle_archive_board_picker(current_board.as_deref());
                }
                Task::none()
            }
            ArchiveMessage::CloseBoardPicker => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.archive_board_picker_open = false;
                }
                Task::none()
            }
            ArchiveMessage::BoardSelected(selected) => {
                let board_code = if selected == "All Boards" || selected == "All" {
                    None
                } else {
                    Some(selected.trim_start_matches('/').to_lowercase())
                };
                if let Some(id) = self.tab_tree.active_tab_id {
                    let current_board = self.tab_tree.get_active_tab().and_then(|tab| {
                        if let TabKind::View(ChanRoute::Archive { board_code }) = &tab.kind {
                            board_code.as_ref().map(|b| b.trim_start_matches('/').to_lowercase())
                        } else {
                            None
                        }
                    });
                    let already_loaded = {
                        let state = self.tab_states.entry(id).or_default();
                        state.archive_board_picker_open = false;
                        current_board == board_code && state.archive_threads.is_some()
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
                    self.tab_tree.navigate_tab_in_place(
                        id,
                        new_title.clone(),
                        TabKind::View(new_route.clone()),
                    );
                    self.last_activated_route.insert(id, new_route.clone());
                    if self.plugin_ctx.is_some() {
                        self.pending_outcome.route_updates.push(
                            bough_iced::RouteInPlaceUpdate {
                                tab_id: id,
                                route: new_route,
                                new_title: Some(new_title),
                                record_history: true,
                            },
                        );
                    }
                    let state = self.tab_states.entry(id).or_default();
                    state.focused_idx = 0;
                    state.scroll_y = 0.0;
                    state.archive_threads = None;
                    self.is_refreshing = true;
                    return Task::batch([
                        scroll_to(
                            Id::new(crate::gui::components::archive_view::ARCHIVE_SCROLLABLE_ID),
                            AbsoluteOffset { x: 0.0, y: 0.0 },
                            iced::widget::operation::Animation::Instant,
                        ),
                        crate::gui::app::tasks::fetch_archive_threads(
                            id,
                            board_code,
                            self.settings.storage_directory.clone(),
                        ),
                    ]);
                }
                Task::none()
            }
            ArchiveMessage::RescanArchive => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let board_code = if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::View(ChanRoute::Archive { board_code }) = &tab.kind {
                            board_code.clone()
                    } else {
                        None
                    };
                    let state = self.tab_states.entry(id).or_default();
                    state.is_scanning = true;
                    state.scan_status_message = Some("Scanning archive directory...".to_string());
                    return crate::gui::app::tasks::rescan_archive_task(id, board_code, self.settings.storage_directory.clone(), false);
                }
                Task::none()
            }
            ArchiveMessage::RebuildDatabase => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let board_code = if let Some(tab) = self.tab_tree.get_active_tab()
                        && let TabKind::View(ChanRoute::Archive { board_code }) = &tab.kind {
                            board_code.clone()
                    } else {
                        None
                    };
                    let state = self.tab_states.entry(id).or_default();
                    state.is_scanning = true;
                    state.scan_status_message = Some("Rebuilding archive database...".to_string());
                    return crate::gui::app::tasks::rescan_archive_task(id, board_code, self.settings.storage_directory.clone(), true);
                }
                Task::none()
            }
            ArchiveMessage::ThreadFocused(idx) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.focused_idx = idx;
                    state.ensure_comment_content_at(idx);
                }
                Task::none()
            }
            ArchiveMessage::ToggleExpandMedia(thread_no) => {
                if let Some(id) = self.tab_tree.active_tab_id
                    && let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone())
                {
                    return self.toggle_media_at_path(id, &tab_kind, vec![thread_no], false);
                }
                Task::none()
            }
            ArchiveMessage::ToggleExpandComment(thread_no) => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let state = self.tab_states.entry(id).or_default();
                    state.toggle_comment_expansion(thread_no);
                    state.ensure_comment_content_for_post_no(thread_no);
                }
                Task::none()
            }
            ArchiveMessage::CommentAction { path, thread_no, action } => {
                if let Some(id) = self.tab_tree.active_tab_id {
                    let active_kind = self.tab_tree.get_active_tab().map(|t| t.kind.clone());
                    let outcome = {
                        let state = self.tab_states.entry(id).or_default();
                        state.apply_comment_action(active_kind.as_ref(), path, thread_no, action)
                    };
                    match outcome {
                        crate::gui::app::state::CommentInteractionOutcome::QuoteClicked(
                            crate::model::api::post::QuoteTarget::Url(url),
                        ) => {
                            if self.plugin_ctx.is_some() {
                                self.pending_outcome.cross_url_actions.push(
                                    bough_iced::CrossUrlRequest {
                                        source_tab: Some(id),
                                        url,
                                        mode: bough_iced::CrossUrlMode::OpenChild,
                                    },
                                );
                            } else {
                                let _ = crate::gui::video::open_native_player(&url);
                            }
                        }
                        crate::gui::app::state::CommentInteractionOutcome::ScrollDelta(delta) => {
                            return scroll_by(
                                Id::new(crate::gui::components::archive_view::ARCHIVE_SCROLLABLE_ID),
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
                if let Some(id) = self.tab_tree.active_tab_id {
                    let active_kind = self.tab_tree.get_active_tab().map(|t| t.kind.clone());
                    let font_scale = self.settings.post_font_scale;
                    let (realign_nav, view_mode) = {
                        let state = self.tab_states.entry(id).or_default();
                        let new_y = viewport.absolute_offset().y;
                        let y_unchanged = (state.scroll_y - new_y).abs() < 0.5;
                        let suppress_clamp =
                            std::mem::take(&mut state.suppress_next_scroll_focus_clamp);
                        state.scroll_y = new_y;
                        state.viewport_y = viewport.bounds.y;
                        state.viewport_height = viewport.bounds.height;
                        state.viewport_width = viewport.bounds.width;
                        state.content_height = viewport.content.height;
                        let inserted = state.ensure_comment_contents_for_scroll();
                        let nav = state.pending_scroll_realign.take().filter(|_| inserted);
                        if !suppress_clamp
                            && !y_unchanged
                            && nav.is_none()
                            && state.pending_scroll_realign.is_none()
                            && let Some(ref kind) = active_kind
                        {
                            state.clamp_focus_to_viewport(
                                kind,
                                &self.compiled_filters,
                                font_scale,
                            );
                        }
                        (nav, state.view_mode)
                    };
                    if let (Some(kind), Some(nav)) = (active_kind, realign_nav) {
                        return self.scroll_to_nav_target(&kind, view_mode, nav);
                    }
                }
                Task::none()
            }
        }
    }

    pub(crate) fn apply_resolved_scroll_bounds(
        &mut self,
        placement: Option<WidgetPlacement>,
        scroller_id: Id,
        mode: ScrollAlignmentMode,
        clear_realign: bool,
    ) -> Task<Message> {
        if let Some(placement) = placement
            && let Some(delta) = compute_placement_scroll_delta(&placement, mode)
        {
            if let Some(id) = self.tab_tree.active_tab_id {
                let state = self.tab_states.entry(id).or_default();
                if let Ok(guard) = state.measured_layout_cache.read()
                    && guard.total_content_height > 0.0
                {
                    state.content_height = guard.total_content_height;
                }
                let max_scroll = (state.content_height - state.viewport_height).max(0.0);
                let base_y = if state.content_height > 0.0 && state.scroll_y >= state.content_height
                {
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
                    state.pending_scroll_realign = None;
                }
                state.suppress_next_scroll_focus_clamp = true;
            }
            return scroll_by(
                scroller_id,
                AbsoluteOffset { x: 0.0, y: delta },
                iced::widget::operation::Animation::Instant,
            );
        }
        if clear_realign && let Some(id) = self.tab_tree.active_tab_id {
            let state = self.tab_states.entry(id).or_default();
            state.pending_scroll_realign = None;
            state.suppress_next_scroll_focus_clamp = false;
        }
        Task::none()
    }

    pub(crate) fn check_expanded_media_bounds_task(
        &self,
        tab_id: crate::model::tab::TabId,
        tab_kind: &TabKind,
        path: Vec<u64>,
    ) -> Task<Message> {
        let scroller_id = Self::scroller_id_for_kind(tab_kind)
            .unwrap_or_else(|| Id::new(THREAD_SCROLLABLE_ID));
        let (view_mode, is_expanded, is_selected_post, post_target) =
            if let Some(state) = self.tab_states.get(&tab_id) {
                let vm = state.view_mode;
                let expanded = state.is_media_path_expanded(&path);
                let selected =
                    state.is_focused_media_path(tab_kind, &path, &self.compiled_filters);
                let p_target = if matches!(tab_kind, TabKind::View(ChanRoute::Board { .. })) {
                    if let Some(ref nested) = state.focused_nested_path
                        && nested.len() > 1
                        && (path == nested.as_slice()
                            || (path.len() == 1 && nested.last() == path.first()))
                    {
                        Some(crate::gui::components::thread_view::post_path_card_id(nested))
                    } else {
                        path.first().and_then(|&no| {
                            Self::card_body_id_for_kind(tab_kind, vm, no, None)
                        })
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
        placement: Option<ExpandedMediaPlacement>,
        is_expanded: bool,
        is_selected_post: bool,
        scroller_id: Id,
    ) -> Task<Message> {
        if let Some(placement) = placement
            && let Some(delta) =
                compute_expanded_media_scroll_delta(&placement, is_expanded, is_selected_post)
        {
            if let Some(id) = self.tab_tree.active_tab_id {
                let state = self.tab_states.entry(id).or_default();
                if let Some(live_content_h) = placement.content_height.filter(|&h| h > 0.0) {
                    state.content_height = live_content_h;
                } else if let Ok(guard) = state.measured_layout_cache.read()
                    && guard.total_content_height > 0.0
                {
                    state.content_height = guard.total_content_height;
                }
                if placement.viewport_screen_bounds.height > 0.0 {
                    state.viewport_height = placement.viewport_screen_bounds.height;
                }
                let max_scroll = (state.content_height - state.viewport_height).max(0.0);
                let base_y = if state.content_height > 0.0 && state.scroll_y >= state.content_height
                {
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

    pub(crate) fn process_pending_frame_request(&mut self) -> Task<Message> {
        let Some(id) = self.tab_tree.active_tab_id else {
            return Task::none();
        };
        let Some(tab_kind) = self.tab_tree.get_active_tab().map(|t| t.kind.clone()) else {
            return Task::none();
        };
        let (request, view_mode) = {
            let state = self.tab_states.entry(id).or_default();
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
                return self.check_expanded_media_bounds_task(id, &tab_kind, path);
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

    pub(crate) fn trigger_tab_blink(&mut self, tab_id: crate::model::tab::TabId) {
        self.tab_blink = Some(crate::gui::app::TabBlinkState {
            tab_id,
            start_time: std::time::Instant::now(),
        });
    }

    pub(crate) fn open_child_thread_tab_in_background(
        &mut self,
        board_code: String,
        thread_no: u64,
        title: String,
    ) -> Task<Message> {
        let clean_board = board_code.trim_matches('/').to_lowercase();
        let parent_id = self.tab_tree.active_tab_id;
        if self.plugin_ctx.is_some() {
            self.pending_outcome.nav_actions.push((
                parent_id,
                bough_core::NavAction::FocusOrOpen {
                    route: ChanRoute::Thread {
                        board_code: clean_board,
                        thread_no,
                        title: title.clone(),
                        site: "4chan".to_string(),
                    },
                    title,
                    focus: false,
                },
            ));
            return Task::none();
        }
        let (tab_id, was_existing) = self.tab_tree.open_or_select_thread(
            parent_id,
            &clean_board,
            thread_no,
            title,
            "4chan",
            false,
        );
        if was_existing {
            self.trigger_tab_blink(tab_id);
            Task::none()
        } else {
            let fetch_dir = self.fetch_storage_dir_for_tab(tab_id);
            crate::gui::app::tasks::fetch_thread(tab_id, &clean_board, thread_no, fetch_dir)
        }
    }
}
