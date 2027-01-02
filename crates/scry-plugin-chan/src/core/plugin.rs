//! `PluginCore` implementation for [`ChanCore`].

use std::time::Duration;

use scry_core::{
    CardMediaTileKind, FeedItem, FeedMediaAttachment, FeedMediaLayout, KeyPressInput, NavAction,
    PluginCliSubcommand, PluginKeybindSpec, PluginTabStore, RouteMeta, TabBadge, TabId,
};
use scry_plugin_sdk::{
    FocusCycleIntent, FocusTarget, MediaStore, PluginContext, PluginCore, PluginEvent,
    PluginHeaderAction, PluginHeaderContext, PluginInputEvent, PluginOutcome, PluginPanelAction,
    PluginRouteMeta, PluginSettingsSection, PluginSnapshot, PluginStateRef, PluginSubscriptions,
    PluginTask, PluginTimerSpec, PluginUpdateContext, PluginWakeupSpec, SearchStatus,
    SettingsSectionSpec, StreamScrollerKind,
};

use crate::core::tasks::{
    fetch_thread_from_post_url, load_board_initial, load_catalog_initial, load_thread_initial,
    load_thread_restored_background,
};
use crate::core::{
    CHAN_PLUGIN_ID, ChanCore, ChanOutcome, ChanSettingsState, ChanTopology, Message,
    QUICK_REPLY_PANEL_KEY, QuickReplyMessage, TabSession,
};
use crate::model::api::endpoint::SiteParsedTarget;
use crate::model::command::{
    ChanCommand, KeyPressAction, KeyPressContext, default_keybinds, resolve_key_press,
};
use crate::model::cookie_store::ChanCookieStore;
use crate::model::session::ThreadViewMode;
use crate::model::settings::{
    AppSettings, chan_settings_section_spec_with_globals,
};
use crate::model::tab::{ChanRoute, TabKind};

