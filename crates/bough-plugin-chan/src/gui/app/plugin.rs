use bough_core::{
    FeedItem, KeyPressInput, NavAction, PluginCliSubcommand, PluginKeybindSpec, PluginTabStore,
    RouteMeta, TabBadge, TabId,
};
use bough_iced::{
    AppPalette, DockablePanelContent, PluginContext, PluginEvent, PluginHeaderAction,
    PluginHeaderContext, PluginInputEvent, PluginOutcome, PluginPanelAction, PluginRouteMeta,
    PluginSettingsSection, PluginSnapshot, PluginStateRef, PluginUpdateContext, PluginViewContext,
    SearchStatus, ViewPlugin,
};
use iced::{Element, Subscription, Task};

use crate::gui::app::tasks::{
    fetch_archive_threads, fetch_board, fetch_catalog, fetch_thread,
};
use crate::gui::app::{
    CHAN_PLUGIN_ID, ChanOutcome, ChanPlugin, ChanTopology, Message, QUICK_REPLY_PANEL_KEY,
    TabSession,
};
use crate::gui::components::chan_settings::{ChanSettingsState, chan_settings_section_spec};
use crate::gui::components::content::ContentArea;
use crate::gui::components::quick_reply::{QuickReplyMessage, QuickReplyPanel};
use crate::model::api::endpoint::{ParsedTarget, parse_target_url_with_post};
use crate::model::command::{
    AppCommand, KeyPressAction, KeyPressContext, default_keybinds, resolve_key_press,
};
use crate::model::cookie_store::CookieStore;
use crate::model::settings::AppSettings;
use crate::model::tab::{ChanRoute, TabKind};

impl ChanPlugin {
    fn sync_update_ctx(&mut self, ctx: PluginUpdateContext, media: &bough_iced::MediaCache) {
        self.current_modifiers = ctx.modifiers;
        self.window_width = ctx.window_size.width;
        self.window_height = ctx.window_size.height;
        if self.archive.storage_dir() != self.settings.storage_directory {
            self.rebuild_archive();
        }
        if self.client.site != self.settings.site || self.client.is_fixture() != self.is_sandboxed()
        {
            self.rebuild_client();
        }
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
        if let Some(ref prev_data) = prev_data_dir {
            self.settings.rebind_profile_data_dirs(
                &prev_data.join("storage"),
                &prev_data.join("screenshots"),
                ctx.default_data_subdir("storage"),
                ctx.default_data_subdir("screenshots"),
            );
            if self.cookie_store.cookie_path.as_ref() == Some(&prev_data.join("cookies.json")) {
                self.cookie_store.cookie_path = Some(ctx.plugin_data_dir.join("cookies.json"));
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
                Task::none()
            }
            KeyPressAction::FocusWidget { reverse } => {
                if reverse {
                    iced::widget::operation::focus_previous()
                } else {
                    iced::widget::operation::focus_next()
                }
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
                Task::none()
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
                let unfocus_task = iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::unfocus(),
                );
                Task::batch(vec![close_task, unfocus_task])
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
                || state.view_mode != crate::gui::components::thread_view::ThreadViewMode::All;
            if had_overlay {
                state.clear_active_overlays(&tab_kind, &self.compiled_filters, false);
                handled = true;
            }
        }

        handled.then(ChanOutcome::none)
    }
}

