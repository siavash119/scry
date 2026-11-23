//! `PluginCore` implementation for [`ChanCore`].

use std::time::Duration;

use bough_core::{
    FeedItem, KeyPressInput, NavAction, PluginCliSubcommand, PluginKeybindSpec, PluginTabStore,
    RouteMeta, TabBadge, TabId,
};
use bough_runtime::{
    FocusCycleIntent, FocusTarget, MediaStore, PluginContext, PluginCore, PluginEvent,
    PluginHeaderAction, PluginHeaderContext, PluginInputEvent, PluginOutcome, PluginPanelAction,
    PluginRouteMeta, PluginSettingsSection, PluginSnapshot, PluginStateRef, PluginSubscriptions,
    PluginTask, PluginTimerSpec, PluginUpdateContext, PluginWakeupSpec, SearchStatus,
    SettingsSectionSpec,
};

use crate::core::tasks::{
    fetch_archive_threads, fetch_board, fetch_catalog, fetch_thread, fetch_thread_from_post_url,
};
use crate::core::{
    CHAN_PLUGIN_ID, ChanCore, ChanOutcome, ChanSettingsState, ChanTopology, Message,
    QUICK_REPLY_PANEL_KEY, QuickReplyMessage, TabSession,
};
use crate::model::api::endpoint::{ParsedTarget, parse_target_url_with_post_and_archives};
use crate::model::command::{
    AppCommand, KeyPressAction, KeyPressContext, default_keybinds, resolve_key_press,
};
use crate::model::cookie_store::ChanCookieStore;
use crate::model::session::ThreadViewMode;
use crate::model::settings::{AppSettings, chan_settings_section_spec};
use crate::model::tab::{ChanRoute, TabKind};

impl ChanCore {
    pub(crate) fn sync_update_ctx(&mut self, ctx: PluginUpdateContext, media: &MediaStore) {
        self.current_modifiers = ctx.modifiers;
        self.window_width = ctx.window_size.width;
        self.window_height = ctx.window_size.height;
        if self.archive.storage_dir() != self.settings.storage_directory {
            self.rebuild_archive();
        }
        if self.client.site != self.settings.site
            || self.client.is_fixture() != self.should_use_fixture_transport()
        {
            self.rebuild_client();
        } else {
            let desired = self.settings.rate_limit_config();
            if self.client.rate_limit_config() != desired {
                self.client.apply_rate_limits(desired);
            }
            let desired_archives = self.effective_client_external_archives();
            if self.client.external_archives() != desired_archives {
                self.client.set_external_archives(desired_archives);
                self.cookie_store
                    .sync_domain_specs(&self.settings.site, &self.settings.external_archives);
            }
            if self.client.auto_archive() != self.settings.auto_archive {
                self.client.set_auto_archive(self.settings.auto_archive);
            }
            let desired_ua = self.effective_default_user_agent();
            if self.client.default_user_agent() != desired_ua {
                self.client.set_default_user_agent(desired_ua);
            }
            if self.client.use_account_cookies_in_private_tabs()
                != self.use_account_cookies_in_private_tabs
            {
                self.client
                    .set_use_account_cookies_in_private_tabs(self.use_account_cookies_in_private_tabs);
            }
            if self.client.is_sandboxed() != self.is_sandboxed() {
                self.client.set_is_sandboxed(self.is_sandboxed());
            }
        }
        self.default_state.show_archive_subposts = self.settings.show_archive_subposts;
        self.client.bind_private_bytes(media.private_bytes().clone());
    }

    fn apply_pending_fragment_post(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        tab_id: TabId,
        route: &ChanRoute,
        is_private: bool,
    ) {
        if let ChanRoute::Thread {
            board_code,
            thread_no,
            ..
        } = route
        {
            let key = (board_code.trim_matches('/').to_lowercase(), *thread_no);
            if let Some(target_post) = self.pending_route_target_posts.remove(&key) {
                tabs.entry_or_default(tab_id, is_private)
                    .set_pending_target_post(Some(target_post));
            }
        }
    }

    fn handle_profile_paths_changed(&mut self, ctx: &PluginContext) {
        let prev_data_dir = self.plugin_ctx.as_ref().map(|c| c.plugin_data_dir.clone());
        self.plugin_ctx = Some(ctx.clone());
        self.shell_default_user_agent = ctx.default_user_agent.clone();
        self.use_account_cookies_in_private_tabs = ctx.use_account_cookies_in_private_tabs;
        if let Some(ref prev_data) = prev_data_dir {
            self.settings.rebind_profile_data_dirs(
                &prev_data.join("storage"),
                &prev_data.join("screenshots"),
                ctx.default_data_subdir("storage"),
                ctx.default_data_subdir("screenshots"),
            );
            if self.cookie_store.cookie_path().as_ref() == Some(&prev_data.join("cookies.json")) {
                self.cookie_store
                    .set_cookie_path(Some(ctx.plugin_data_dir.join("cookies.json")));
            }
        } else {
            self.settings.bind_default_dirs(
                ctx.default_data_subdir("storage"),
                ctx.default_data_subdir("screenshots"),
            );
        }
        let mut state = ChanSettingsState::new(&self.settings);
        state.sync_cookies(&self.cookie_store);
        self.settings_state = state;
        self.rebuild_archive();
        self.rebuild_client();
    }