impl ChanCore {
    pub(crate) fn sync_update_ctx(&mut self, ctx: PluginUpdateContext, media: &MediaStore) {
        self.current_modifiers = ctx.modifiers;
        self.window_width = ctx.window_size.width;
        self.window_height = ctx.window_size.height;
        if self.repo.maintenance().storage_dir() != self.settings.storage_directory
            || self.repo.archive_store().rolling_cache_root()
                != self.effective_rolling_cache_dir()
            || self.repo.site() != self.settings.default_site_config()
            || self.repo.is_fixture() != self.should_use_fixture_transport()
            || self.repo.archive_settings() != self.effective_archive_settings()
            || self.repo.is_sandboxed() != self.is_sandboxed()
        {
            let snapshot = self.settings.clone();
            let _ = self.reconcile_settings_change(&snapshot, None, None);
        }
        self.default_state
            .set_show_archive_subposts(self.settings.show_archive_subposts);
        self.repo.bind_private_bytes(media.private_bytes().clone());
        self.media_store = Some(media.shallow_static_clone());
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
            let site_id = self.route_site_id(route);
            let key = (
                site_id,
                board_code.trim_matches('/').to_lowercase(),
                *thread_no,
            );
            if let Some(target_post) = self.pending_route_target_posts.remove(&key) {
                tabs.entry_or_default(tab_id, is_private)
                    .set_pending_target_post(Some(target_post));
            }
        }
    }

    fn handle_profile_paths_changed(
        &mut self,
        ctx: &PluginContext,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
    ) {
        let prev = self.settings.clone();
        let prev_data_dir = self.plugin_ctx.as_ref().map(|c| c.plugin_data_dir.clone());
        self.plugin_ctx = Some(ctx.clone());
        self.saved_media_dir = ctx.saved_media_dir.clone();
        let ef_dir = ctx.plugin_data_dir.join("extra_flags_cache");
        self.extra_flags_cache_dir = ef_dir.clone();
        self.settings_state.extra_flags_cache_dir = ef_dir.clone();
        self.repo.set_extra_flags_cache_dir(ef_dir);
        self.screenshot_prefs = crate::core::ChanScreenshotPrefs::from_context(ctx);
        self.link_embed_service =
            scry_plugin_sdk::LinkEmbedService::new(Some(ctx.embed_cache_dir.clone()));
        self.link_embed_mode = ctx.link_embed_mode;
        for tab_id in tabs.live_ids() {
            let is_private = topo.workspace.is_tab_private(tab_id);
            let effective = self.link_embed_mode.effective_for_privacy(is_private);
            if let Some(sess) = tabs.get_mut(tab_id) {
                sess.clear_link_embed_states();
                sess.set_effective_link_embed_mode(effective);
            }
        }
        self.media_player =
            scry_plugin_sdk::ExternalMediaPlayer::with_command(&ctx.external_player_command)
                .with_proxy_policy(ctx.proxy_policy.clone());
        self.repo.set_media_player(self.media_player.clone());
        self.cookie_store
            .shared()
            .set_default_user_agent(&ctx.default_user_agent);
        self.cookie_store
            .shared()
            .set_use_account_cookies_in_private_tabs(ctx.use_account_cookies_in_private_tabs);
        if let Some(ref prev_data) = prev_data_dir {
            self.settings.rebind_profile_storage_dir(
                &prev_data.join("storage"),
                ctx.default_data_subdir("storage"),
            );
            if self.cookie_store.cookie_path().as_ref() == Some(&prev_data.join("cookies.json")) {
                self.cookie_store
                    .set_cookie_path(Some(ctx.plugin_data_dir.join("cookies.json")));
            }
        } else {
            self.settings
                .bind_default_storage_dir(ctx.default_data_subdir("storage"));
        }
        let _ = self.reconcile_settings_change(&prev, Some(tabs), Some(topo));
        let default_rolling = self.default_rolling_cache_directory();
        self.settings_state = ChanSettingsState::new_with_rolling_default(
            &self.settings,
            &self.cookie_store,
            &default_rolling,
        );
    }

    fn handle_session_tree_loaded(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        loaded: &[(TabId, ChanRoute, TabBadge, bool)],
    ) -> PluginTask<Message> {
        let def_w = self.default_state.viewport_width();
        let def_h = self.default_state.viewport_height();
        let global_auto_update = self.settings.auto_update_threads;
        let mut tasks = Vec::new();
        for (tab_id, route, badge, is_private) in loaded {
            let state = tabs.entry_or_default(*tab_id, *is_private);
            state.set_effective_link_embed_mode(
                self.link_embed_mode.effective_for_privacy(*is_private),
            );
            state.ensure_default_viewport(def_w, def_h);
            if matches!(route, ChanRoute::Thread { .. }) {
                state.ensure_thread_route();
            }
            state.restore_persisted_badge(badge);

            if let ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            } = route
                && !topo.workspace.is_tab_active_in_window(*tab_id)
                && badge.alert_label.as_deref() != Some("404")
                && !state.is_dead()
            {
                let allow_remote = state.is_auto_update_enabled(global_auto_update);
                if allow_remote && !self.should_use_fixture_transport() {
                    state.reset_refresh_timer();
                    state.set_is_auto_updating(true);
                }
                let site_id = self.route_site_id(route);
                tasks.push(load_thread_restored_background(
                    self.repo.scoped_for_site(&site_id, *is_private),
                    *tab_id,
                    board_code,
                    *thread_no,
                    allow_remote,
                ));
            }
        }
        PluginTask::batch(tasks)
    }

    fn handle_container_activated(
        &mut self,
        tabs: &mut PluginTabStore<TabSession>,
        topo: ChanTopology<'_>,
        container_id: TabId,
        is_private: bool,
    ) -> ChanOutcome {
        let mut out = ChanOutcome::none();
        let eff_embed_mode = self.link_embed_mode.effective_for_privacy(is_private);
        let reopen_qr = {
            let s = tabs.entry_or_default(container_id, is_private);
            s.set_effective_link_embed_mode(eff_embed_mode);
            s.draft().is_open && !topo.is_tab_panel_open(QUICK_REPLY_PANEL_KEY, container_id)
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
                    s.draft().is_open,
                    s.draft().is_open && s.draft().captcha_focused,
                    s.draft().is_captcha_complete(),
                )
            })
            .unwrap_or((false, false, false));
        let delete_confirm_has_file = topo
            .active_tab
            .and_then(|id| tabs.get(id))
            .and_then(|s| s.delete_confirm())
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
                        .update_draft(|d| d.select_captcha_digit(digit_1_to_9));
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
                .filter(|s| s.draft().is_open)
                .map(|s| s.draft().captcha_focused)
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
                || state.in_page_search_highlight()
                || state.screenshot_status().is_some()
                || state.active_poster_id().is_some()
                || !state.selected_posts().is_empty()
                || !state.stream().expanded_media.is_empty()
                || !state.stream().expanded_bodies.is_empty()
                || state.view_mode() != ThreadViewMode::All;
            if had_overlay {
                state.clear_active_overlays(&tab_kind, &self.compiled_filters, false);
                if state.stream().expanded_media.is_empty()
                    && let Some(ref ms) = self.media_store
                {
                    ms.demote_tab_expanded(id);
                }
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
        "Chan"
    }

    fn short_display_name(&self) -> &str {
        "Chan"
    }

    fn description(&self) -> &'static str {
        "Offline-first multi-site imageboard browser (4chan, 8chan.moe, LynxChan), recursive reply tree, and local SQLite archiver."
    }

    fn init(
        &mut self,
        ctx: &PluginContext,
        mut settings: Self::Settings,
        tabs: &mut PluginTabStore<Self::TabState>,
    ) -> PluginTask<Self::Message> {
        self.plugin_ctx = Some(ctx.clone());
        self.saved_media_dir = ctx.saved_media_dir.clone();
        let ef_dir = ctx.plugin_data_dir.join("extra_flags_cache");
        self.extra_flags_cache_dir = ef_dir.clone();
        self.settings_state.extra_flags_cache_dir = ef_dir.clone();
        self.repo.set_extra_flags_cache_dir(ef_dir);
        self.screenshot_prefs = crate::core::ChanScreenshotPrefs::from_context(ctx);
        self.link_embed_service =
            scry_plugin_sdk::LinkEmbedService::new(Some(ctx.embed_cache_dir.clone()));
        self.link_embed_mode = ctx.link_embed_mode;
        self.media_player =
            scry_plugin_sdk::ExternalMediaPlayer::with_command(&ctx.external_player_command)
                .with_proxy_policy(ctx.proxy_policy.clone());
        self.repo.set_media_player(self.media_player.clone());
        settings.bind_default_storage_dir(ctx.default_data_subdir("storage"));

        if self.cookie_store.cookie_path().is_none() && self.cookie_store.is_empty() {
            let cookie_path = ctx.plugin_data_dir.join("cookies.json");
            self.cookie_store = ChanCookieStore::load_from_path_with_registry(
                &cookie_path,
                &settings.site_registry,
                &settings.external_archives,
            );
        } else {
            self.cookie_store
                .sync_registry_domain_specs(&settings.site_registry, &settings.external_archives);
        }
        self.cookie_store
            .shared()
            .set_default_user_agent(&ctx.default_user_agent);
        self.cookie_store
            .shared()
            .set_use_account_cookies_in_private_tabs(ctx.use_account_cookies_in_private_tabs);

        self.apply_settings(settings, tabs);
        self.on_proxy_policy_changed(&ctx.proxy_policy);
        PluginTask::none()
    }

    fn settings(&self) -> Self::Settings {
        self.settings.clone()
    }

    fn export_settings(&self) -> Self::Settings {
        if let Some(ctx) = &self.plugin_ctx {
            self.settings
                .to_portable_export(&ctx.default_data_subdir("storage"))
        } else {
            self.settings.clone()
        }
    }

    fn apply_settings(
        &mut self,
        mut settings: Self::Settings,
        tabs: &mut PluginTabStore<Self::TabState>,
    ) {
        let prev = self.settings.clone();
        if let Some(ctx) = &self.plugin_ctx {
            settings.bind_default_storage_dir(ctx.default_data_subdir("storage"));
        }
        self.settings = settings;
        let diff = self.reconcile_settings_change(&prev, Some(tabs), None);
        if !diff.filters_changed {
            self.compiled_filters = self.settings.compile_filters();
        }
        if !diff.show_archive_subposts_changed {
            for (_, st) in tabs.iter_live_mut() {
                st.set_show_archive_subposts(self.settings.show_archive_subposts);
            }
        }
        let default_rolling = self.default_rolling_cache_directory();
        self.settings_state = ChanSettingsState::new_with_rolling_default(
            &self.settings,
            &self.cookie_store,
            &default_rolling,
        );
    }

    fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
        let base_title = route.default_title();
        let default_title = match route {
            ChanRoute::Board { .. } | ChanRoute::Thread { .. } | ChanRoute::Catalog { .. } => {
                let site_id = self.route_site_id(route);
                self.format_site_tab_title(&site_id, &base_title)
            }
            ChanRoute::Custom { .. } => base_title,
        };
        PluginRouteMeta {
            canonical_uri: route.canonical_uri_with_registry(&self.settings.site_registry),
            default_title,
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
        let (target, fragment_post) = self
            .settings
            .site_registry
            .parse_target_url_with_post(input, &self.settings.external_archives)?;
        let nav = match target {
            SiteParsedTarget::Board { target, page } => {
                let board_code = target.spec.as_route_code();
                let base_title = if page <= 1 {
                    format!("/{board_code}/ - Board")
                } else {
                    format!("/{board_code}/ - Page {page}")
                };
                let title = self.format_site_tab_title(&target.site, &base_title);
                NavAction::OpenNew {
                    title,
                    route: ChanRoute::Board {
                        board_code,
                        page,
                        site: target.site.as_str().to_string(),
                    },
                }
            }
            SiteParsedTarget::Catalog(target) => {
                let board_code = target.spec.as_route_code();
                let base_title = format!("/{board_code}/ - Catalog");
                let title = self.format_site_tab_title(&target.site, &base_title);
                NavAction::OpenNew {
                    title,
                    route: ChanRoute::Catalog {
                        board_code,
                        site: target.site.as_str().to_string(),
                    },
                }
            }
            SiteParsedTarget::Thread(key) => {
                let clean = key.board.as_str().to_string();
                if let Some(post_no) = fragment_post {
                    self.pending_route_target_posts
                        .insert((key.site.clone(), clean.clone(), key.thread_no), post_no);
                }
                let base_title = (!_is_private && key.site == self.repo.site().id)
                    .then(|| self.repo.get_public_cross_thread(&clean, key.thread_no))
                    .flatten()
                    .map(|t| t.default_tab_title(&clean, key.thread_no))
                    .unwrap_or_else(|| format!("/{clean}/ - #{}", key.thread_no));
                let title = self.format_site_tab_title(&key.site, &base_title);
                NavAction::FocusOrOpen {
                    title,
                    route: ChanRoute::Thread {
                        board_code: clean,
                        thread_no: key.thread_no,
                        title: String::new(),
                        site: key.site.as_str().to_string(),
                    },
                    focus: true,
                }
            }
            SiteParsedTarget::ArchivePost {
                site,
                board,
                post_no,
            } => {
                let target_post = fragment_post.unwrap_or(post_no);
                let clean = board.as_str().to_string();
                self.pending_route_target_posts
                    .insert((site.clone(), clean.clone(), post_no), target_post);
                self.pending_post_url_lookups
                    .insert((site.clone(), clean.clone(), post_no));
                let title =
                    self.format_site_tab_title(&site, &format!("/{clean}/ - #{post_no}"));
                NavAction::FocusOrOpen {
                    title,
                    route: ChanRoute::Thread {
                        board_code: clean,
                        thread_no: post_no,
                        title: String::new(),
                        site: site.as_str().to_string(),
                    },
                    focus: true,
                }
            }
            SiteParsedTarget::Archive { .. } => return None,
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
            ) => {
                self.route_site_id(a) == self.route_site_id(b)
                    && ab.eq_ignore_ascii_case(bb)
                    && at == bt
            }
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
            ) => {
                self.route_site_id(a) == self.route_site_id(b)
                    && ab.eq_ignore_ascii_case(bb)
                    && ap == bp
            }
            (ChanRoute::Catalog { board_code: ab, .. }, ChanRoute::Catalog { board_code: bb, .. }) => {
                self.route_site_id(a) == self.route_site_id(b) && ab.eq_ignore_ascii_case(bb)
            }
            (ChanRoute::Custom { url: au, .. }, ChanRoute::Custom { url: bu, .. }) => au == bu,
            _ => false,
        }
    }

    fn standalone_default_tabs(&self) -> Vec<(String, Self::Route)> {
        let def_id = self.settings.site_registry.default_site.clone();
        vec![(
            "/g/ - Technology".to_string(),
            ChanRoute::Board {
                board_code: "g".to_string(),
                page: 1,
                site: def_id.as_str().to_string(),
            },
        )]
    }

    fn sidebar_header_actions(&self, ctx: PluginHeaderContext<'_>) -> Vec<PluginHeaderAction> {
        vec![PluginHeaderAction {
            action_id: "open_archives".to_string(),
            icon: String::new(),
            label: "Archives".to_string(),
            is_active: ctx
                .active_route
                .is_some_and(scry_plugin_sdk::PluginRoute::is_archive),
        }]
    }

    fn panel_default_geometry(&self, panel_key: &str) -> (f32, f32, f32, f32) {
        if panel_key == crate::core::QUICK_REPLY_PANEL_KEY {
            (
                crate::core::update::quick_reply::QUICK_REPLY_DEFAULT_WIDTH,
                crate::core::update::quick_reply::QUICK_REPLY_DEFAULT_HEIGHT,
                crate::core::update::quick_reply::QUICK_REPLY_MIN_WIDTH,
                crate::core::update::quick_reply::QUICK_REPLY_MIN_HEIGHT,
            )
        } else {
            (420.0, 380.0, 300.0, 180.0)
        }
    }

    fn supports_shared_stream_keybinds(&self) -> bool {
        true
    }

    fn has_focused_custom_control(
        &self,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> bool {
        Self::quick_reply_target_tab_id(snap.topology)
            .and_then(|id| snap.tab(id))
            .is_some_and(|s| s.draft().is_open && s.draft().captcha_focused)
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        let defaults = default_keybinds();
        let mut out = Vec::new();
        for section in ChanCommand::KEYBIND_SECTIONS {
            for &cmd in section.commands {
                let name = cmd.action_name();
                let seqs = defaults.get(name).cloned().unwrap_or_default();
                out.push(PluginKeybindSpec {
                    action_id: name.to_string(),
                    label: cmd.label().to_string(),
                    default_sequences: scry_core::deduplicate_keybind_sequences(&seqs),
                    allow_while_input_focused: cmd.is_allowed_while_input_focused(),
                    category: Some(section.title.to_string()),
                    scope: cmd.keybind_scope(QUICK_REPLY_PANEL_KEY),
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
        if let Some(active_id) = topo.active_tab {
            let is_private = self.is_tab_private(tabs, topo, active_id);
            let eff_mode = self.link_embed_mode.effective_for_privacy(is_private);
            if let Some(sess) = tabs.get_mut(active_id) {
                sess.set_effective_link_embed_mode(eff_mode);
            }
        }
        let mut out = ChanOutcome::none();
        let task = self.update_inner(tabs, state.media, topo, &mut out, msg);
        if !self.pending_open_tab_focus.is_empty() {
            self.pending_open_tab_focus
                .retain(|&tid, _| topo.route(tid).is_some());
            let pending: Vec<(TabId, u64)> = self
                .pending_open_tab_focus
                .iter()
                .map(|(&tid, &key)| (tid, key))
                .collect();
            for (tid, item_key) in pending {
                let catalog_board = topo.route(tid).and_then(|r| match r {
                    ChanRoute::Catalog { board_code, .. } => Some(board_code.clone()),
                    _ => None,
                });
                if let Some(sess) = tabs.get_mut(tid)
                    && let Some((intent, badge)) = try_focus_chan_session_item(
                        tid,
                        sess,
                        item_key,
                        catalog_board.as_deref(),
                        &self.compiled_filters,
                    )
                {
                    self.pending_open_tab_focus.remove(&tid);
                    out.scroll_intents.push(intent);
                    if let Some(b) = badge {
                        out.badge_updates.push((tid, b));
                    }
                }
            }
        }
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
                self.handle_profile_paths_changed(&new_ctx, tabs, topo);
                PluginOutcome::none()
            }
            PluginEvent::SessionTreeLoaded(loaded) => {
                let task = self.handle_session_tree_loaded(tabs, topo, &loaded);
                ChanOutcome::none().with_task(task)
            }
            PluginEvent::TabActivated {
                tab_id,
                route,
                is_private,
            } => {
                let mut out = ChanOutcome::none();
                let def_w = self.default_state.viewport_width();
                let def_h = self.default_state.viewport_height();
                let eff_embed_mode = self.link_embed_mode.effective_for_privacy(is_private);
                let reopen_qr_panel = {
                    let s = tabs.entry_or_default(tab_id, is_private);
                    s.ensure_default_viewport(def_w, def_h);
                    s.set_effective_link_embed_mode(eff_embed_mode);
                    s.draft().is_open && !topo.is_tab_panel_open(QUICK_REPLY_PANEL_KEY, tab_id)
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
                let embed_task = if !is_private
                    && self.link_embed_mode == scry_core::LinkEmbedMode::AutoLoad
                {
                    self.schedule_autoload_link_embeds_for_tab_with_privacy(tabs, tab_id, false)
                } else {
                    PluginTask::none()
                };
                if embed_task.is_empty() {
                    out.with_task(task)
                } else {
                    out.with_task(PluginTask::batch(vec![task, embed_task]))
                }
            }
            PluginEvent::TabOpenedBackground {
                tab_id,
                route,
                is_private,
            } => {
                let mut out = ChanOutcome::none();
                let eff_embed_mode = self.link_embed_mode.effective_for_privacy(is_private);
                tabs.entry_or_default(tab_id, is_private)
                    .set_effective_link_embed_mode(eff_embed_mode);
                self.apply_pending_fragment_post(tabs, tab_id, &route, is_private);
                let site_id = self.route_site_id(&route);
                let scoped_repo = self.repo.scoped_for_site(&site_id, is_private);
                let task = match &route {
                    ChanRoute::Thread {
                        board_code,
                        thread_no,
                        ..
                    } => {
                        let site_id = self.route_site_id(&route);
                        let key = (
                            site_id,
                            board_code.trim_matches('/').to_lowercase(),
                            *thread_no,
                        );
                        if self.pending_post_url_lookups.remove(&key) {
                            fetch_thread_from_post_url(scoped_repo, tab_id, board_code, *thread_no)
                        } else if let Some(existing_thread) =
                            tabs.get(tab_id).and_then(|s| s.thread_data().cloned())
                        {
                            self.sync_loaded_thread_tab_title(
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
                            load_thread_initial(scoped_repo, tab_id, board_code, *thread_no)
                        }
                    }
                    ChanRoute::Board {
                        board_code, page, ..
                    } => load_board_initial(
                        scoped_repo,
                        tab_id,
                        board_code,
                        *page,
                        self.settings.effective_auto_refresh_stale_boards_mins(),
                    ),
                    ChanRoute::Catalog { board_code, .. } => load_catalog_initial(
                        scoped_repo,
                        tab_id,
                        board_code,
                        self.settings.effective_auto_refresh_stale_boards_mins(),
                    ),
                    ChanRoute::Custom { .. } => PluginTask::none(),
                };
                out.with_task(task)
            }
            PluginEvent::TabRestored {
                tab_id,
                route,
                is_private,
            } => {
                let mut out = ChanOutcome::none();
                let eff_embed_mode = self.link_embed_mode.effective_for_privacy(is_private);
                tabs.entry_or_default(tab_id, is_private)
                    .set_effective_link_embed_mode(eff_embed_mode);
                if let ChanRoute::Thread {
                    board_code,
                    thread_no,
                    ..
                } = &route
                {
                    let def_w = self.default_state.viewport_width();
                    let def_h = self.default_state.viewport_height();
                    let global_auto_update = self.settings.auto_update_threads;
                    let (is_dead, needs_bg_load, allow_remote) = {
                        let state = tabs.entry_or_default(tab_id, is_private);
                        state.ensure_default_viewport(def_w, def_h);
                        state.ensure_thread_route();
                        let dead = state.is_dead() || Self::is_tab_dead(topo, tab_id);
                        let allow = state.is_auto_update_enabled(global_auto_update);
                        let needs_load = !dead
                            && !topo.workspace.is_tab_active_in_window(tab_id)
                            && state.thread_data().is_none();
                        if needs_load && allow && !self.should_use_fixture_transport() {
                            state.reset_refresh_timer();
                            state.set_is_auto_updating(true);
                        }
                        (dead, needs_load, allow)
                    };
                    if is_dead {
                        self.sync_tab_unread_badges(tabs, topo, &mut out, tab_id);
                    } else if needs_bg_load {
                        let site_id = self.route_site_id(&route);
                        let task = load_thread_restored_background(
                            self.repo.scoped_for_site(&site_id, is_private),
                            tab_id,
                            board_code,
                            *thread_no,
                            allow_remote,
                        );
                        return out.with_task(task);
                    }
                }
                out
            }
            PluginEvent::AllPrivateClosed => {
                self.private_screenshot_epoch
                    .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                self.latest_private_clipboard_screenshot = None;
                self.last_clipboard_payload = None;
                self.link_embed_service.clear_private_cache();
                scry_plugin_sdk::purge_ephemeral_player_files();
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
            PluginEvent::ContainerInputsChanged {
                container_id,
                is_private,
                ..
            } => {
                let mut out = ChanOutcome::none();
                if let Some(s) = tabs.get_mut(container_id) {
                    s.clear_merged_container_thread_ids();
                }
                if !self.rebuild_container_merged_posts(tabs, topo, &mut out, container_id)
                    && topo.active_tab == Some(container_id)
                {
                    let c_priv = is_private || self.is_tab_private(tabs, topo, container_id);
                    let children = Self::collect_child_threads(topo, container_id);
                    let mut in_ram = std::collections::HashMap::new();
                    for child in &children {
                        if let Some(t) = tabs.get(child.tab_id).and_then(|s| s.thread_data().cloned())
                        {
                            in_ram.insert(child.tab_id, t);
                        }
                    }
                    out.push_task(crate::core::tasks::load_container_initial(
                        self.repo.scoped(c_priv),
                        container_id,
                        children,
                        in_ram,
                    ));
                }
                out
            }
            PluginEvent::HeaderAction(action_id) => {
                if action_id == "open_archives" {
                    PluginOutcome::none().with_cross_url(
                        None,
                        "scry://archive/chan".to_string(),
                        scry_plugin_sdk::CrossUrlMode::OpenChild,
                    )
                } else {
                    PluginOutcome::none()
                }
            }
            PluginEvent::KeybindAction(action_id) => {
                if let Some(cmd) = ChanCommand::from_action_name(&action_id) {
                    let mut out = ChanOutcome::none();
                    let task =
                        self.handle_command_with_count(tabs, media, topo, &mut out, cmd, None);
                    out.with_task(task)
                } else {
                    PluginOutcome::none()
                }
            }
            PluginEvent::CountedKeybindAction { action_id, count } => {
                if let Some(cmd) = ChanCommand::from_action_name(&action_id) {
                    let mut out = ChanOutcome::none();
                    let task = self.handle_command_with_count(
                        tabs,
                        media,
                        topo,
                        &mut out,
                        cmd,
                        Some(count),
                    );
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
                self.default_state.set_viewport_size(vp_w, vp_h);
                if let Some(tid) = active_tab
                    && let Some(s) = tabs.get_mut(tid)
                {
                    s.set_viewport_size(vp_w, vp_h);
                }
                for (_, s) in tabs.iter_live_mut() {
                    s.set_viewport_size(vp_w, vp_h);
                }
                PluginOutcome::none()
            }
            PluginEvent::FileDropped {
                active_tab, path, ..
            } => {
                if let Some(tid) = active_tab {
                    let was_open = tabs.get(tid).is_some_and(|s| s.draft().is_open);
                    if self.sync_draft_destination_on_open(tabs, topo, tid, was_open) {
                        let is_priv = self.is_tab_private(tabs, topo, tid);
                        let target_site = self.effective_draft_site_id(tabs, topo, tid);
                        let caps = self.repo.capabilities(&target_site, None);
                        tabs.entry_or_default(tid, is_priv).update_draft(|d| {
                            d.is_open = true;
                            d.is_collapsed = false;
                            d.preview_mode = false;
                            d.captcha_focused = false;
                            let _ = d.add_attachment(
                                crate::model::draft::DraftAttachment::from_path(path),
                                caps.max_attachments_per_post,
                            );
                        });
                        let prep_task = self.prepare_quick_reply_for_tab(tabs, topo, tid);
                        PluginOutcome::from_task(prep_task)
                            .with_panel_action(PluginPanelAction::OpenForTab {
                                panel_key: QUICK_REPLY_PANEL_KEY.to_string(),
                                tab_id: tid,
                            })
                            .with_focus_target(scry_plugin_sdk::FocusTarget::PluginInput {
                                role: scry_plugin_sdk::PluginInputRole::ComposerBody,
                                select_all: false,
                            })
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
                    st.update_draft(|d| {
                        d.is_open = false;
                        d.captcha_focused = false;
                    });
                }
                PluginOutcome::none()
            }
            PluginEvent::PanelPinChanged { .. } => PluginOutcome::none(),
            PluginEvent::AuthRecoveryResolved(res) => {
                self.sync_cookie_and_privacy_to_repo();
                self.settings_state.sync_cookies(&self.cookie_store);
                let mut out = ChanOutcome::none();
                if let Some(tid) = res.tab_id {
                    let tab_is_private = topo.is_tab_private(tid);
                    if tab_is_private != res.is_private {
                        return out;
                    }
                    if let Some(st) = tabs.get_mut(tid) {
                        st.set_auth_recovery_status_feedback(res.status_feedback.clone());
                        st.invalidate_all_layouts();
                    }
                    if res.imported_count > 0 || res.is_manual_retry {
                        let task = self.trigger_cf_retry(tabs, topo, &mut out, tid, res.sub_key);
                        return out.with_task(task);
                    }
                    return out;
                }
                // Global Session & Privacy cookie import: retry any live non-private tabs blocked by AuthRecoveryState
                if res.imported_count > 0 && !res.is_private {
                    let blocked_tabs: Vec<TabId> = topo
                        .open_tabs()
                        .iter()
                        .filter_map(|lt| {
                            if lt.is_private {
                                return None;
                            }
                            let is_blocked = tabs
                                .get(lt.tab_id)
                                .is_some_and(|st| st.auth_recovery().is_some());
                            is_blocked.then_some(lt.tab_id)
                        })
                        .collect();
                    let mut tasks = Vec::new();
                    for tid in blocked_tabs {
                        if let Some(st) = tabs.get_mut(tid) {
                            st.invalidate_all_layouts();
                        }
                        tasks.push(self.trigger_cf_retry(tabs, topo, &mut out, tid, None));
                    }
                    return out.with_task(scry_plugin_sdk::PluginTask::batch(tasks));
                }
                out
            }
        }
    }

    fn tab_refresh_wave(
        &self,
        tab_id: TabId,
        snapshot: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> scry_core::RefreshWave {
        snapshot
            .tabs
            .get(tab_id)
            .map_or_else(scry_core::RefreshWave::default, |s| s.manual_refresh_wave())
    }

    fn tab_scroll_restore(
        &self,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        tab_id: TabId,
    ) -> Option<(StreamScrollerKind, f32)> {
        let route = state.topology.route(tab_id)?;
        let tab = state.tabs.get(tab_id)?;
        let scroller = match route {
            ChanRoute::Thread { .. } => StreamScrollerKind::Thread,
            ChanRoute::Board { .. } => StreamScrollerKind::Board,
            ChanRoute::Catalog { .. } => StreamScrollerKind::Catalog,
            _ => return None,
        };
        Some((scroller, tab.scroll_y().max(0.0)))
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
                    ChanCommand::JumpForward
                } else {
                    ChanCommand::JumpBackward
                };
                let mut out = ChanOutcome::none();
                let task = self.handle_command(tabs, state.media, topo, &mut out, cmd);
                Some(out.with_task(task))
            }
        }
    }

    fn on_tab_closed(&mut self, tab_id: TabId, is_private: bool) {
        self.hover_fetch_generations.remove(&tab_id);
        if is_private {
            self.last_clipboard_payload = None;
        }
    }

    fn cookie_store(&self) -> Option<scry_plugin_sdk::SharedCookieStore> {
        Some(self.cookie_store.shared().clone())
    }

    fn cookie_domains(&self) -> Vec<scry_core::CookieDomainSpec> {
        self.settings.all_cookie_domain_specs()
    }

    fn on_cookies_updated(&mut self) {
        self.settings_state.sync_cookies(&self.cookie_store);
        self.sync_cookie_and_privacy_to_repo();
    }

    fn on_proxy_policy_changed(&mut self, policy: &scry_core::ProxyPolicy) {
        if let Err(err) = self.repo.set_proxy_policy(policy) {
            tracing::warn!(
                plugin = "chan",
                proxy = %policy.redacted_display(),
                error = %err,
                "Failed to apply live ProxyPolicy; chan client failing closed"
            );
        }
        self.media_player = self.media_player.clone().with_proxy_policy(policy.clone());
        self.repo.set_media_player(self.media_player.clone());
    }

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.global_archive = settings.archive;
        self.global_card_layout = settings.card_layout;
        self.link_embed_mode = settings.link_embed_mode;
        self.settings.sync_effective_card_layout(self.global_card_layout);
        if self.settings.card_layout_override.inherit_global {
            self.settings_state.card_layout_max_width_draft =
                self.global_card_layout.max_card_width.to_string();
        }
        self.repo
            .set_archive_settings(self.effective_archive_settings());
        if let Some(ref mut ctx) = self.plugin_ctx
            && let Some(override_root) = settings
                .rolling_cache_dir_override
                .as_ref()
                .filter(|p| !p.as_os_str().is_empty())
        {
            ctx.rolling_cache_dir = override_root.join(CHAN_PLUGIN_ID);
        }
        let eff_rolling = self.effective_rolling_cache_dir();
        if self.repo.archive_store().rolling_cache_root() != eff_rolling {
            self.rebuild_repo_storage();
            if self.settings.rolling_cache_dir.is_none() {
                self.settings_state.rolling_cache_input =
                    eff_rolling.to_string_lossy().to_string();
            }
        }
        self.media_player = scry_plugin_sdk::ExternalMediaPlayer::from_settings(settings)
            .with_proxy_policy(self.repo.proxy_policy());
        self.repo.set_media_player(self.media_player.clone());
        if let Some(override_dir) = settings
            .saved_media_dir_override
            .as_ref()
            .filter(|p| !p.as_os_str().is_empty())
        {
            self.saved_media_dir = override_dir.clone();
        } else if let Some(ref ctx) = self.plugin_ctx {
            self.saved_media_dir = ctx.saved_media_dir.clone();
        }
        self.cookie_store
            .shared()
            .sync_shell_privacy_policy(settings);
        self.sync_cookie_and_privacy_to_repo();
        let default_shots = self.default_screenshots_directory();
        self.screenshot_prefs
            .update_from_shell(settings, default_shots);
    }

    fn supports_custom_container(&self) -> bool {
        true
    }

    fn preferred_card_width(&self) -> Option<(scry_core::CardWidthMode, f32)> {
        Some((
            self.settings.post_card_width_mode,
            self.settings.effective_post_card_max_width(),
        ))
    }

    fn feed_items(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<FeedItem> {
        let is_priv = snap.is_tab_private(tab_id);
        let site_id = self.route_site_id(route);
        let chan_site = self
            .settings
            .site_registry
            .get(site_id.as_str())
            .cloned()
            .unwrap_or_else(crate::model::api::ChanSite::four_chan);
        let tile_kind_for = |att: &crate::model::api::PostAttachment| -> CardMediaTileKind {
            if att.is_video() {
                CardMediaTileKind::Video
            } else if att.ext.eq_ignore_ascii_case(".gif") {
                CardMediaTileKind::Gif
            } else {
                CardMediaTileKind::Image
            }
        };
        let format_att_info = |att: &crate::model::api::PostAttachment| -> Option<String> {
            let kb = (att.fsize + 512) / 1024;
            match att.w.zip(att.h).filter(|&(w, h)| w > 0 && h > 0) {
                Some((w, h)) => Some(format!(
                    "📎 {}{} ({kb} KB, {w}×{h})",
                    att.filename, att.ext
                )),
                None if !att.filename.is_empty() => {
                    Some(format!("📎 {}{} ({kb} KB)", att.filename, att.ext))
                }
                _ => None,
            }
        };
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
                        let eff_b = p.effective_board(board_code);
                        let eff_atts = p.effective_attachments();
                        let media: Vec<FeedMediaAttachment> = eff_atts
                            .iter()
                            .enumerate()
                            .map(|(ai, att)| {
                                let tk = self
                                    .repo
                                    .peek_media(is_priv, &p.thread_thumb_ref_at(eff_b, *thread_no, ai));
                                let fk = self.repo.peek_media(
                                    is_priv,
                                    &p.thread_original_ref_at(eff_b, *thread_no, ai),
                                );
                                FeedMediaAttachment {
                                    thumbnail: tk,
                                    full_media: fk,
                                    kind: tile_kind_for(att),
                                    thumb_dims: att
                                        .tn_w
                                        .zip(att.tn_h)
                                        .filter(|&(w, h)| w > 0 && h > 0),
                                    natural_dims: att
                                        .w
                                        .zip(att.h)
                                        .filter(|&(w, h)| w > 0 && h > 0),
                                    external_url: Some(att.resolved_original_url(&chan_site, eff_b)),
                                    file_info: format_att_info(att),
                                    sensitive_blurred: att.spoiler,
                                }
                            })
                            .collect();
                        let thumb = media
                            .first()
                            .and_then(|m| m.thumbnail.clone())
                            .or_else(|| {
                                self.repo
                                    .peek_media(is_priv, &p.thread_thumb_ref(board_code, *thread_no))
                            });
                        let is_you = tab_state.is_you_post(p.no);
                        let mut header_badges = Vec::new();
                        if is_you {
                            header_badges.push("(You)".to_string());
                        }
                        if p.resto == 0 {
                            header_badges.push("OP".to_string());
                        }
                        let body_summary = idx
                            .clean_comments
                            .get(&p.no)
                            .cloned()
                            .or_else(|| p.clean_com())
                            .map(|c| {
                                crate::model::api::annotate_quote_references(
                                    &c,
                                    tab_state.you_posts(),
                                    Some(*thread_no),
                                )
                            })
                            .unwrap_or_else(|| format!("Post #{}", p.no));
                        FeedItem {
                            id: format!("{}:{}:{}:{}", site_id.as_str(), board_code, thread_no, p.no),
                            plugin_id: CHAN_PLUGIN_ID.to_string(),
                            plugin_badge: format!("/{}/", eff_b),
                            source_tab_id: tab_id,
                            source_label: format!("/{}/ #{}", eff_b, thread_no),
                            author: Some(p.clean_name()),
                            handle_or_subtitle: Some(format!("No.{}", p.no)),
                            title: p.clean_sub(),
                            header_badges,
                            sub_headers: Vec::new(),
                            body_summary,
                            timestamp_unix: p.time as i64,
                            timestamp_display: p
                                .now
                                .clone()
                                .unwrap_or_else(|| p.time.to_string()),
                            thumbnail_path: thumb,
                            media_layout: FeedMediaLayout::SideBySideThumbs,
                            media,
                            quoted_card: None,
                            footer_badges: Vec::new(),
                            is_unread: false,
                            is_highlighted: is_you,
                            target_url: chan_site.canonical_thread_uri(
                                eff_b,
                                *thread_no,
                                Some(p.no),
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
                        let eff_b = op.effective_board(board_code);
                        let eff_atts = op.effective_attachments();
                        let media: Vec<FeedMediaAttachment> = eff_atts
                            .iter()
                            .map(|att| {
                                let tk = self.repo.peek_media(
                                    is_priv,
                                    &att.board_thumb_ref(op.site_id.clone(), eff_b, op.time),
                                );
                                let fk = self.repo.peek_media(
                                    is_priv,
                                    &att.board_original_ref(op.site_id.clone(), eff_b, op.time),
                                );
                                FeedMediaAttachment {
                                    thumbnail: tk,
                                    full_media: fk,
                                    kind: tile_kind_for(att),
                                    thumb_dims: att
                                        .tn_w
                                        .zip(att.tn_h)
                                        .filter(|&(w, h)| w > 0 && h > 0),
                                    natural_dims: att
                                        .w
                                        .zip(att.h)
                                        .filter(|&(w, h)| w > 0 && h > 0),
                                    external_url: Some(att.resolved_original_url(&chan_site, eff_b)),
                                    file_info: format_att_info(att),
                                    sensitive_blurred: att.spoiler,
                                }
                            })
                            .collect();
                        let thumb = media
                            .first()
                            .and_then(|m| m.thumbnail.clone())
                            .or_else(|| self.repo.peek_media(is_priv, &op.board_thumb_ref(eff_b)));
                        Some(FeedItem {
                            id: format!("{}:{}:{}:{}", site_id.as_str(), eff_b, op.no, op.no),
                            plugin_id: CHAN_PLUGIN_ID.to_string(),
                            plugin_badge: format!("/{}/", eff_b),
                            source_tab_id: tab_id,
                            source_label: format!("/{}/ Board", eff_b),
                            author: Some(op.clean_name()),
                            handle_or_subtitle: Some(format!("No.{}", op.no)),
                            title: op.clean_sub(),
                            header_badges: vec!["OP".to_string()],
                            sub_headers: Vec::new(),
                            body_summary: op
                                .clean_com()
                                .unwrap_or_else(|| format!("Thread #{}", op.no)),
                            timestamp_unix: op.time as i64,
                            timestamp_display: op
                                .now
                                .clone()
                                .unwrap_or_else(|| op.time.to_string()),
                            thumbnail_path: thumb,
                            media_layout: FeedMediaLayout::SideBySideThumbs,
                            media,
                            quoted_card: None,
                            footer_badges: Vec::new(),
                            is_unread: false,
                            is_highlighted: false,
                            target_url: chan_site.canonical_thread_uri(eff_b, op.no, None),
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
        ts.draft().is_open && Self::tab_kind(snap.topology(), tid).is_some()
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
            _ => "",
        };
        let matches = state.matching_visible_post_indices(board_code, &self.compiled_filters);
        let current_match_idx = matches.iter().position(|&idx| idx == state.focused_idx());
        SearchStatus {
            match_count: matches.len(),
            current_match_idx,
        }
    }

    fn settings_sections(&self) -> Vec<PluginSettingsSection> {
        vec![
            PluginSettingsSection {
                id: "general".to_string(),
                label: "Reading".to_string(),
            },
            PluginSettingsSection {
                id: "auth".to_string(),
                label: "Session & Auth".to_string(),
            },
            PluginSettingsSection {
                id: "storage".to_string(),
                label: "Archiving & Storage".to_string(),
            },
            PluginSettingsSection {
                id: "external_archives".to_string(),
                label: "External Archives".to_string(),
            },
            PluginSettingsSection {
                id: "filters".to_string(),
                label: "Filters".to_string(),
            },
        ]
    }

    fn settings_section_spec(&self, section_id: &str) -> SettingsSectionSpec<Self::Message> {
        let default_storage = self.default_storage_directory();
        let default_rolling = self.default_rolling_cache_directory();
        chan_settings_section_spec_with_globals(
            section_id,
            &self.settings_state,
            &self.settings,
            &default_storage,
            &default_rolling,
            self.global_archive,
            self.global_card_layout,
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

        if self.repo.has_active_media_downloads() {
            subs.timers.push(PluginTimerSpec::new(
                "chan_media_download",
                Duration::from_millis(100),
                || Message::MediaDownloadTick,
            ));
            subs.wakeups.push(PluginWakeupSpec::new(
                "chan_media_notify",
                self.repo.media_notify(),
                || Message::MediaDownloadTick,
            ));
        }

        subs
    }

    fn on_shell_settings_changed_with_tabs(
        &mut self,
        settings: &scry_core::ShellSettings,
        tabs: &mut PluginTabStore<TabSession>,
        active_tab: Option<TabId>,
    ) -> PluginTask<Message> {
        let mode = settings.link_embed_mode;
        self.link_embed_mode = mode;
        for tab_id in tabs.live_ids() {
            let is_private = tabs.is_tab_private(tab_id);
            let eff = mode.effective_for_privacy(is_private);
            if let Some(sess) = tabs.get_mut(tab_id) {
                sess.set_effective_link_embed_mode(eff);
            }
        }
        if mode == scry_core::LinkEmbedMode::AutoLoad
            && let Some(tid) = active_tab
            && tabs.contains_live(tid)
            && !tabs.is_tab_private(tid)
        {
            return self.schedule_autoload_link_embeds_for_tab_with_privacy(tabs, tid, false);
        }
        PluginTask::none()
    }

    fn archive_screenshot_dir(
        &self,
        tab_id: TabId,
        route: &Self::Route,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Option<std::path::PathBuf> {
        if snap.is_tab_private(tab_id) {
            return None;
        }
        if let ChanRoute::Thread {
            board_code,
            thread_no,
            ..
        } = route
        {
            let site_id = self.route_site_id(route);
            let store = crate::model::archive_store::ArchiveStore::with_site_and_naming(
                &self.settings.storage_directory,
                site_id,
                self.settings.archive_naming_config.clone(),
            );
            return store
                .find_thread_dir(board_code, *thread_no)
                .map(|t_dir| t_dir.join("screenshots"));
        }
        None
    }

    fn prepare_screenshot(
        &mut self,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
        tab_id: TabId,
        scope: scry_core::ScreenshotCaptureScope,
        render_width_override: Option<u32>,
        effective_theme: scry_core::CustomColors,
    ) -> Result<scry_plugin_sdk::PreparedStreamScreenshot, String> {
        let font_scale = ctx.effective_post_font_scale();
        let timestamp_display_mode = ctx.timestamp_display_mode;
        self.sync_update_ctx(ctx, state.media);
        crate::core::screenshot::ChanScreenshotJob::prepare_for_shell(
            self,
            state.tabs,
            state.topology,
            tab_id,
            scope,
            render_width_override,
            font_scale,
            timestamp_display_mode,
            effective_theme,
        )
    }

    fn on_screenshot_clipboard_written(&mut self, payload: &scry_plugin_sdk::ClipboardPayload) {
        self.last_clipboard_payload = Some(payload.clone());
    }

    fn cli_subcommands(&self) -> &'static [PluginCliSubcommand] {
        crate::cli::CHAN_CLI_SUBCOMMAND_SPECS
    }

    fn claims_cli_url(&self, ctx: &PluginContext, url: &str) -> bool {
        let trimmed = url.trim();
        let matches_settings = |s: &crate::model::settings::AppSettings| -> bool {
            let Some((parsed, _)) = s
                .site_registry
                .parse_target_url_with_post(trimmed, &s.external_archives)
            else {
                return false;
            };
            trimmed.contains("://")
                || trimmed.starts_with('/')
                || matches!(
                    parsed,
                    SiteParsedTarget::Thread(_) | SiteParsedTarget::ArchivePost { .. }
                )
        };
        if matches_settings(&self.settings) {
            return true;
        }
        if ctx.config_file.exists()
            && let Some(loaded) = crate::model::settings::AppSettings::load_from(&ctx.config_file)
        {
            return matches_settings(&loaded);
        }
        false
    }

    fn execute_cli(
        &self,
        ctx: &PluginContext,
        subcommand: &str,
        args: &[String],
    ) -> Result<(), i32> {
        crate::execute_cli_with_context(ctx, subcommand, args)
    }

    fn agent_ops(&self) -> Option<std::sync::Arc<dyn scry_plugin_sdk::PluginAgentOps>> {
        Some(std::sync::Arc::new(ChanAgentOps))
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
        if let Some(sess) = snap.tab(tab_id) {
            if let Some(thread) = sess.thread_data() {
                for p in &thread.posts {
                    match_chan_post_for_open_tab(p, 100, matcher, &mut out);
                }
                return out;
            }
            if let Some(threads) = sess.catalog_data() {
                for t in threads {
                    let sub = t
                        .sub
                        .as_deref()
                        .map(crate::model::api::post::clean_html_comment)
                        .unwrap_or_default();
                    let com = t
                        .com
                        .as_deref()
                        .map(crate::model::api::post::clean_html_comment)
                        .unwrap_or_default();
                    let author = if t.name.trim().is_empty() {
                        "Anonymous".to_string()
                    } else {
                        t.name.clone()
                    };
                    if let Some(m) = matcher.first_match_range(&sub) {
                        out.push(scry_plugin_sdk::OpenTabMatch {
                            item_key: t.no,
                            author,
                            snippet: scry_core::build_search_snippet(&sub, Some(m.0), 140),
                            score: 110,
                        });
                    } else if let Some(m) = matcher.first_match_range(&com) {
                        out.push(scry_plugin_sdk::OpenTabMatch {
                            item_key: t.no,
                            author,
                            snippet: scry_core::build_search_snippet(&com, Some(m.0), 140),
                            score: 95,
                        });
                    } else if matcher.first_match_range(&author).is_some() {
                        let fallback = if !sub.is_empty() { &sub } else { &com };
                        out.push(scry_plugin_sdk::OpenTabMatch {
                            item_key: t.no,
                            author,
                            snippet: scry_core::build_search_snippet(fallback, None, 140),
                            score: 85,
                        });
                    }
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
        if let Some(sess) = snap.tab(tab_id)
            && (sess.thread_data().is_some() || sess.catalog_data().is_some())
        {
            return None;
        }
        let crate::model::tab::ChanRoute::Thread {
            board_code,
            thread_no,
            ..
        } = route
        else {
            return None;
        };
        let site_id = self.route_site_id(route);
        let repo = self.repo.scoped_for_site(&site_id, false);
        let board_code = board_code.clone();
        let thread_no = *thread_no;
        Some(Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let Some(thread) = repo.cached_thread_for_search(&board_code, thread_no)
                else {
                    return Vec::new();
                };
                let matcher = scry_plugin_sdk::CompiledTextMatcher::compile_search(&query);
                let mut out = Vec::new();
                for p in &thread.posts {
                    match_chan_post_for_open_tab(p, 95, &matcher, &mut out);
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
        let catalog_board = state.route(tab_id).and_then(|r| match r {
            ChanRoute::Catalog { board_code, .. } => Some(board_code.clone()),
            _ => None,
        });
        if let Some(sess) = state.tab_mut(tab_id)
            && let Some((intent, badge)) = try_focus_chan_session_item(
                tab_id,
                sess,
                item_key,
                catalog_board.as_deref(),
                &self.compiled_filters,
            )
        {
            self.pending_open_tab_focus.remove(&tab_id);
            let mut outcome = PluginOutcome::none().with_scroll_intent(intent);
            if let Some(b) = badge {
                outcome.badge_updates.push((tab_id, b));
            }
            return outcome;
        }
        self.pending_open_tab_focus.insert(tab_id, item_key);
        PluginOutcome::none()
    }

    fn context_sidebar_capabilities(
        &self,
        _tab_id: TabId,
        route: Option<&Self::Route>,
    ) -> scry_core::ContextSidebarCapabilities {
        scry_core::ContextSidebarCapabilities {
            info_panel: false,
            minimap_rail: matches!(route, None | Some(ChanRoute::Thread { .. })),
        }
    }

    fn project_context_sidebar(
        &self,
        tab_id: TabId,
        route: Option<&Self::Route>,
        _is_private: bool,
        snap: PluginSnapshot<'_, Self::Route, Self::TabState>,
    ) -> Vec<scry_core::ContextSidebarPanelSpec> {
        if !matches!(route, None | Some(ChanRoute::Thread { .. })) {
            return Vec::new();
        }
        let Some(sess) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let stream = sess.stream();
        let search_active =
            sess.in_page_search_highlight() && !sess.in_page_search_query().is_empty();
        let matcher = sess.in_page_search_matcher();
        let default_board = match route {
            Some(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
            _ => "",
        };
        let vis = sess.stream_visibility(default_board, &self.compiled_filters);

        let (items, unread_start_index) = if let Some(thread) = sess.thread_data() {
            if vis.visible_indices.is_empty() {
                return Vec::new();
            }
            let total = vis.visible_indices.len();
            let raw_total = thread.posts.len();
            let items = sess.cached_or_build_minimap_items(&vis, search_active, || {
                let replies_map = thread.replies_map();
                vis.visible_indices
                    .iter()
                    .enumerate()
                    .filter_map(|(vis_idx, &raw_idx)| {
                        let p = thread.posts.get(raw_idx)?;
                        let reply_count = replies_map.get(&p.no).map_or(0, Vec::len);
                        let plain = strip_chan_html_snippet(p.com.as_deref().unwrap_or(""));
                        let is_search_match = search_active
                            && matcher.matches_any(&[
                                &plain,
                                p.sub.as_deref().unwrap_or(""),
                                p.name.as_str(),
                            ]);
                        let is_you = sess.is_you_post(p.no);
                        let snippet = p
                            .sub
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or(plain.trim());
                        let preview = if snippet.is_empty() {
                            format!("No.{}", p.no)
                        } else {
                            format!("No.{} · {snippet}", p.no)
                        };
                        Some(scry_core::MinimapItem {
                            item_key: p.no,
                            has_media: p.has_file(),
                            is_search_match,
                            is_highlight: raw_idx == 0 || is_you,
                            density: (reply_count as f32 / 8.0).clamp(0.0, 1.0),
                            tooltip: scry_core::MinimapItem::format_tooltip(
                                vis_idx, total, &preview,
                            ),
                        })
                    })
                    .collect()
            });
            let unread = sess.unread_count();
            let unread_start = if unread > 0 && unread < raw_total {
                let raw_unread_start = raw_total.saturating_sub(unread);
                let pos = vis
                    .visible_indices
                    .partition_point(|&raw_idx| raw_idx < raw_unread_start);
                (pos < vis.visible_indices.len()).then_some(pos)
            } else {
                None
            };
            (items, unread_start)
        } else if !sess.merged_posts().is_empty() {
            let merged = sess.merged_posts();
            if vis.visible_indices.is_empty() {
                return Vec::new();
            }
            let total = vis.visible_indices.len();
            let items = sess.cached_or_build_minimap_items(&vis, search_active, || {
                vis.visible_indices
                    .iter()
                    .enumerate()
                    .filter_map(|(vis_idx, &raw_idx)| {
                        let m = merged.get(raw_idx)?;
                        let p = &m.post;
                        let plain = strip_chan_html_snippet(p.com.as_deref().unwrap_or(""));
                        let is_search_match = search_active && matcher.matches_any(&[&plain]);
                        let preview = if plain.trim().is_empty() {
                            format!("/{}/ No.{}", m.board_code, p.no)
                        } else {
                            format!("/{}/ {}", m.board_code, plain.trim())
                        };
                        Some(scry_core::MinimapItem {
                            item_key: p.no,
                            has_media: p.has_file(),
                            is_search_match,
                            is_highlight: p.resto == 0,
                            density: 0.0,
                            tooltip: scry_core::MinimapItem::format_tooltip(
                                vis_idx, total, &preview,
                            ),
                        })
                    })
                    .collect()
            });
            (items, None)
        } else {
            return Vec::new();
        };

        let focused_vis_idx = (!items.is_empty()).then(|| {
            vis.visible_indices
                .binary_search(&stream.focused_idx)
                .unwrap_or_else(|pos| pos.min(items.len().saturating_sub(1)))
        });

        vec![scry_core::ContextSidebarPanelSpec::minimap(
            scry_core::MinimapSpec::from_stream_items(
                items,
                focused_vis_idx,
                stream.scroll_y,
                stream.viewport_height,
                stream.content_height,
                140.0,
                unread_start_index,
            )
            .with_viewport_index_ratios(stream.effective_viewport_index_ratios()),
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
        let scry_core::ContextSidebarAction::MinimapScrubRatio(ratio) = *action else {
            return PluginOutcome::none();
        };
        if !matches!(route, None | Some(ChanRoute::Thread { .. })) {
            return PluginOutcome::none();
        }
        let Some(sess) = state.tab_mut(tab_id) else {
            return PluginOutcome::none();
        };
        let default_board = match route {
            Some(ChanRoute::Thread { board_code, .. }) => board_code.as_str(),
            _ => "",
        };
        let vis = sess.stream_visibility(default_board, &self.compiled_filters);
        let (raw_total, scroller, is_thread) = if let Some(thread) = sess.thread_data() {
            (
                thread.posts.len(),
                scry_plugin_sdk::StreamScrollerKind::Primary,
                true,
            )
        } else if !sess.merged_posts().is_empty() {
            (
                sess.merged_posts().len(),
                scry_plugin_sdk::StreamScrollerKind::Container,
                false,
            )
        } else {
            return PluginOutcome::none();
        };
        let vis_total = vis.visible_indices.len();
        if vis_total == 0 {
            return PluginOutcome::none();
        }
        let tab_kind = match route {
            Some(r) => TabKind::View(r.clone()),
            None => TabKind::Container,
        };
        let (vis_idx, target_y) = crate::core::geometry::scrub_minimap_ratio_headless(
            sess,
            &tab_kind,
            &self.compiled_filters,
            ratio,
            vis_total,
            crate::core::geometry::PostCardLayoutParams::from_settings(&self.settings),
        );
        let raw_idx = vis
            .visible_indices
            .get(vis_idx)
            .copied()
            .unwrap_or(vis_idx)
            .min(raw_total.saturating_sub(1));
        sess.focus_item(raw_idx);
        let mut outcome = PluginOutcome::none().with_scroll_intent(scry_plugin_sdk::ScrollIntent {
            tab_id,
            scroller,
            op: scry_plugin_sdk::ScrollOp::ScrollToY(target_y),
        });
        if is_thread {
            sess.mark_thread_index_read(raw_idx, raw_total);
            outcome.badge_updates.push((tab_id, sess.tab_badge(false)));
        }
        outcome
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
        let Some(sess) = snap.tab(tab_id) else {
            return Vec::new();
        };
        let scroll_y = sess.stream().scroll_y.max(0.0);
        let vp_h = if sess.stream().viewport_height > 120.0 {
            sess.stream().viewport_height
        } else {
            viewport_height.max(240.0)
        };
        let mut out = Vec::new();

        match route {
            ChanRoute::Catalog { board_code, site } => {
                let site_cfg = self.repo.site_registry().get(site).cloned().unwrap_or_else(crate::model::api::endpoint::ChanSite::four_chan);
                let threads = sess.visible_catalog_threads(board_code, &self.compiled_filters);
                if threads.is_empty() {
                    return out;
                }
                let range = scry_core::visible_catalog_grid_range(
                    threads.len(),
                    viewport_width,
                    vp_h,
                    scroll_y,
                    1.0,
                );
                for th in &threads[range] {
                    let copy_url = Some(site_cfg.thread_url(board_code, th.no));
                    out.push(scry_core::HintCandidate::plugin_action(
                        format!("cat:{}", th.no),
                        self.id(),
                        tab_id,
                        format!("cat:{}", th.no),
                        copy_url,
                    ));
                }
            }
            ChanRoute::Thread {
                board_code,
                thread_no,
                site,
                ..
            } => {
                let Some(thread) = sess.thread_data() else {
                    return out;
                };
                let site_cfg = self.repo.site_registry().get(site).cloned().unwrap_or_else(crate::model::api::endpoint::ChanSite::four_chan);
                let posts = &thread.posts;
                if posts.is_empty() {
                    return out;
                }
                let range = scry_core::visible_stream_hint_range(
                    sess.stream(),
                    posts.len(),
                    vp_h,
                    140.0,
                );

                for post in &posts[range] {
                    let path = vec![post.no];
                    collect_chan_post_hint_targets(
                        self.id(),
                        tab_id,
                        &site_cfg,
                        board_code,
                        *thread_no,
                        post,
                        &path,
                        &thread.posts,
                        sess,
                        &mut out,
                        0,
                    );
                }
            }
            ChanRoute::Board {
                board_code, site, ..
            } => {
                let Some(board_page) = sess.board_data() else {
                    return out;
                };
                let site_cfg = self.repo.site_registry().get(site).cloned().unwrap_or_else(crate::model::api::endpoint::ChanSite::four_chan);
                let mut flat_posts = Vec::new();
                for th in &board_page.threads {
                    let op_no = th.posts.first().map(|p| p.no).unwrap_or(0);
                    for post in &th.posts {
                        flat_posts.push((th, op_no, post));
                    }
                }
                if flat_posts.is_empty() {
                    return out;
                }
                let range = scry_core::visible_stream_hint_range(
                    sess.stream(),
                    flat_posts.len(),
                    vp_h,
                    140.0,
                );
                for &(th, op_no, post) in &flat_posts[range] {
                    let path = vec![post.no];
                    collect_chan_post_hint_targets(
                        self.id(),
                        tab_id,
                        &site_cfg,
                        board_code,
                        op_no,
                        post,
                        &path,
                        &th.posts,
                        sess,
                        &mut out,
                        0,
                    );
                }
            }
            ChanRoute::Custom { .. } => {}
        }
        out
    }

    fn activate_hint_target(
        &mut self,
        tab_id: TabId,
        route: &Self::Route,
        is_private: bool,
        target_id: &str,
        kind: scry_core::HintActivationKind,
        state: PluginStateRef<'_, Self::Route, Self::TabState>,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        if let Some(tno_str) = target_id.strip_prefix("cat:")
            && let Ok(thread_no) = tno_str.parse::<u64>()
        {
            let (board_code, site) = match route {
                ChanRoute::Catalog { board_code, site } | ChanRoute::Board { board_code, site, .. } => {
                    (board_code.clone(), site.clone())
                }
                _ => return PluginOutcome::none(),
            };
            let title = format!("/{board_code}/ #{thread_no}");
            let target_route = ChanRoute::Thread {
                board_code,
                thread_no,
                title: title.clone(),
                site,
            };
            let bg = matches!(
                kind,
                scry_core::HintActivationKind::Secondary | scry_core::HintActivationKind::Background
            );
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

        if let Some(rest) = target_id.strip_prefix("embed:") {
            let mut parts = rest.splitn(2, ':');
            let Some(post_no_str) = parts.next() else {
                return PluginOutcome::none();
            };
            let Some(raw_url) = parts.next() else {
                return PluginOutcome::none();
            };
            let Ok(post_no) = post_no_str.parse::<u64>() else {
                return PluginOutcome::none();
            };
            let Some(key) = scry_core::LinkEmbedKey::parse(raw_url) else {
                return PluginOutcome::none();
            };
            let is_loaded = state
                .tabs
                .get(tab_id)
                .and_then(|s| s.link_embed_state(&key))
                .is_some_and(scry_core::LinkEmbedState::is_loaded)
                || self.link_embed_service.peek_cached(&key, is_private).is_some();
            let browser_url = crate::core::link_embed::resolve_embed_browser_url(&key, raw_url);
            let ps_msg = match (is_loaded, kind) {
                (_, scry_core::HintActivationKind::Secondary) => {
                    crate::core::message::PostStreamMessage::OpenLinkEmbedBrowser {
                        url: browser_url,
                    }
                }
                (true, _) => crate::core::message::PostStreamMessage::OpenLinkEmbedPrimary {
                    key,
                    raw_url: raw_url.to_string(),
                },
                (false, _) => crate::core::message::PostStreamMessage::LoadLinkEmbed {
                    key,
                    post_no,
                },
            };
            let msg = crate::core::message::Message::PostStream(ps_msg);
            let ctx = scry_plugin_sdk::PluginUpdateContext {
                active_tab: Some(tab_id),
                is_private,
                current_window: None,
                window_size: scry_core::Size2D::new(1200.0, 800.0),
                modifiers: scry_core::KeyModifiers::default(),
                ..Default::default()
            };
            return self.update(ctx, state, msg);
        }

        if let Some(rest) = target_id.strip_prefix("quote:") {
            let mut parts = rest.splitn(3, ':');
            let Some(path_str) = parts.next() else {
                return PluginOutcome::none();
            };
            let Some(q_kind) = parts.next() else {
                return PluginOutcome::none();
            };
            let Some(q_arg) = parts.next() else {
                return PluginOutcome::none();
            };
            let path: Vec<u64> = path_str
                .split('/')
                .filter_map(|s| s.parse::<u64>().ok())
                .collect();
            if path.is_empty() {
                return PluginOutcome::none();
            }
            let target = match q_kind {
                "local" => {
                    let Ok(no) = q_arg.parse::<u64>() else {
                        return PluginOutcome::none();
                    };
                    crate::model::api::post::QuoteTarget::Local(no)
                }
                "xb" => crate::model::api::post::QuoteTarget::CrossBoard(q_arg.to_string()),
                "xt" => {
                    let mut xparts = q_arg.splitn(3, ':');
                    let Some(b) = xparts.next() else {
                        return PluginOutcome::none();
                    };
                    let Ok(tno) = xparts.next().unwrap_or_default().parse::<u64>() else {
                        return PluginOutcome::none();
                    };
                    let pno = xparts.next().and_then(|s| s.parse::<u64>().ok());
                    crate::model::api::post::QuoteTarget::CrossThread {
                        board_code: b.to_string(),
                        thread_no: tno,
                        post_no: pno,
                    }
                }
                _ => return PluginOutcome::none(),
            };
            if kind == scry_core::HintActivationKind::Background {
                let site = match route {
                    ChanRoute::Catalog { site, .. }
                    | ChanRoute::Board { site, .. }
                    | ChanRoute::Thread { site, .. } => site.clone(),
                    ChanRoute::Custom { .. } => "4chan".to_string(),
                };
                match &target {
                    crate::model::api::post::QuoteTarget::CrossBoard(b) => {
                        let target_route = ChanRoute::Catalog {
                            board_code: b.clone(),
                            site,
                        };
                        return PluginOutcome::none().with_nav(
                            Some(tab_id),
                            scry_core::NavAction::OpenBackground {
                                route: target_route,
                                title: format!("/{b}/"),
                            },
                        );
                    }
                    crate::model::api::post::QuoteTarget::CrossThread {
                        board_code: b,
                        thread_no: tno,
                        ..
                    } => {
                        let title = format!("/{b}/ #{tno}");
                        let target_route = ChanRoute::Thread {
                            board_code: b.clone(),
                            thread_no: *tno,
                            title: title.clone(),
                            site,
                        };
                        return PluginOutcome::none().with_nav(
                            Some(tab_id),
                            scry_core::NavAction::OpenBackground {
                                route: target_route,
                                title,
                            },
                        );
                    }
                    crate::model::api::post::QuoteTarget::Local(_)
                    | crate::model::api::post::QuoteTarget::Url(_) => {}
                }
            }
            let ps_msg = match kind {
                scry_core::HintActivationKind::Secondary => {
                    crate::core::message::PostStreamMessage::QuoteRightClickedAt { path, target }
                }
                _ => crate::core::message::PostStreamMessage::QuoteLeftClicked { path, target },
            };
            let msg = crate::core::message::Message::PostStream(ps_msg);
            let ctx = scry_plugin_sdk::PluginUpdateContext {
                active_tab: Some(tab_id),
                is_private,
                current_window: None,
                window_size: scry_core::Size2D::new(1200.0, 800.0),
                modifiers: scry_core::KeyModifiers::default(),
                ..Default::default()
            };
            return self.update(ctx, state, msg);
        }
        PluginOutcome::none()
    }
}

pub(crate) fn chan_hint_path_key(path: &[u64]) -> String {
    path.iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join("/")
}

#[allow(clippy::too_many_arguments)]
fn collect_chan_post_hint_targets(
    plugin_id: &str,
    tab_id: TabId,
    site: &crate::model::api::endpoint::ChanSite,
    board_code: &str,
    thread_no: u64,
    post: &crate::model::api::post::Post,
    path: &[u64],
    posts: &[crate::model::api::post::Post],
    sess: &crate::core::TabSession,
    out: &mut Vec<scry_core::HintCandidate>,
    depth: usize,
) {
    use crate::model::api::post::{CommentToken, QuoteTarget, clean_html_comment, tokenize_comment_spans};

    let path_key = chan_hint_path_key(path);
    if let Some(ref raw_com) = post.com {
        let cleaned = clean_html_comment(raw_com);
        let mut span_idx = 0usize;
        for line in cleaned.lines() {
            for sp in tokenize_comment_spans(line) {
                match sp.token {
                    CommentToken::Url { url, .. } => {
                        out.push(scry_core::HintCandidate::open_url(
                            format!("chan:span:{path_key}:{span_idx}"),
                            url,
                        ));
                        span_idx += 1;
                    }
                    CommentToken::Quote { target, .. } => {
                        let id = format!("chan:span:{path_key}:{span_idx}");
                        span_idx += 1;
                        let (tid, copy_url) = match target {
                            QuoteTarget::Local(qno) => (
                                format!("quote:{path_key}:local:{qno}"),
                                Some(format!("{}#p{qno}", site.thread_url(board_code, thread_no))),
                            ),
                            QuoteTarget::CrossThread {
                                board_code: b,
                                thread_no: tno,
                                post_no,
                            } => {
                                let p_suffix = post_no
                                    .map(|p| format!("#p{p}"))
                                    .unwrap_or_default();
                                let p_arg = post_no
                                    .map(|p| p.to_string())
                                    .unwrap_or_default();
                                (
                                    format!("quote:{path_key}:xt:{b}:{tno}:{p_arg}"),
                                    Some(format!("{}{p_suffix}", site.thread_url(&b, tno))),
                                )
                            }
                            QuoteTarget::CrossBoard(b) => (
                                format!("quote:{path_key}:xb:{b}"),
                                Some(site.catalog_url(&b)),
                            ),
                            QuoteTarget::Url(u) => {
                                out.push(scry_core::HintCandidate::open_url(id, u));
                                continue;
                            }
                        };
                        out.push(scry_core::HintCandidate::plugin_action(
                            id, plugin_id, tab_id, tid, copy_url,
                        ));
                    }
                    CommentToken::Text(_) => {}
                }
            }
        }
        if sess.effective_link_embed_mode() != scry_core::LinkEmbedMode::Off {
            for (embed_idx, (key, raw_url)) in
                scry_core::extract_embed_keys_from_text(&cleaned).into_iter().enumerate()
            {
                let id = crate::core::link_embed::chan_embed_hint_id(&path_key, embed_idx);
                let tid = format!("embed:{}:{raw_url}", post.no);
                out.push(scry_core::HintCandidate::plugin_action(
                    id,
                    plugin_id,
                    tab_id,
                    tid,
                    Some(key.canonical_url),
                ));
            }
        }
    }

    // Backlink reply pills on this post
    let stream_idx = sess.stream_index();
    if let Some(backlinks) = stream_idx.replies_map.get(&post.no) {
        for &reply_no in backlinks {
            let copy_url = Some(format!(
                "{}#p{reply_no}",
                site.thread_url(board_code, thread_no)
            ));
            out.push(scry_core::HintCandidate::plugin_action(
                format!("chan:backlink:{path_key}:{reply_no}"),
                plugin_id,
                tab_id,
                format!("quote:{path_key}:local:{reply_no}"),
                copy_url,
            ));
        }
    }

    // Recursively tag links/quotes inside expanded nested reply cards (capped at depth 6)
    if depth < 6 {
        for child_no in sess.stream().reply_tree.children_at(path) {
            if let Some(child_post) = posts.iter().find(|p| p.no == child_no) {
                let mut child_path = path.to_vec();
                child_path.push(child_no);
                collect_chan_post_hint_targets(
                    plugin_id,
                    tab_id,
                    site,
                    board_code,
                    thread_no,
                    child_post,
                    &child_path,
                    posts,
                    sess,
                    out,
                    depth + 1,
                );
            }
        }
    }
}

fn match_chan_post_for_open_tab(
    post: &crate::model::api::post::Post,
    base_score: i32,
    matcher: &scry_plugin_sdk::CompiledTextMatcher,
    out: &mut Vec<scry_plugin_sdk::OpenTabMatch>,
) {
    let author = if post.name.trim().is_empty() {
        "Anonymous".to_string()
    } else {
        post.name.clone()
    };
    let sub = post
        .sub
        .as_deref()
        .map(crate::model::api::post::clean_html_comment)
        .unwrap_or_default();
    let com = post
        .com
        .as_deref()
        .map(crate::model::api::post::clean_html_comment)
        .unwrap_or_default();
    if let Some(m) = matcher.first_match_range(&sub) {
        out.push(scry_plugin_sdk::OpenTabMatch {
            item_key: post.no,
            author,
            snippet: scry_core::build_search_snippet(&sub, Some(m.0), 140),
            score: base_score + 15,
        });
    } else if let Some(m) = matcher.first_match_range(&com) {
        out.push(scry_plugin_sdk::OpenTabMatch {
            item_key: post.no,
            author,
            snippet: scry_core::build_search_snippet(&com, Some(m.0), 140),
            score: base_score,
        });
    } else if matcher.first_match_range(&author).is_some() {
        let fallback = if !sub.is_empty() { &sub } else { &com };
        out.push(scry_plugin_sdk::OpenTabMatch {
            item_key: post.no,
            author,
            snippet: scry_core::build_search_snippet(fallback, None, 140),
            score: base_score - 12,
        });
    } else if let Some(ref fname) = post.filename
        && matcher.is_match(fname)
    {
        out.push(scry_plugin_sdk::OpenTabMatch {
            item_key: post.no,
            author,
            snippet: format!("[File] {fname}"),
            score: base_score - 10,
        });
    }
}

fn match_post_or_gallery_tile(
    post: &crate::model::api::Post,
    item_key: u64,
) -> Option<(u64, usize)> {
    let pk = post.stream_key();
    if pk == item_key || post.no == item_key {
        return Some((pk, 0));
    }
    let att_count = post.attachment_count();
    for ai in 1..att_count {
        if crate::model::session::TabSession::gallery_tile_item_key(pk, ai) == item_key {
            return Some((pk, ai));
        }
    }
    None
}

fn focus_chan_post_stream_item(
    tab_id: TabId,
    sess: &mut crate::model::session::TabSession,
    pos: usize,
    pk: u64,
    att_idx: usize,
    scroller: scry_plugin_sdk::StreamScrollerKind,
) -> scry_plugin_sdk::ScrollIntent {
    let is_gallery = sess.view_mode() == crate::model::session::ThreadViewMode::Gallery;
    sess.focus_item(pos);
    sess.set_active_attachment_at_path(vec![pk], att_idx);
    let align_key = if is_gallery {
        crate::model::session::TabSession::gallery_tile_item_key(pk, att_idx)
    } else {
        pk
    };
    scry_plugin_sdk::ScrollIntent {
        tab_id,
        scroller,
        op: scry_plugin_sdk::ScrollOp::AlignItem {
            item_key: align_key,
            sub_path: None,
            slot: scry_plugin_sdk::ScrollSlot::Card,
            mode: scry_plugin_sdk::ScrollAlignMode::AlignEdge { align_top: true },
        },
    }
}

fn try_focus_chan_session_item(
    tab_id: TabId,
    sess: &mut crate::model::session::TabSession,
    item_key: u64,
    catalog_board: Option<&str>,
    filters: &[crate::model::filter::FilterRule],
) -> Option<(scry_plugin_sdk::ScrollIntent, Option<scry_core::TabBadge>)> {
    if let Some((pos, pk, att_idx, total_posts)) = sess.thread_data().and_then(|thread| {
        let total = thread.posts.len();
        thread
            .posts
            .iter()
            .enumerate()
            .find_map(|(pos, p)| {
                match_post_or_gallery_tile(p, item_key).map(|(pk, ai)| (pos, pk, ai, total))
            })
    }) {
        let intent = focus_chan_post_stream_item(
            tab_id,
            sess,
            pos,
            pk,
            att_idx,
            scry_plugin_sdk::StreamScrollerKind::Primary,
        );
        sess.mark_thread_index_read(pos, total_posts);
        let badge = Some(sess.tab_badge(false));
        return Some((intent, badge));
    }
    if let Some((pos, pk, att_idx)) = sess
        .merged_posts()
        .iter()
        .enumerate()
        .find_map(|(pos, m)| {
            match_post_or_gallery_tile(&m.post, item_key).map(|(pk, ai)| (pos, pk, ai))
        })
    {
        let intent = focus_chan_post_stream_item(
            tab_id,
            sess,
            pos,
            pk,
            att_idx,
            scry_plugin_sdk::StreamScrollerKind::Container,
        );
        return Some((intent, None));
    }
    if let Some((pos, pk)) = sess.board_data().and_then(|board| {
        board.threads.iter().enumerate().find_map(|(pos, t)| {
            t.op()
                .and_then(|op| match_post_or_gallery_tile(op, item_key))
                .map(|(pk, _)| (pos, pk))
        })
    }) {
        sess.focus_item(pos);
        return Some((
            scry_plugin_sdk::ScrollIntent {
                tab_id,
                scroller: scry_plugin_sdk::StreamScrollerKind::Board,
                op: scry_plugin_sdk::ScrollOp::AlignItem {
                    item_key: pk,
                    sub_path: None,
                    slot: scry_plugin_sdk::ScrollSlot::Card,
                    mode: scry_plugin_sdk::ScrollAlignMode::AlignEdge { align_top: true },
                },
            },
            None,
        ));
    }
    if let Some(board_code) = catalog_board {
        let visible = sess.visible_catalog_threads(board_code, filters);
        if let Some(pos) = visible.iter().position(|t| t.no == item_key) {
            sess.focus_item(pos);
            return Some((
                scry_plugin_sdk::ScrollIntent {
                    tab_id,
                    scroller: scry_plugin_sdk::StreamScrollerKind::Catalog,
                    op: scry_plugin_sdk::ScrollOp::AlignItem {
                        item_key,
                        sub_path: None,
                        slot: scry_plugin_sdk::ScrollSlot::Card,
                        mode: scry_plugin_sdk::ScrollAlignMode::AlignEdge { align_top: true },
                    },
                },
                None,
            ));
        }
    } else if let Some(threads) = sess.catalog_data()
        && let Some(pos) = threads.iter().position(|t| t.no == item_key)
    {
        sess.focus_item(pos);
        return Some((
            scry_plugin_sdk::ScrollIntent {
                tab_id,
                scroller: scry_plugin_sdk::StreamScrollerKind::Catalog,
                op: scry_plugin_sdk::ScrollOp::AlignItem {
                    item_key,
                    sub_path: None,
                    slot: scry_plugin_sdk::ScrollSlot::Card,
                    mode: scry_plugin_sdk::ScrollAlignMode::AlignEdge { align_top: true },
                },
            },
            None,
        ));
    }
    None
}

struct ChanAgentOps;

impl scry_plugin_sdk::PluginAgentOps for ChanAgentOps {
    fn agent_fetch(
        &self,
        ctx: &PluginContext,
        url: &str,
        opts: &scry_plugin_sdk::AgentFetchOptions,
    ) -> Result<scry_plugin_sdk::AgentDocument, String> {
        crate::core::agent_bridge::agent_fetch(ctx, url, opts)
    }

    fn agent_search(
        &self,
        ctx: &PluginContext,
        opts: &scry_plugin_sdk::AgentSearchOptions,
    ) -> Result<Vec<scry_plugin_sdk::AgentSearchHit>, String> {
        crate::core::agent_bridge::agent_search(ctx, opts)
    }

    fn agent_list_archives(
        &self,
        ctx: &PluginContext,
        opts: &scry_plugin_sdk::PluginArchiveScanOptions,
    ) -> Result<Vec<scry_plugin_sdk::AgentArchiveEntry>, String> {
        crate::core::agent_bridge::agent_list_archives(ctx, opts)
    }

    fn agent_save_media(
        &self,
        ctx: &PluginContext,
        url: &str,
        post_id: Option<&str>,
        attachment_idx: usize,
        output: Option<&std::path::Path>,
    ) -> Result<scry_plugin_sdk::AgentSaveMediaResult, String> {
        crate::core::agent_bridge::agent_save_media(ctx, url, post_id, attachment_idx, output)
    }

    fn agent_archive_thread(
        &self,
        ctx: &PluginContext,
        url: &str,
    ) -> Result<scry_plugin_sdk::AgentArchiveEntry, String> {
        crate::core::agent_bridge::agent_archive_thread(ctx, url)
    }

    fn delete_archive_entry(
        &self,
        ctx: &PluginContext,
        site: &str,
        container: &str,
        thread_id: &str,
    ) -> Result<(), String> {
        crate::core::agent_bridge::delete_archive_entry(ctx, site, container, thread_id)
    }

    fn supports_archive_rescan(&self) -> bool {
        true
    }

    fn rescan_archive(&self, ctx: &PluginContext, clean_rebuild: bool) -> Result<String, String> {
        crate::core::agent_bridge::rescan_archive(ctx, clean_rebuild)
    }
}

fn strip_chan_html_snippet(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(128));
    let mut in_tag = false;
    let mut prev_space = false;
    for ch in raw.chars() {
        match ch {
            '<' => {
                in_tag = true;
                if !prev_space && !out.is_empty() {
                    out.push(' ');
                    prev_space = true;
                }
            }
            '>' => {
                in_tag = false;
            }
            _ if in_tag => {}
            c if c.is_whitespace() => {
                if !prev_space && !out.is_empty() {
                    out.push(' ');
                    prev_space = true;
                }
            }
            c => {
                out.push(c);
                prev_space = false;
            }
        }
        if out.len() >= 120 {
            break;
        }
    }
    out.replace("&gt;", ">")
        .replace("&lt;", "<")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&amp;", "&")
        .trim()
        .to_string()
}

#[cfg(test)]
mod display_name_tests {
    use scry_plugin_sdk::PluginCore;

    #[test]
    fn chan_core_short_display_name_is_generic_chan() {
        let plugin = crate::core::ChanCore::new();
        assert_eq!(plugin.name(), "Chan");
        assert_eq!(plugin.short_display_name(), "Chan");
    }

    #[test]
    fn strip_chan_html_snippet_removes_tags_and_decodes_entities() {
        let raw = r##"<a href="#p123" class="quotelink">&gt;&gt;123</a><br><span class="quote">&gt;be me &amp; friend</span>"##;
        let plain = super::strip_chan_html_snippet(raw);
        assert_eq!(plain, ">>123 >be me & friend");
    }

    #[test]
    fn minimap_viewport_highlight_tracks_real_content_height_and_scrub_focus() {
        use super::ChanRoute;
        use crate::model::api::{Post, Thread};
        use crate::model::session::TabSession;
        use scry_core::ContextSidebarBody;

        let total = 200usize;
        let posts: Vec<Post> = (0..total)
            .map(|i| Post {
                no: 1000 + i as u64,
                resto: if i == 0 { 0 } else { 1000 },
                com: Some(format!("Post body #{i}")),
                ..Default::default()
            })
            .collect();
        let thread = Thread {
            posts,
            ..Default::default()
        };
        let route = ChanRoute::Thread {
            site: "4chan".to_string(),
            board_code: "g".to_string(),
            thread_no: 1000,
            title: String::new(),
        };
        let mut sess = TabSession::with_thread(thread);

        // Realistic 200-post thread where actual rendered content_height is 56,000px (~280px/post),
        // mouse-wheel scrolled to the exact middle (scroll_y = 28,000px, viewport_height = 800px)
        // while focused_idx remains at 0 (mouse-wheel scrolling must NOT be snapped back to focus!).
        sess.set_viewport_size(1000.0, 800.0);
        sess.set_content_height(56_000.0);
        sess.set_scroll_y(28_000.0);
        sess.focus_item(0);

        let mut tabs = scry_core::PluginTabStore::new();
        tabs.insert(1, sess, false);
        let ws = scry_plugin_sdk::ShellWorkspace::new();
        let open_panels: Vec<scry_plugin_sdk::OpenPanelInfo> = Vec::new();
        let mut media = scry_plugin_sdk::MediaStore::new();
        let mut core = crate::core::ChanCore::new();

        let snap = scry_plugin_sdk::PluginSnapshot {
            tabs: &tabs,
            topology: scry_plugin_sdk::PluginTopology::new(&ws, "chan", Some(1), &open_panels),
            media: &media,
        };
        let panels = core.project_context_sidebar(1, Some(&route), false, snap);
        let ContextSidebarBody::Minimap(ref spec) = panels[0].body else {
            panic!("expected minimap");
        };
        // At 50% scroll_y of 56,000px with focused_idx == 0, viewport_start_ratio MUST stay ~0.50
        // (neither clamped to 1.0 nor snapped back to 0.0!).
        assert!(
            (spec.viewport_start_ratio - 0.5).abs() < 0.05,
            "viewport_start_ratio should be ~0.50 at middle of 56,000px thread even when focused_idx=0, got {}..{}",
            spec.viewport_start_ratio,
            spec.viewport_end_ratio
        );

        // Now simulate clicking/scrubbing the minimap to 75% via MinimapScrubRatio:
        // must emit absolute ScrollOp::ScrollToY and move viewport_start_ratio smoothly to ~0.75.
        let scrub_out = core.on_context_sidebar_action(
            1,
            Some(&route),
            false,
            &scry_core::ContextSidebarAction::MinimapScrubRatio(0.75),
            scry_plugin_sdk::PluginStateRef {
                tabs: &mut tabs,
                topology: scry_plugin_sdk::PluginTopology::new(&ws, "chan", Some(1), &open_panels),
                media: &mut media,
            },
        );
        assert!(
            scrub_out
                .scroll_intents
                .iter()
                .any(|i| matches!(i.op, scry_plugin_sdk::ScrollOp::ScrollToY(_))),
            "minimap scrub must emit absolute ScrollOp::ScrollToY, got {:?}",
            scrub_out.scroll_intents
        );
        let snap2 = scry_plugin_sdk::PluginSnapshot {
            tabs: &tabs,
            topology: scry_plugin_sdk::PluginTopology::new(&ws, "chan", Some(1), &open_panels),
            media: &media,
        };
        let panels2 = core.project_context_sidebar(1, Some(&route), false, snap2);
        let ContextSidebarBody::Minimap(ref spec2) = panels2[0].body else {
            panic!("expected minimap");
        };
        assert_eq!(spec2.focused_index, Some(150));
        assert!(
            (spec2.viewport_start_ratio - 0.75).abs() < 0.05,
            "during minimap click/scrub to 0.75, viewport band should track ~0.75, got {}..{}",
            spec2.viewport_start_ratio,
            spec2.viewport_end_ratio
        );

        // Simulate snapping to very bottom (G / End / SnapEnd sentinel scroll_y = 1_000_000.0)
        // on a 4,000px thread with 800px viewport: band must be 0.80..1.00 (NOT 1.00..1.00!).
        let sess_mut = tabs.get_mut(1).unwrap();
        sess_mut.set_content_height(4_000.0);
        sess_mut.set_viewport_size(1000.0, 800.0);
        sess_mut.set_scroll_y(1_000_000.0);
        sess_mut.focus_item(total - 1);
        let snap3 = scry_plugin_sdk::PluginSnapshot {
            tabs: &tabs,
            topology: scry_plugin_sdk::PluginTopology::new(&ws, "chan", Some(1), &open_panels),
            media: &media,
        };
        let panels3 = core.project_context_sidebar(1, Some(&route), false, snap3);
        let ContextSidebarBody::Minimap(ref spec3) = panels3[0].body else {
            panic!("expected minimap");
        };
        assert!(
            (spec3.viewport_start_ratio - 0.80).abs() < 0.01
                && (spec3.viewport_end_ratio - 1.0).abs() < 0.01,
            "at very bottom of Chan thread with SnapEnd sentinel, viewport band must be 0.80..1.00, got {}..{}",
            spec3.viewport_start_ratio,
            spec3.viewport_end_ratio
        );
    }

    #[test]
    fn read_only_umigalaxy_tab_suppresses_quick_reply_and_emits_toast_on_posting_keybinds() {
        use super::ChanRoute;
        use crate::core::message::{Message, PostStreamMessage};
        use crate::model::api::{Post, SiteId, Thread};
        use crate::model::command::ChanCommand;
        use crate::model::session::TabSession;
        use scry_core::{ShellTabKind, TabTree, WindowGeometry};
        use scry_plugin_sdk::{PluginRoute, PluginRouteMeta, RuntimeWindowId};

        let mut core = crate::core::ChanCore::new();
        let mut ws = scry_plugin_sdk::ShellWorkspace::new();
        let open_panels: Vec<scry_plugin_sdk::OpenPanelInfo> = Vec::new();
        let mut media = scry_plugin_sdk::MediaStore::new();
        let mut tabs = scry_core::PluginTabStore::new();

        let umi_route = ChanRoute::Thread {
            site: SiteId::umi_galaxy().to_string(),
            board_code: "anime-manga".to_string(),
            thread_no: 133,
            title: "Classic Anime".to_string(),
        };
        let fc_route = ChanRoute::Thread {
            site: SiteId::four_chan().to_string(),
            board_code: "g".to_string(),
            thread_no: 1000,
            title: "Technology".to_string(),
        };
        let ec_route = ChanRoute::Thread {
            site: SiteId::eight_chan_moe().to_string(),
            board_code: "tech".to_string(),
            thread_no: 2000,
            title: "8chan Tech".to_string(),
        };

        let make_pr = |title: &str, route: &ChanRoute| {
            let meta = PluginRouteMeta {
                canonical_uri: None,
                default_title: title.to_string(),
                icon: String::new(),
                display_type: "Thread".to_string(),
            };
            PluginRoute::from_typed("chan", meta, route).expect("typed chan route")
        };

        let mut tree = TabTree::new();
        let umi_tab = tree.add_tab(
            None,
            "Classic Anime".to_string(),
            ShellTabKind::View(make_pr("Classic Anime", &umi_route)),
        );
        let fc_tab = tree.add_tab(
            None,
            "Technology".to_string(),
            ShellTabKind::View(make_pr("Technology", &fc_route)),
        );
        let ec_tab = tree.add_tab(
            None,
            "8chan Tech".to_string(),
            ShellTabKind::View(make_pr("8chan Tech", &ec_route)),
        );
        let _ = ws.open_window(
            RuntimeWindowId::unique(),
            tree,
            WindowGeometry::default(),
            false,
        );

        let umi_thread = Thread {
            posts: vec![Post {
                no: 133,
                resto: 0,
                name: "void".to_string(),
                capcode: Some("admin".to_string()),
                trip: Some("[CFND] [AFND]".to_string()),
                com: Some("Classic anime discussion".to_string()),
                site_id: Some(SiteId::umi_galaxy()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let fc_thread = Thread {
            posts: vec![Post {
                no: 1000,
                resto: 0,
                com: Some("4chan OP".to_string()),
                site_id: Some(SiteId::four_chan()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let ec_thread = Thread {
            posts: vec![Post {
                no: 2000,
                resto: 0,
                com: Some("8chan OP".to_string()),
                site_id: Some(SiteId::eight_chan_moe()),
                ..Default::default()
            }],
            ..Default::default()
        };

        tabs.insert(umi_tab, TabSession::with_thread(umi_thread), false);
        tabs.insert(fc_tab, TabSession::with_thread(fc_thread), false);
        tabs.insert(ec_tab, TabSession::with_thread(ec_thread), false);

        // 1. Read-only Umi Galaxy tab: supports_posting == false, destinations empty, every
        //    posting command/action keeps draft closed and emits a clear read-only TabToast.
        let topo_umi = scry_plugin_sdk::PluginTopology::new(&ws, "chan", Some(umi_tab), &open_panels);
        assert!(!core.tab_supports_posting(topo_umi, umi_tab));
        assert!(core.available_post_destinations(&tabs, topo_umi, umi_tab).is_empty());

        for msg in [
            Message::CommandTriggered(ChanCommand::OpenQuickReply),
            Message::CommandTriggered(ChanCommand::ToggleQuickReply),
            Message::CommandTriggered(ChanCommand::QuoteSelectedPost),
            Message::CommandTriggered(ChanCommand::DeleteSelectedPost),
            Message::PostStream(PostStreamMessage::QuotePost(133)),
            Message::PostStream(PostStreamMessage::OpenDeletePost(133)),
        ] {
            let mut out = crate::core::ChanOutcome::default();
            let topo = scry_plugin_sdk::PluginTopology::new(&ws, "chan", Some(umi_tab), &open_panels);
            let _ = core.update_inner(&mut tabs, &mut media, topo, &mut out, msg);
            let sess = tabs.get(umi_tab).unwrap();
            assert!(
                !sess.draft().is_open,
                "Umi Galaxy tab must never open Quick Reply draft"
            );
            assert!(
                sess.delete_confirm().is_none(),
                "Umi Galaxy tab must never open delete confirmation"
            );
            assert!(
                out.tab_toasts.iter().any(|intent| {
                    intent.tab_id == umi_tab
                        && intent.toast.message.contains("Umi Galaxy is read-only")
                }),
                "Expected read-only TabToast on Umi Galaxy tab, got: {:?}",
                out.tab_toasts
            );
        }

        // 2. Writable 4chan and 8chan.moe tabs still open Quick Reply normally.
        for writable_tab in [fc_tab, ec_tab] {
            let mut out = crate::core::ChanOutcome::default();
            let topo =
                scry_plugin_sdk::PluginTopology::new(&ws, "chan", Some(writable_tab), &open_panels);
            assert!(core.tab_supports_posting(topo, writable_tab));
            assert!(!core.available_post_destinations(&tabs, topo, writable_tab).is_empty());
            let _ = core.update_inner(
                &mut tabs,
                &mut media,
                topo,
                &mut out,
                Message::CommandTriggered(ChanCommand::OpenQuickReply),
            );
            assert!(
                tabs.get(writable_tab).unwrap().draft().is_open,
                "Writable tab {writable_tab} must open Quick Reply on OpenQuickReply command"
            );
            assert!(
                !out.tab_toasts
                    .iter()
                    .any(|intent| intent.toast.message.contains("read-only")),
                "Writable tab {writable_tab} must not emit read-only toast"
            );
        }
    }
}