impl ViewPlugin for ChanPlugin {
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
    ) -> Task<Self::Message> {
        self.plugin_ctx = Some(ctx.clone());
        settings.bind_default_dirs(
            ctx.default_data_subdir("storage"),
            ctx.default_data_subdir("screenshots"),
        );

        if self.cookie_store.cookie_path.is_none() && self.cookie_store.cookies.is_empty() {
            let cookie_path = ctx.plugin_data_dir.join("cookies.json");
            self.cookie_store = CookieStore::load_from_path(&cookie_path);
        }

        self.apply_settings(settings, tabs);
        Task::none()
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
        _tabs: &mut PluginTabStore<Self::TabState>,
    ) {
        if let Some(ctx) = &self.plugin_ctx {
            settings.bind_default_dirs(
                ctx.default_data_subdir("storage"),
                ctx.default_data_subdir("screenshots"),
            );
        }
        self.settings = settings;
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
    ) -> Option<(NavAction<Self::Route>, Task<Self::Message>)> {
        let (target, fragment_post) = parse_target_url_with_post(input)?;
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
                if let Some(post_no) = fragment_post {
                    self.pending_route_target_posts
                        .insert((board_code.to_lowercase(), thread_no), post_no);
                }
                NavAction::FocusOrOpen {
                    title: format!("/{}/ - #{}", board_code, thread_no),
                    route: ChanRoute::Thread {
                        board_code,
                        thread_no,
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
        Some((nav, Task::none()))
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
            (
                ChanRoute::Catalog { board_code: ab, .. },
                ChanRoute::Catalog { board_code: bb, .. },
            ) => ab.eq_ignore_ascii_case(bb),
            (
                ChanRoute::Archive { board_code: ab },
                ChanRoute::Archive { board_code: bb },
            ) => ab == bb,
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
        self.view_caches.sync_live_tabs(tabs);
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
        let out = match event {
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
                self.apply_pending_fragment_post(tabs, tab_id, &route, is_private);
                let store = (!is_private).then(|| self.archive.clone());
                let task = match &route {
                    ChanRoute::Thread {
                        board_code,
                        thread_no,
                        ..
                    } => {
                        if tabs
                            .get(tab_id)
                            .and_then(|s| s.thread_data())
                            .is_some()
                        {
                            Task::none()
                        } else {
                            fetch_thread(self.client.clone(), store, tab_id, board_code, *thread_no)
                        }
                    }
                    ChanRoute::Board {
                        board_code, page, ..
                    } => fetch_board(self.client.clone(), store, tab_id, board_code, *page),
                    ChanRoute::Catalog { board_code, .. } => {
                        fetch_catalog(self.client.clone(), store, tab_id, board_code)
                    }
                    ChanRoute::Archive { board_code } => {
                        fetch_archive_threads(self.archive.clone(), tab_id, board_code.clone())
                    }
                    ChanRoute::Custom { .. } => Task::none(),
                };
                PluginOutcome::from_task(task)
            }
            PluginEvent::TabRestored {
                tab_id, is_private, ..
            } => {
                if let Some(session) = tabs.get(tab_id) {
                    self.view_caches
                        .entry_mut(tab_id, is_private)
                        .sync_with_session(session);
                }
                PluginOutcome::none()
            }
            PluginEvent::AllPrivateClosed => {
                self.view_caches.on_all_private_closed();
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
        };
        self.view_caches.sync_live_tabs(tabs);
        out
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
        let out = match input {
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
        };
        if out.is_some() {
            self.view_caches.sync_live_tabs(tabs);
        }
        out
    }

    fn view<'a>(
        &'a self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, Self::Message> {
        ContentArea::view_plugin_route(self, tab_id, route, snap, ctx)
    }

    fn supports_custom_container(&self) -> bool {
        true
    }

    fn view_container<'a>(
        &'a self,
        container_id: TabId,
        descendants: &[(TabId, Self::Route)],
        snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, Self::Message>> {
        let title = snap.tab_title(container_id).unwrap_or("Container");
        let child_thread_count = descendants
            .iter()
            .filter(|(_, r)| matches!(r, ChanRoute::Thread { .. }))
            .count();
        Some(ContentArea::view_plugin_container(
            self,
            container_id,
            title,
            child_thread_count,
            snap,
            ctx,
        ))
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
                        FeedItem {
                            id: format!("{}:{}:{}", board_code, thread_no, p.no),
                            plugin_id: CHAN_PLUGIN_ID.to_string(),
                            plugin_badge: format!("/{}/", board_code),
                            source_tab_id: tab_id,
                            source_label: format!("/{}/ #{}", board_code, thread_no),
                            author: Some(p.clean_name()),
                            title: p.clean_sub(),
                            body_summary: p
                                .clean_com()
                                .unwrap_or_else(|| format!("Post #{}", p.no)),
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

    fn view_panel<'a>(
        &'a self,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'a, Self::Route, Self::TabState>,
        _window_size: iced::Size,
        _is_detached: bool,
        palette: AppPalette,
    ) -> Option<DockablePanelContent<'a, Self::Message>> {
        if !self.is_panel_active(panel_key, target_tab, snap) {
            return None;
        }
        let tid = target_tab?;
        let ts = snap.tab(tid)?;
        let tab_kind = Self::tab_kind(snap.topology(), tid)?;
        let (dest_options, selected_dest) =
            self.view_post_destinations(snap.tabs, snap.topology(), tid);

        let draft_editor = self
            .view_caches
            .get(tid)
            .and_then(|c| c.draft_comment_content.as_ref());

        Some(
            QuickReplyPanel::view_dockable(
                &ts.draft,
                dest_options,
                selected_dest,
                draft_editor,
                &ts.you_posts,
                &tab_kind,
                &self.view_caches.quick_reply_cache,
                snap.media,
                self.cookie_store.has_active_pass(),
                &palette,
            )
            .map(move |m| Message::QuickReplyForTab(tid, m)),
        )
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
                id: "screenshots".to_string(),
                label: "Screenshots".to_string(),
            },
            PluginSettingsSection {
                id: "filters".to_string(),
                label: "4chan X Filters".to_string(),
            },
        ]
    }

    fn settings_section_spec(
        &self,
        section_id: &str,
    ) -> Option<bough_iced::SettingsSectionSpec<Self::Message>> {
        let default_storage = self.default_storage_directory();
        let default_screenshots = self.default_screenshots_directory();
        Some(
            chan_settings_section_spec(
                section_id,
                &self.settings_state,
                &self.settings,
                &default_storage,
                &default_screenshots,
            )
            .map(Message::Settings),
        )
    }

    fn subscription(
        &self,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Subscription<Self::Message> {
        let mut subs = Vec::new();

        let has_auto_updating_threads = snap.open_tabs().iter().any(|t| {
            t.badge.alert_label.is_none()
                && matches!(t.route, ChanRoute::Thread { .. })
                && snap
                    .tab(t.tab_id)
                    .map(|s| s.is_auto_update_enabled(self.settings.auto_update_threads))
                    .unwrap_or(self.settings.auto_update_threads)
        });
        if has_auto_updating_threads {
            subs.push(
                iced::time::every(std::time::Duration::from_secs(1))
                    .map(|_| Message::AutoUpdateTick),
            );
        }

        let has_expanded_gifs = snap.tabs.iter_live().any(|(_, state)| {
            let expanded_paths = state.expanded_media_paths();
            if expanded_paths.is_empty() {
                return false;
            }
            let has_thread_gif = if let Some(thread) = state.thread_data() {
                thread.posts.iter().any(|p| {
                    expanded_paths.iter().any(|path| path.last() == Some(&p.no))
                        && p.ext
                            .as_deref()
                            .is_some_and(|e| e.eq_ignore_ascii_case(".gif"))
                })
            } else {
                false
            };
            let has_merged_gif = state.merged_posts().iter().any(|item| {
                expanded_paths
                    .iter()
                    .any(|path| path.last() == Some(&item.post.no))
                    && item
                        .post
                        .ext
                        .as_deref()
                        .is_some_and(|e| e.eq_ignore_ascii_case(".gif"))
            });
            has_thread_gif || has_merged_gif
        });
        if has_expanded_gifs {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(40))
                    .map(|_| Message::AnimationTick),
            );
        }

        if self.client.has_active_media_downloads() {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(100))
                    .map(|_| Message::MediaDownloadTick),
            );
        }

        if snap
            .tabs
            .iter_live()
            .any(|(_, s)| s.has_pending_frame_request())
        {
            subs.push(iced::window::frames().map(|_| Message::ProcessPendingFrameLifecycle));
        }

        let has_active_captcha_timer = snap.open_panels.iter().any(|p| {
            p.panel_key == QUICK_REPLY_PANEL_KEY
                && p.tab_id
                    .and_then(|id| snap.tab(id))
                    .is_some_and(|s| s.draft.is_open && s.draft.captcha_challenge.is_some())
        });
        if has_active_captcha_timer {
            subs.push(
                iced::time::every(std::time::Duration::from_secs(1))
                    .map(|_| Message::AnimationTick),
            );
        }

        Subscription::batch(subs)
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

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        self.view_caches.on_tab_stashed(tab_id, is_private);
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.view_caches.on_tab_closed(tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.view_caches.on_tab_reset(tab_id);
    }

    fn on_prune_closed(&mut self, retained_live_or_closed_ids: &std::collections::HashSet<TabId>) {
        self.view_caches.on_prune_closed(retained_live_or_closed_ids);
    }
}