    fn handle_session_tree_loaded(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        loaded: &[(TabId, ChanRoute, TabBadge, bool)],
    ) {
        for (tab_id, _route, badge, is_private) in loaded {
            let is_dead = badge.alert_label.is_some();
            let state = tabs.entry_or_default(*tab_id, *is_private);
            if state.viewport_width <= 0.0 {
                state.viewport_width = self.default_state.viewport_width;
            }
            if state.viewport_height <= 0.0 {
                state.viewport_height = self.default_state.viewport_height;
            }
            if badge.primary_count > 0 || badge.highlight_count > 0 || is_dead {
                state.unread_count = badge.primary_count;
                state.unread_you_count = badge.highlight_count;
                if is_dead {
                    state.mark_dead();
                }
            }
        }
    }

    fn handle_container_activated(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        container_id: TabId,
        is_private: bool,
    ) -> ChanOutcome {
        let mut out = ChanOutcome::none();
        let reopen_qr = {
            let s = tabs.entry_or_default(container_id, is_private);
            s.draft.is_open && !topo.is_tab_panel_open(QUICK_REPLY_PANEL_KEY, container_id)
        };
        if reopen_qr {
            out.panel_actions.push(PluginPanelAction::OpenForTab {
                panel_key: QUICK_REPLY_PANEL_KEY.to_string(),
                tab_id: container_id,
            });
        }
        let task = self.switch_to_tab_kind(tabs, topo, &mut out, container_id, &TabKind::Container);
        out.with_task(task)
    }

    fn handle_raw_key_press(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        input: &KeyPressInput,
        is_input_focused: bool,
    ) -> Option<ChanOutcome> {
        let qr_target = Self::quick_reply_target_tab_id(topo);
        let (qr_open, qr_captcha_focused, qr_captcha_complete) = qr_target
            .and_then(|id| tabs.get(id))
            .map(|s| {
                (
                    s.draft.is_open,
                    s.draft.is_open && s.draft.captcha_focused,
                    s.draft.is_captcha_complete(),
                )
            })
            .unwrap_or((false, false, false));
        let delete_confirm_has_file = topo
            .active_tab
            .and_then(|id| tabs.get(id))
            .and_then(|s| s.delete_confirm.as_ref())
            .map(|c| c.has_file);

        if delete_confirm_has_file.is_none() && !qr_open {
            return None;
        }

        let kp_ctx = KeyPressContext {
            delete_confirm_has_file,
            qr_open,
            qr_captcha_focused,
            qr_captcha_complete,
            is_input_focused,
        };

        let mut out = ChanOutcome::none();
        let task = match resolve_key_press(input, kp_ctx) {
            KeyPressAction::None => return None,
            KeyPressAction::QrToggleDetach => {
                if let Some(tab_id) = qr_target {
                    out.panel_actions.push(PluginPanelAction::ToggleDetach {
                        panel_key: QUICK_REPLY_PANEL_KEY.to_string(),
                        tab_id: Some(tab_id),
                    });
                }
                PluginTask::none()
            }
            KeyPressAction::FocusWidget { reverse } => {
                out.focus_cycle = Some(FocusCycleIntent { reverse });
                PluginTask::none()
            }
            KeyPressAction::ConfirmDelete { image_only } => self.handle_quick_reply_message(
                tabs,
                topo,
                &mut out,
                QuickReplyMessage::ConfirmDelete { image_only },
            ),
            KeyPressAction::QrPasteOrAttachClipboard => self.handle_quick_reply_message(
                tabs,
                topo,
                &mut out,
                QuickReplyMessage::PasteOrAttachClipboard,
            ),
            KeyPressAction::QrToggleSage => {
                self.handle_quick_reply_message(tabs, topo, &mut out, QuickReplyMessage::ToggleSage)
            }
            KeyPressAction::QrToggleSpoiler => {
                let cur = qr_target
                    .and_then(|id| tabs.get(id))
                    .map(|s| s.draft.spoiler)
                    .unwrap_or(false);
                self.handle_quick_reply_message(
                    tabs,
                    topo,
                    &mut out,
                    QuickReplyMessage::ToggleSpoiler(!cur),
                )
            }
            KeyPressAction::QrToggleRandomizeFilename => {
                let cur = qr_target
                    .and_then(|id| tabs.get(id))
                    .map(|s| s.draft.randomize_filename)
                    .unwrap_or(false);
                self.handle_quick_reply_message(
                    tabs,
                    topo,
                    &mut out,
                    QuickReplyMessage::ToggleRandomizeFilename(!cur),
                )
            }
            KeyPressAction::QrTogglePin => self.handle_quick_reply_message(
                tabs,
                topo,
                &mut out,
                QuickReplyMessage::ToggleKeepOpen,
            ),
            KeyPressAction::CaptchaUnfocus => self.handle_quick_reply_message(
                tabs,
                topo,
                &mut out,
                QuickReplyMessage::SetCaptchaFocus(false),
            ),
            KeyPressAction::CaptchaSelectDigit(digit_1_to_9) => {
                if let Some(tid) = qr_target {
                    let is_priv = self.is_tab_private(tabs, topo, tid);
                    let _ = tabs
                        .entry_or_default(tid, is_priv)
                        .draft
                        .select_captcha_digit(digit_1_to_9);
                }
                PluginTask::none()
            }
            KeyPressAction::CaptchaMoveFocus { dx, dy } => self.handle_quick_reply_message(
                tabs,
                topo,
                &mut out,
                QuickReplyMessage::CaptchaMoveFocus { dx, dy },
            ),
            KeyPressAction::CaptchaPrevTask => self.handle_quick_reply_message(
                tabs,
                topo,
                &mut out,
                QuickReplyMessage::CaptchaPrevTask,
            ),
            KeyPressAction::CaptchaActivateFocused => self.handle_quick_reply_message(
                tabs,
                topo,
                &mut out,
                QuickReplyMessage::CaptchaActivateFocused,
            ),
            KeyPressAction::CaptchaSubmit => {
                self.handle_quick_reply_message(tabs, topo, &mut out, QuickReplyMessage::Submit)
            }
        };

        Some(out.with_task(task))
    }

    fn handle_close_overlay(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        is_input_focused: bool,
    ) -> Option<ChanOutcome> {
        let active_id = topo.active_tab;

        if let Some(id) = active_id {
            let is_priv = self.is_tab_private(tabs, topo, id);
            if tabs.entry_or_default(id, is_priv).dismiss_modal_overlay() {
                return Some(ChanOutcome::none());
            }
        }

        if let Some(target_id) = Self::quick_reply_target_tab_id(topo)
            && let Some(captcha_focused) = tabs
                .get(target_id)
                .filter(|s| s.draft.is_open)
                .map(|s| s.draft.captcha_focused)
        {
            let mut out = ChanOutcome::none();
            let task = if captcha_focused {
                self.handle_quick_reply_message_for_tab(
                    tabs,
                    topo,
                    &mut out,
                    Some(target_id),
                    QuickReplyMessage::SetCaptchaFocus(false),
                )
            } else {
                let close_task = self.handle_quick_reply_message_for_tab(
                    tabs,
                    topo,
                    &mut out,
                    Some(target_id),
                    QuickReplyMessage::Close,
                );
                out.focus_target = Some(FocusTarget::Unfocus);
                close_task
            };
            return Some(out.with_task(task));
        }

        if is_input_focused {
            return None;
        }

        let mut handled = false;
        if let Some(id) = active_id {
            let tab_kind = Self::tab_kind(topo, id).unwrap_or(TabKind::Blank);
            let is_priv = self.is_tab_private(tabs, topo, id);
            let state = tabs.entry_or_default(id, is_priv);
            let had_overlay = state.archive_board_picker_open()
                || state.in_page_search_highlight
                || state.screenshot_status.is_some()
                || !state.selected_posts.is_empty()
                || !state.stream.expanded_media.is_empty()
                || !state.stream.expanded_bodies.is_empty()
                || state.view_mode != ThreadViewMode::All;
            if had_overlay {
                state.clear_active_overlays(&tab_kind, &self.compiled_filters, false);
                handled = true;
            }
        }

        handled.then(ChanOutcome::none)
    }
}

impl PluginCore for ChanCore {
    type Route = ChanRoute;
    type Settings = AppSettings;
    type Message = Message;
    type TabState = TabSession;

    fn id(&self) -> &'static str {
        CHAN_PLUGIN_ID
    }

    fn name(&self) -> &'static str {
        "4chan & Archives"
    }

    fn description(&self) -> &'static str {
        "Offline-first 4chan imageboard browser, recursive reply tree, and local SQLite archiver."
    }

    fn init(
        &mut self,
        ctx: &PluginContext,
        mut settings: Self::Settings,
        tabs: &mut PluginTabStore<Self::TabState>,
    ) -> PluginTask<Self::Message> {
        self.plugin_ctx = Some(ctx.clone());
        self.shell_default_user_agent = ctx.default_user_agent.clone();
        self.use_account_cookies_in_private_tabs = ctx.use_account_cookies_in_private_tabs;
        settings.bind_default_dirs(
            ctx.default_data_subdir("storage"),
            ctx.default_data_subdir("screenshots"),
        );

        if self.cookie_store.cookie_path().is_none() && self.cookie_store.is_empty() {
            let cookie_path = ctx.plugin_data_dir.join("cookies.json");
            self.cookie_store = ChanCookieStore::load_from_path_with_site(
                &cookie_path,
                &settings.site,
                &settings.external_archives,
            );
        } else {
            self.cookie_store
                .sync_domain_specs(&settings.site, &settings.external_archives);
        }

        self.apply_settings(settings, tabs);
        PluginTask::none()
    }

    fn settings(&self) -> Self::Settings {
        self.settings.clone()
    }

    fn export_settings(&self) -> Self::Settings {
        if let Some(ctx) = &self.plugin_ctx {
            self.settings.to_portable_export(
                &ctx.default_data_subdir("storage"),
                &ctx.default_data_subdir("screenshots"),
            )
        } else {
            self.settings.clone()
        }
    }

    fn apply_settings(
        &mut self,
        mut settings: Self::Settings,
        tabs: &mut PluginTabStore<Self::TabState>,
    ) {
        if let Some(ctx) = &self.plugin_ctx {
            settings.bind_default_dirs(
                ctx.default_data_subdir("storage"),
                ctx.default_data_subdir("screenshots"),
            );
        }
        self.settings = settings;
        self.default_state.show_archive_subposts = self.settings.show_archive_subposts;
        for (_, st) in tabs.iter_live_mut() {
            st.show_archive_subposts = self.settings.show_archive_subposts;
        }
        self.compiled_filters = self.settings.compile_filters();
        let mut state = ChanSettingsState::new(&self.settings);
        state.sync_cookies(&self.cookie_store);
        self.settings_state = state;
        self.rebuild_archive();
        self.rebuild_client();
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        PluginRouteMeta {
            canonical_uri: route.canonical_uri(),
            default_title: route.default_title(),
            icon: route.default_icon().to_string(),
            display_type: route.display_type().to_string(),
        }
    }

    fn parse_url(
        &mut self,
        input: &str,
        _active_route: Option<&Self::Route>,
        _is_private: bool,
    ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
        let (target, fragment_post) =
            parse_target_url_with_post_and_archives(input, &self.settings.external_archives)?;
        let site = self.settings.site.name.clone();
        let nav = match target {
            ParsedTarget::Board { board_code } => NavAction::OpenNew {
                title: format!("/{}/ - Board", board_code),
                route: ChanRoute::Board {
                    board_code,
                    page: 1,
                    site,
                },
            },
            ParsedTarget::Catalog { board_code } => NavAction::OpenNew {
                title: format!("/{}/ - Catalog", board_code),
                route: ChanRoute::Catalog { board_code, site },
            },
            ParsedTarget::Thread {
                board_code,
                thread_no,
            } => {
                let clean = board_code.to_lowercase();
                if let Some(post_no) = fragment_post {
                    self.pending_route_target_posts
                        .insert((clean.clone(), thread_no), post_no);
                }
                let title = (!_is_private)
                    .then(|| self.public_cross_threads.get(&(clean, thread_no)))
                    .flatten()
                    .map(|t| t.default_tab_title(&board_code, thread_no))
                    .unwrap_or_else(|| format!("/{}/ - #{}", board_code, thread_no));
                NavAction::FocusOrOpen {
                    title,
                    route: ChanRoute::Thread {
                        board_code,
                        thread_no,
                        title: String::new(),
                        site,
                    },
                    focus: true,
                }
            }
            ParsedTarget::ArchivePost {
                board_code,
                post_no,
            } => {
                let target_post = fragment_post.unwrap_or(post_no);
                let clean = board_code.to_lowercase();
                self.pending_route_target_posts
                    .insert((clean.clone(), post_no), target_post);
                self.pending_post_url_lookups.insert((clean, post_no));
                NavAction::FocusOrOpen {
                    title: format!("/{}/ - #{}", board_code, post_no),
                    route: ChanRoute::Thread {
                        board_code,
                        thread_no: post_no,
                        title: String::new(),
                        site,
                    },
                    focus: true,
                }
            }
            ParsedTarget::Archive { board_code } => {
                let title = match &board_code {
                    Some(b) => format!("/{}/ - Archive", b),
                    None => "Local Archive".to_string(),
                };
                NavAction::OpenNew {
                    title,
                    route: ChanRoute::Archive { board_code },
                }
            }
        };
        Some((nav, PluginTask::none()))
    }

    fn routes_match(&self, a: &Self::Route, b: &Self::Route) -> bool {
        match (a, b) {
            (
                ChanRoute::Thread {
                    board_code: ab,
                    thread_no: at,
                    ..
                },
                ChanRoute::Thread {
                    board_code: bb,
                    thread_no: bt,
                    ..
                },
            ) => ab.eq_ignore_ascii_case(bb) && at == bt,
            (
                ChanRoute::Board {
                    board_code: ab,
                    page: ap,
                    ..
                },
                ChanRoute::Board {
                    board_code: bb,
                    page: bp,
                    ..
                },
            ) => ab.eq_ignore_ascii_case(bb) && ap == bp,
            (ChanRoute::Catalog { board_code: ab, .. }, ChanRoute::Catalog { board_code: bb, .. }) => {
                ab.eq_ignore_ascii_case(bb)
            }
            (ChanRoute::Archive { board_code: ab }, ChanRoute::Archive { board_code: bb }) => {
                ab == bb
            }
            (ChanRoute::Custom { url: au, .. }, ChanRoute::Custom { url: bu, .. }) => au == bu,
            _ => false,
        }
    }

    fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
        vec![(
            "/g/ - Technology".to_string(),
            ChanRoute::Board {
                board_code: "g".to_string(),
                page: 1,
                site: self.settings.site.name.clone(),
            },
        )]
    }

    fn sidebar_header_actions(&self, ctx: PluginHeaderContext<'_>) -> Vec<PluginHeaderAction> {
        let is_archive_active = matches!(
            ctx.active_typed::<ChanRoute>(),
            Some(ChanRoute::Archive { .. })
        );
        vec![PluginHeaderAction {
            action_id: "open_archives".to_string(),
            icon: "🗄".to_string(),
            label: "Archives".to_string(),
            is_active: is_archive_active,
        }]
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        let defaults = default_keybinds();
        let mut out = Vec::new();
        for section in AppCommand::KEYBIND_SECTIONS {
            for &cmd in section.commands {
                let name = cmd.action_name();
                let seqs = defaults.get(name).cloned().unwrap_or_default();
                out.push(PluginKeybindSpec {
                    action_id: name.to_string(),
                    label: cmd.label().to_string(),
                    default_sequences: seqs,
                    allow_while_input_focused: cmd.is_allowed_while_input_focused(),
                    category: Some(section.title.to_string()),
                });
            }
        }
        out
    }

    fn update(
        &mut self,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let topo = state.topology;
        let tabs = state.tabs;
        self.sync_update_ctx(ctx, state.media);
        let mut out = ChanOutcome::none();
        let task = self.update_inner(tabs, state.media, topo, &mut out, msg);
        out.with_task(task)
    }

    fn on_event(
        &mut self,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        event: PluginEvent<Self::Route>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let topo = state.topology;
        self.sync_update_ctx(ctx, state.media);
        let tabs = state.tabs;
        let media = state.media;
        match event {
            PluginEvent::ProfilePathsChanged(new_ctx) => {
                self.handle_profile_paths_changed(&new_ctx);
                PluginOutcome::none()
            }
            PluginEvent::SessionTreeLoaded(loaded) => {
                self.handle_session_tree_loaded(tabs, &loaded);
                PluginOutcome::none()
            }
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private,
            } => {
                let mut out = ChanOutcome::none();
                let reopen_qr_panel = {
                    let s = tabs.entry_or_default(tab_id, is_private);
                    if s.viewport_width <= 0.0 {
                        s.viewport_width = self.default_state.viewport_width;
                    }
                    if s.viewport_height <= 0.0 {
                        s.viewport_height = self.default_state.viewport_height;
                    }
                    s.draft.is_open && !topo.is_tab_panel_open(QUICK_REPLY_PANEL_KEY, tab_id)
                };
                if reopen_qr_panel {
                    out.panel_actions.push(PluginPanelAction::OpenForTab {
                        panel_key: QUICK_REPLY_PANEL_KEY.to_string(),
                        tab_id,
                    });
                }
                self.apply_pending_fragment_post(tabs, tab_id, &route, is_private);
                let task =
                    self.switch_to_tab_kind(tabs, topo, &mut out, tab_id, &TabKind::View(route));
                out.with_task(task)
            }
            PluginEvent::TabOpenedBackground {
                tab_id,
                route,
                is_private,
            } => {
                let mut out = ChanOutcome::none();
                self.apply_pending_fragment_post(tabs, tab_id, &route, is_private);
                let store = (!is_private).then(|| self.archive.clone());
                let tab_client = self.client.for_tab(is_private);
                let task = match &route {
                    ChanRoute::Thread {
                        board_code,
                        thread_no,
                        ..
                    } => {
                        let key = (board_code.trim_matches('/').to_lowercase(), *thread_no);
                        if self.pending_post_url_lookups.remove(&key) {
                            fetch_thread_from_post_url(
                                tab_client,
                                store,
                                tab_id,
                                board_code,
                                *thread_no,
                            )
                        } else if let Some(existing_thread) =
                            tabs.get(tab_id).and_then(|s| s.thread_data().cloned())
                        {
                            Self::sync_loaded_thread_tab_title(
                                tabs,
                                topo,
                                &mut out,
                                tab_id,
                                board_code,
                                *thread_no,
                                &existing_thread,
                            );
                            PluginTask::none()
                        } else {
                            fetch_thread(tab_client, store, tab_id, board_code, *thread_no)
                        }
                    }
                    ChanRoute::Board {
                        board_code, page, ..
                    } => fetch_board(tab_client, store, tab_id, board_code, *page),
                    ChanRoute::Catalog { board_code, .. } => {
                        fetch_catalog(tab_client, store, tab_id, board_code)
                    }
                    ChanRoute::Archive { board_code } => {
                        fetch_archive_threads(self.archive.clone(), tab_id, board_code.clone())
                    }
                    ChanRoute::Custom { .. } => PluginTask::none(),
                };
                out.with_task(task)
            }
            PluginEvent::TabRestored { .. } => PluginOutcome::none(),
            PluginEvent::AllPrivateClosed => {
                self.private_screenshot_epoch
                    .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                self.latest_private_clipboard_screenshot = None;
                self.last_clipboard_payload = None;
                PluginOutcome::none()
            }
            PluginEvent::ContainerActivated {
                container_id,
                is_private,
                ..
            } => self.handle_container_activated(tabs, topo, container_id, is_private),
            PluginEvent::ContainerChildrenChanged {
                container_id,
                is_private,
                ..
            } => {
                if let Some(s) = tabs.get_mut(container_id) {
                    s.clear_merged_container_thread_ids();
                }
                self.handle_container_activated(tabs, topo, container_id, is_private)
            }
            PluginEvent::HeaderAction(action_id) => {
                if action_id == "open_archives" {
                    let mut out = ChanOutcome::none();
                    let task = self.update_inner(
                        tabs,
                        media,
                        topo,
                        &mut out,
                        Message::OpenArchive { board_code: None },
                    );
                    out.with_task(task)
                } else {
                    PluginOutcome::none()
                }
            }
            PluginEvent::KeybindAction(action_id) => {
                if let Some(cmd) = AppCommand::from_action_name(&action_id) {
                    let mut out = ChanOutcome::none();
                    let task = self.handle_command(tabs, media, topo, &mut out, cmd);
                    out.with_task(task)
                } else {
                    PluginOutcome::none()
                }
            }
            PluginEvent::WindowResized {
                active_tab,
                content_width,
                content_height,
            } => {
                let vp_w = content_width.max(400.0);
                let vp_h = (content_height - 80.0).max(300.0);
                self.window_width = content_width;
                self.window_height = content_height;
                self.default_state.viewport_width = vp_w;
                self.default_state.viewport_height = vp_h;
                if let Some(tid) = active_tab
                    && let Some(s) = tabs.get_mut(tid)
                {
                    s.viewport_width = vp_w;
                    s.viewport_height = vp_h;
                }
                for (_, s) in tabs.iter_live_mut() {
                    s.viewport_width = vp_w;
                    s.viewport_height = vp_h;
                }
                PluginOutcome::none()
            }
            PluginEvent::FileDropped {
                active_tab, path, ..
            } => {
                if let Some(tid) = active_tab {
                    let was_open = tabs.get(tid).is_some_and(|s| s.draft.is_open);
                    if self.sync_draft_destination_on_open(tabs, topo, tid, was_open) {
                        let is_priv = self.is_tab_private(tabs, topo, tid);
                        {
                            let st = tabs.entry_or_default(tid, is_priv);
                            st.draft.is_open = true;
                            st.draft.captcha_focused = false;
                            st.draft.clipboard_image_png = None;
                            st.draft.file_path = Some(path);
                        }
                        let prep_task = self.prepare_quick_reply_for_tab(tabs, topo, tid);
                        PluginOutcome::from_task(prep_task).with_panel_action(
                            PluginPanelAction::OpenForTab {
                                panel_key: QUICK_REPLY_PANEL_KEY.to_string(),
                                tab_id: tid,
                            },
                        )
                    } else {
                        PluginOutcome::none()
                    }
                } else {
                    PluginOutcome::none()
                }
            }
            PluginEvent::SearchQueryChanged { tab_id, query } => {
                self.apply_search_query_changed(tabs, topo, tab_id, &query);
                PluginOutcome::none()
            }
            PluginEvent::SearchStep {
                tab_id,
                forward,
                query,
            } => {
                let mut out = ChanOutcome::none();
                let task = self.apply_search_step(tabs, topo, &mut out, tab_id, forward, &query);
                out.with_task(task)
            }
            PluginEvent::SearchToggleHighlight { tab_id, enabled } => {
                self.apply_search_toggle_highlight(tabs, topo, tab_id, enabled);
                PluginOutcome::none()
            }
            PluginEvent::SearchClosed { tab_id } => {
                self.apply_search_closed(tabs, tab_id);
                PluginOutcome::none()
            }
            PluginEvent::PanelClosed {
                panel_key,
                target_tab,
            } => {
                if panel_key == QUICK_REPLY_PANEL_KEY
                    && let Some(tid) = target_tab.or_else(|| Self::quick_reply_target_tab_id(topo))
                    && let Some(st) = tabs.get_mut(tid)
                {
                    st.draft.is_open = false;
                    st.draft.captcha_focused = false;
                }
                PluginOutcome::none()
            }
            PluginEvent::PanelPinChanged { .. } => PluginOutcome::none(),
        }
    }

    fn on_input(
        &mut self,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        input: PluginInputEvent,
    ) -> Option<PluginOutcome<Self::Route, Self::Message>> {
        let topo = state.topology;
        self.sync_update_ctx(ctx, state.media);
        let tabs = state.tabs;
        match input {
            PluginInputEvent::RawKeyPress {
                input,
                is_input_focused,
            } => self.handle_raw_key_press(tabs, topo, &input, is_input_focused),
            PluginInputEvent::CloseOverlay { is_input_focused } => {
                self.handle_close_overlay(tabs, topo, is_input_focused)
            }
            PluginInputEvent::MouseNav { forward } => {
                let cmd = if forward {
                    AppCommand::JumpForward
                } else {
                    AppCommand::JumpBackward
                };
                let mut out = ChanOutcome::none();
                let task = self.handle_command(tabs, state.media, topo, &mut out, cmd);
                Some(out.with_task(task))
            }
        }
    }

    fn on_tab_closed(&mut self, _tab_id: TabId, is_private: bool) {
        if is_private {
            self.last_clipboard_payload = None;
        }
    }

    fn cookie_store(&self) -> Option<bough_runtime::SharedCookieStore> {
        Some(self.cookie_store.shared().clone())
    }

    fn cookie_domains(&self) -> Vec<bough_core::CookieDomainSpec> {
        self.settings
            .site
            .all_cookie_domain_specs(&self.settings.external_archives)
    }

    fn on_cookies_updated(&mut self) {
        self.settings_state.sync_cookies(&self.cookie_store);
        self.sync_cookie_and_privacy_to_client();
    }

    fn on_shell_settings_changed(&mut self, settings: &bough_core::ShellSettings) {
        let prev_shell_ua = self.shell_default_user_agent.clone();
        self.shell_default_user_agent = settings.default_user_agent.clone();
        self.use_account_cookies_in_private_tabs = settings.use_account_cookies_in_private_tabs;
        if self.settings.user_agent == prev_shell_ua
            || self.settings.user_agent == bough_core::DEFAULT_SHELL_USER_AGENT
        {
            self.settings.user_agent = settings.default_user_agent.clone();
            self.settings_state.user_agent_input = settings.default_user_agent.clone();
        }
        self.sync_cookie_and_privacy_to_client();
    }

    fn supports_custom_container(&self) -> bool {
        true
    }

    fn feed_items(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<FeedItem> {
        let is_priv = snap.is_tab_private(tab_id);
        let store = (!is_priv).then_some(&self.archive);
        match route {
            ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            } => {
                let Some(tab_state) = snap.tab(tab_id) else {
                    return Vec::new();
                };
                let Some(td) = tab_state.thread_data() else {
                    return Vec::new();
                };
                let idx = tab_state.stream_index();
                td.posts
                    .iter()
                    .filter(|p| {
                        tab_state.is_post_visible_in_tab(p, board_code, &self.compiled_filters)
                    })
                    .map(|p| {
                        let thumb =
                            self.client
                                .peek_thread_thumbnail(store, board_code, *thread_no, p);
                        let is_you = tab_state.is_you_post(p.no);
                        let body_summary = idx
                            .clean_comments
                            .get(&p.no)
                            .cloned()
                            .or_else(|| p.clean_com())
                            .unwrap_or_else(|| format!("Post #{}", p.no));
                        FeedItem {
                            id: format!("{}:{}:{}", board_code, thread_no, p.no),
                            plugin_id: CHAN_PLUGIN_ID.to_string(),
                            plugin_badge: format!("/{}/", board_code),
                            source_tab_id: tab_id,
                            source_label: format!("/{}/ #{}", board_code, thread_no),
                            author: Some(p.clean_name()),
                            title: p.clean_sub(),
                            body_summary,
                            timestamp_unix: p.time as i64,
                            timestamp_display: p
                                .now
                                .clone()
                                .unwrap_or_else(|| p.time.to_string()),
                            thumbnail_path: thumb,
                            is_unread: false,
                            is_highlighted: is_you,
                            target_url: format!(
                                "https://boards.4chan.org/{}/thread/{}#p{}",
                                board_code, thread_no, p.no
                            ),
                        }
                    })
                    .collect()
            }
            ChanRoute::Board { board_code, .. } => {
                let Some(state) = snap.tab(tab_id) else {
                    return Vec::new();
                };
                let Some(index) = state.board_data() else {
                    return Vec::new();
                };
                index
                    .threads
                    .iter()
                    .filter_map(|t| {
                        let op = t.op()?;
                        let thumb = self.client.peek_board_thumbnail(store, board_code, op);
                        Some(FeedItem {
                            id: format!("{}:{}:{}", board_code, op.no, op.no),
                            plugin_id: CHAN_PLUGIN_ID.to_string(),
                            plugin_badge: format!("/{}/", board_code),
                            source_tab_id: tab_id,
                            source_label: format!("/{}/ Board", board_code),
                            author: Some(op.clean_name()),
                            title: op.clean_sub(),
                            body_summary: op
                                .clean_com()
                                .unwrap_or_else(|| format!("Thread #{}", op.no)),
                            timestamp_unix: op.time as i64,
                            timestamp_display: op
                                .now
                                .clone()
                                .unwrap_or_else(|| op.time.to_string()),
                            thumbnail_path: thumb,
                            is_unread: false,
                            is_highlighted: false,
                            target_url: format!(
                                "https://boards.4chan.org/{}/thread/{}",
                                board_code, op.no
                            ),
                        })
                    })
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    fn has_feed_items(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> bool {
        match route {
            ChanRoute::Thread { board_code, .. } => snap
                .tab(tab_id)
                .and_then(|ts| {
                    ts.thread_data().map(|td| {
                        td.posts.iter().any(|p| {
                            ts.is_post_visible_in_tab(p, board_code, &self.compiled_filters)
                        })
                    })
                })
                .unwrap_or(false),
            ChanRoute::Board { .. } => snap
                .tab(tab_id)
                .and_then(|ts| ts.board_data().map(|idx| idx.threads.iter().any(|t| t.op().is_some())))
                .unwrap_or(false),
            _ => false,
        }
    }

    fn is_panel_active(
        &self,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> bool {
        if panel_key != QUICK_REPLY_PANEL_KEY {
            return false;
        }
        let Some(tid) = target_tab else {
            return false;
        };
        if !snap.topology().is_tab_panel_open(QUICK_REPLY_PANEL_KEY, tid) {
            return false;
        }
        let Some(ts) = snap.tab(tid) else {
            return false;
        };
        ts.draft.is_open && Self::tab_kind(snap.topology(), tid).is_some()
    }

    fn search_status(
        &self,
        tab_id: TabId,
        query: &str,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> SearchStatus {
        if query.trim().is_empty() {
            return SearchStatus::default();
        }
        let Some(state) = snap.tab(tab_id) else {
            return SearchStatus::default();
        };
        let board_code = match snap.route(tab_id) {
            Some(ChanRoute::Board { board_code, .. } | ChanRoute::Thread { board_code, .. }) => {
                board_code.as_str()
            }
            Some(ChanRoute::Archive { board_code }) => board_code.as_deref().unwrap_or(""),
            _ => "",
        };
        let matches = state.matching_visible_post_indices(board_code, &self.compiled_filters);
        let current_match_idx = matches.iter().position(|&idx| idx == state.focused_idx);
        SearchStatus {
            match_count: matches.len(),
            current_match_idx,
        }
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        vec![
            PluginSettingsSection {
                id: "general".to_string(),
                label: "General & Reading".to_string(),
            },
            PluginSettingsSection {
                id: "auth".to_string(),
                label: "Auth & Posting".to_string(),
            },
            PluginSettingsSection {
                id: "storage".to_string(),
                label: "Archives & Storage".to_string(),
            },
            PluginSettingsSection {
                id: "external_archives".to_string(),
                label: "External Archives & Network".to_string(),
            },
            PluginSettingsSection {
                id: "screenshots".to_string(),
                label: "Screenshots".to_string(),
            },
            PluginSettingsSection {
                id: "filters".to_string(),
                label: "4chan X Filters".to_string(),
            },
        ]
    }

    fn settings_section_spec(&self, section_id: &str) -> SettingsSectionSpec<Self::Message> {
        let default_storage = self.default_storage_directory();
        let default_screenshots = self.default_screenshots_directory();
        chan_settings_section_spec(
            section_id,
            &self.settings_state,
            &self.settings,
            &default_storage,
            &default_screenshots,
        )
        .map(Message::Settings)
    }

    fn subscriptions(
        &self,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> PluginSubscriptions<Self::Message> {
        let mut subs = PluginSubscriptions::none();

        let has_auto_updating_threads = snap.open_tabs().iter().any(|t| {
            t.badge.alert_label.is_none()
                && matches!(t.route, ChanRoute::Thread { .. })
                && snap
                    .tab(t.tab_id)
                    .map(|s| s.is_auto_update_enabled(self.settings.auto_update_threads))
                    .unwrap_or(self.settings.auto_update_threads)
        });
        if has_auto_updating_threads {
            subs.timers.push(PluginTimerSpec::new(
                "chan_auto_update",
                Duration::from_secs(1),
                || Message::AutoUpdateTick,
            ));
        }

        if self.client.has_active_media_downloads() {
            subs.timers.push(PluginTimerSpec::new(
                "chan_media_download",
                Duration::from_millis(100),
                || Message::MediaDownloadTick,
            ));
            subs.wakeups.push(PluginWakeupSpec::new(
                "chan_media_notify",
                self.client.media_notify(),
                || Message::MediaDownloadTick,
            ));
        }

        subs
    }

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
        crate::cli::CHAN_CLI_SUBCOMMAND_SPECS
    }

    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        crate::execute_cli_with_context(ctx, subcommand, args)
    }
}
