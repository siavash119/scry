use std::collections::HashSet;
use std::path::PathBuf;

use bough_core::{
    FeedItem, KeyPressInput, NavAction, PluginKeybindSpec, RouteMeta, TabBadge, TabId, TabNode,
};
use bough_iced::{
    AppPalette, OpenPluginContainer, OpenPluginTab, PluginContext, PluginHeaderAction,
    PluginOutcome, PluginRouteMeta, PluginSettingsSection, PluginUpdateContext, PluginViewContext,
    SearchStatus, ViewPlugin,
};
use iced::{Element, Subscription, Task, Widget};

use crate::gui::app::tasks::{
    fetch_archive_threads, fetch_board, fetch_catalog, fetch_thread,
};
use crate::gui::app::{CHAN_PLUGIN_ID, ChanPlugin, IcedApp, Message, TabSession};
use crate::gui::components::content::ContentArea;
use crate::gui::components::quick_reply::{QuickReplyMessage, QuickReplyPanel};
use crate::gui::components::settings_modal::{SettingsModal, SettingsModalState};
use crate::model::api::endpoint::{ParsedTarget, parse_target_url_with_post};
use crate::model::archive_store::ArchiveStore;
use crate::model::command::{
    AppCommand, KeyPressAction, KeyPressContext, default_keybinds, resolve_key_press,
};
use crate::model::cookie_store::CookieStore;
use crate::model::settings::AppSettings;
use crate::model::tab::{ChanRoute, TabKind};

impl ChanPlugin {
    fn sync_update_ctx(&mut self, ctx: PluginUpdateContext) {
        self.current_modifiers = ctx.modifiers;
        self.window_width = ctx.window_size.width;
        self.window_height = ctx.window_size.height;
        self.tab_tree.active_tab_id = ctx
            .active_tab
            .filter(|id| self.tab_tree.nodes.contains_key(id));
    }

    fn ensure_shadow_tab_node(&mut self, tab_id: TabId, route: &ChanRoute, is_private: bool) {
        if let Some(existing) = self.tab_tree.nodes.get_mut(&tab_id) {
            existing.kind = TabKind::View(route.clone());
            existing.is_private = is_private;
        } else {
            let mut node = TabNode::new(
                tab_id,
                None,
                route.default_title(),
                TabKind::View(route.clone()),
            );
            node.is_private = is_private;
            self.tab_tree.nodes.insert(tab_id, node);
            if !self.tab_tree.root_tabs.contains(&tab_id) {
                self.tab_tree.root_tabs.push(tab_id);
            }
        }
    }

    fn apply_pending_fragment_post(&mut self, tab_id: TabId, route: &ChanRoute) {
        if let ChanRoute::Thread {
            board_code,
            thread_no,
            ..
        } = route
        {
            let key = (board_code.trim_matches('/').to_lowercase(), *thread_no);
            if let Some(target_post) = self.pending_route_target_posts.remove(&key) {
                self.tab_states
                    .entry(tab_id)
                    .or_default()
                    .pending_target_post = Some(target_post);
            }
        }
    }

    fn is_cmd_allowed_while_input_focused(cmd: AppCommand) -> bool {
        matches!(
            cmd,
            AppCommand::SubmitPost
                | AppCommand::LoadCaptcha
                | AppCommand::ToggleCaptchaFocus
                | AppCommand::TogglePostPreview
                | AppCommand::FocusFilterInput
                | AppCommand::OpenArchive
                | AppCommand::IncreaseFontSize
                | AppCommand::DecreaseFontSize
                | AppCommand::ResetFontSize
                | AppCommand::ScreenshotThread
                | AppCommand::TogglePostSelection
                | AppCommand::ToggleSelectedOnly
                | AppCommand::ToggleQuickReply
                | AppCommand::CloseOverlay
        )
    }
}

impl ViewPlugin for ChanPlugin {
    type Route = ChanRoute;
    type Settings = AppSettings;
    type Message = Message;

    fn id(&self) -> &'static str {
        CHAN_PLUGIN_ID
    }

    fn name(&self) -> &'static str {
        "4chan & Archives"
    }

    fn description(&self) -> &'static str {
        "Offline-first 4chan imageboard browser, recursive reply tree, and local SQLite archiver."
    }

    fn init(&mut self, ctx: &PluginContext, mut settings: Self::Settings) -> Task<Self::Message> {
        self.plugin_ctx = Some(ctx.clone());
        settings.config_path = Some(ctx.config_file.clone());

        let os_defaults = AppSettings::default();
        if settings.storage_directory == os_defaults.storage_directory {
            settings.storage_directory = ctx.plugin_data_dir.join("storage");
        }
        if settings.screenshots_directory == os_defaults.screenshots_directory {
            settings.screenshots_directory = ctx.plugin_data_dir.join("screenshots");
        }

        if self.cookie_store.cookie_path.is_none() && self.cookie_store.cookies.is_empty() {
            let cookie_path = if let Ok(explicit) = std::env::var("RSCHAN_COOKIES_FILE")
                && !explicit.trim().is_empty()
            {
                PathBuf::from(explicit.trim())
            } else {
                ctx.plugin_data_dir.join("cookies.json")
            };
            self.cookie_store = CookieStore::load_from_path(&cookie_path);
        }

        self.apply_settings(settings);
        Task::none()
    }

    fn on_profile_paths_changed(&mut self, ctx: &PluginContext) {
        let prev_data_dir = self.plugin_ctx.as_ref().map(|c| c.plugin_data_dir.clone());
        self.plugin_ctx = Some(ctx.clone());
        self.settings.config_path = Some(ctx.config_file.clone());
        if let Some(ref prev_data) = prev_data_dir {
            if self.settings.storage_directory == prev_data.join("storage") {
                self.settings.storage_directory = ctx.plugin_data_dir.join("storage");
            }
            if self.settings.screenshots_directory == prev_data.join("screenshots") {
                self.settings.screenshots_directory = ctx.plugin_data_dir.join("screenshots");
            }
            if self.cookie_store.cookie_path.as_ref() == Some(&prev_data.join("cookies.json")) {
                self.cookie_store.cookie_path = Some(ctx.plugin_data_dir.join("cookies.json"));
            }
        }
        let mut modal = SettingsModalState::new(&self.settings);
        modal.sync_cookies(&self.cookie_store);
        self.settings_modal = modal;
    }

    fn settings(&self) -> Self::Settings {
        self.settings.clone()
    }

    fn export_settings(&self) -> Self::Settings {
        let mut exported = self.settings.clone();
        exported.config_path = None;
        exported.session_path = None;
        if let Some(ctx) = &self.plugin_ctx {
            let os_defaults = AppSettings::default();
            if exported.storage_directory == ctx.plugin_data_dir.join("storage") {
                exported.storage_directory = os_defaults.storage_directory;
            }
            if exported.screenshots_directory == ctx.plugin_data_dir.join("screenshots") {
                exported.screenshots_directory = os_defaults.screenshots_directory;
            }
        }
        exported
    }

    fn apply_settings(&mut self, mut settings: Self::Settings) {
        if let Some(ctx) = &self.plugin_ctx {
            settings.config_path = Some(ctx.config_file.clone());
            settings.session_path = None;
            let os_defaults = AppSettings::default();
            if settings.storage_directory == os_defaults.storage_directory {
                settings.storage_directory = ctx.plugin_data_dir.join("storage");
            }
            if settings.screenshots_directory == os_defaults.screenshots_directory {
                settings.screenshots_directory = ctx.plugin_data_dir.join("screenshots");
            }
        }
        self.settings = settings;
        self.active_palette = self.settings.resolve_palette();
        self.compiled_filters = self.settings.compile_filters();
        self.compiled_keybinds = self.settings.compile_keybinds();
        self.quick_reply_window.width = self.settings.quick_reply_width.max(320.0);
        self.quick_reply_window.height = self.settings.quick_reply_height.max(240.0);
        let mut modal = SettingsModalState::new(&self.settings);
        modal.sync_cookies(&self.cookie_store);
        self.settings_modal = modal;
        let tab_ids: Vec<TabId> = self.tab_tree.nodes.keys().copied().collect();
        for tab_id in tab_ids {
            self.ensure_focused_item_visible(tab_id);
        }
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
        let nav = match target {
            ParsedTarget::Board { board_code } => NavAction::OpenNew {
                title: format!("/{}/ - Board", board_code),
                route: ChanRoute::Board {
                    board_code,
                    page: 1,
                    site: "4chan".to_string(),
                },
            },
            ParsedTarget::Catalog { board_code } => NavAction::OpenNew {
                title: format!("/{}/ - Catalog", board_code),
                route: ChanRoute::Catalog {
                    board_code,
                    site: "4chan".to_string(),
                },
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
                        site: "4chan".to_string(),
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
                site: "4chan".to_string(),
            },
        )]
    }

    fn sidebar_header_actions(&self) -> Vec<PluginHeaderAction> {
        let is_archive_active = matches!(
            self.tab_tree.get_active_tab().map(|t| &t.kind),
            Some(TabKind::View(ChanRoute::Archive { .. }))
        );
        vec![PluginHeaderAction {
            action_id: "open_archives".to_string(),
            icon: "🗄".to_string(),
            label: "Archives".to_string(),
            is_active: is_archive_active,
        }]
    }

    fn on_header_action(
        &mut self,
        action_id: &str,
        ctx: PluginUpdateContext,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        self.sync_update_ctx(ctx);
        if action_id == "open_archives" {
            let task = self.handle_command(AppCommand::OpenArchive);
            return self.take_outcome(task);
        }
        PluginOutcome::none()
    }

    fn on_session_tree_loaded(&mut self, tabs: &[(TabId, Self::Route, TabBadge, bool)]) {
        for (tab_id, route, badge, is_private) in tabs {
            self.ensure_shadow_tab_node(*tab_id, route, *is_private);
            if let Some(node) = self.tab_tree.nodes.get_mut(tab_id) {
                node.badge = badge.clone();
            }
            self.last_activated_route.insert(*tab_id, route.clone());
            let is_dead = badge.alert_label.is_some();
            if badge.primary_count > 0 || badge.highlight_count > 0 || is_dead {
                let state = self.tab_states.entry(*tab_id).or_insert_with(|| TabSession {
                    viewport_width: self.default_state.viewport_width,
                    viewport_height: self.default_state.viewport_height,
                    ..Default::default()
                });
                state.unread_count = badge.primary_count;
                state.unread_you_count = badge.highlight_count;
                state.is_dead = is_dead;
            }
        }
    }

    fn sync_open_tree(
        &mut self,
        tabs: &[OpenPluginTab<Self::Route>],
        containers: &[OpenPluginContainer<Self::Route>],
    ) {
        self.tab_tree.nodes.clear();
        self.tab_tree.root_tabs.clear();
        let mut active_id = None;

        for t in tabs {
            let mut node = TabNode::new(
                t.tab_id,
                None,
                t.title.clone(),
                TabKind::View(t.route.clone()),
            );
            node.badge = t.badge.clone();
            node.is_private = t.is_private;
            self.tab_tree.nodes.insert(t.tab_id, node);
            self.tab_tree.root_tabs.push(t.tab_id);
            if t.is_active {
                active_id = Some(t.tab_id);
            }
        }

        for c in containers {
            let mut child_ids = Vec::new();
            for (cid, croute, ctitle, cpriv) in &c.child_routes {
                child_ids.push(*cid);
                self.tab_tree
                    .nodes
                    .entry(*cid)
                    .and_modify(|n| {
                        n.parent_id = Some(c.container_id);
                    })
                    .or_insert_with(|| {
                        let mut cn = TabNode::new(
                            *cid,
                            Some(c.container_id),
                            ctitle.clone(),
                            TabKind::View(croute.clone()),
                        );
                        cn.is_private = *cpriv;
                        cn
                    });
            }
            let mut cnode = TabNode::new(
                c.container_id,
                None,
                c.title.clone(),
                TabKind::Container,
            );
            cnode.children = child_ids;
            cnode.is_private = c.is_private;
            self.tab_tree.nodes.insert(c.container_id, cnode);
            if !self.tab_tree.root_tabs.contains(&c.container_id) {
                self.tab_tree.root_tabs.push(c.container_id);
            }
            if c.is_active {
                active_id = Some(c.container_id);
            }
        }

        self.tab_tree.active_tab_id = active_id;
    }

    fn on_tab_activated(
        &mut self,
        tab_id: TabId,
        route: &Self::Route,
        is_private: bool,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        self.ensure_shadow_tab_node(tab_id, route, is_private);
        self.tab_tree.active_tab_id = Some(tab_id);

        let prev = self.last_activated_route.insert(tab_id, route.clone());
        if prev.as_ref().is_some_and(|p| !self.routes_match(p, route)) {
            self.tab_states_reset_for_replaced_tab(tab_id);
        }
        self.apply_pending_fragment_post(tab_id, route);

        let task = self.switch_to_active_tab();
        self.take_outcome(task)
    }

    fn on_tab_opened_background(
        &mut self,
        tab_id: TabId,
        route: &Self::Route,
        is_private: bool,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        self.ensure_shadow_tab_node(tab_id, route, is_private);
        self.last_activated_route.insert(tab_id, route.clone());
        self.apply_pending_fragment_post(tab_id, route);

        let fetch_dir = (!is_private).then(|| self.settings.storage_directory.clone());
        let task = match route {
            ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            } => {
                if self
                    .tab_states
                    .get(&tab_id)
                    .and_then(|s| s.thread_data.as_ref())
                    .is_some()
                {
                    Task::none()
                } else {
                    fetch_thread(tab_id, board_code, *thread_no, fetch_dir)
                }
            }
            ChanRoute::Board {
                board_code, page, ..
            } => fetch_board(tab_id, board_code, *page, fetch_dir),
            ChanRoute::Catalog { board_code, .. } => fetch_catalog(tab_id, board_code, fetch_dir),
            ChanRoute::Archive { board_code } => fetch_archive_threads(
                tab_id,
                board_code.clone(),
                self.settings.storage_directory.clone(),
            ),
            ChanRoute::Custom { .. } => Task::none(),
        };
        self.take_outcome(task)
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, _is_private: bool) {
        if let Some(session) = self.tab_states.remove(&tab_id) {
            self.closed_tab_sessions.insert(tab_id, session);
        }
        self.last_activated_route.remove(&tab_id);
        if self.quick_reply_window.pinned_tab_id == Some(tab_id) {
            self.quick_reply_window.pinned_tab_id = None;
        }
    }

    fn on_tab_restored(
        &mut self,
        tab_id: TabId,
        route: &Self::Route,
        is_private: bool,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        self.ensure_shadow_tab_node(tab_id, route, is_private);
        self.last_activated_route.insert(tab_id, route.clone());
        if let Some(session) = self.closed_tab_sessions.remove(&tab_id) {
            self.tab_states.insert(tab_id, session);
        }
        PluginOutcome::none()
    }

    fn on_closed_tabs_pruned(&mut self, retained_closed_ids: &HashSet<TabId>) {
        self.closed_tab_sessions
            .retain(|id, _| retained_closed_ids.contains(id));
    }

    fn on_all_private_closed(&mut self) {
        crate::gui::media::clear_private_media_cache();
        self.gif_cache
            .retain(|p, _| !ArchiveStore::is_private_path(p));
    }

    fn on_container_activated(
        &mut self,
        container_id: TabId,
        descendants: &[(TabId, Self::Route)],
        is_private: bool,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        let mut child_ids = Vec::new();
        for (cid, croute) in descendants {
            child_ids.push(*cid);
            self.ensure_shadow_tab_node(*cid, croute, is_private);
            if let Some(cn) = self.tab_tree.nodes.get_mut(cid) {
                cn.parent_id = Some(container_id);
            }
        }
        let cnode = self
            .tab_tree
            .nodes
            .entry(container_id)
            .or_insert_with(|| {
                TabNode::new(
                    container_id,
                    None,
                    "Container".to_string(),
                    TabKind::Container,
                )
            });
        cnode.kind = TabKind::Container;
        cnode.children = child_ids;
        cnode.is_private = is_private;
        self.tab_tree.active_tab_id = Some(container_id);

        let task = self.switch_to_active_tab();
        self.take_outcome(task)
    }

    fn on_container_children_changed(
        &mut self,
        container_id: TabId,
        descendants: &[(TabId, Self::Route)],
        is_private: bool,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        if let Some(state) = self.tab_states.get_mut(&container_id) {
            state.merged_container_thread_ids.clear();
        }
        self.on_container_activated(container_id, descendants, is_private)
    }

    fn update(
        &mut self,
        ctx: PluginUpdateContext,
        msg: Self::Message,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        self.sync_update_ctx(ctx);
        let is_settings_msg = matches!(msg, Message::Settings(_));
        let clears_status = matches!(
            msg,
            Message::Settings(
                crate::gui::components::settings_modal::SettingsMessage::Open
                    | crate::gui::components::settings_modal::SettingsMessage::Close
                    | crate::gui::components::settings_modal::SettingsMessage::TabSelected(_)
            )
        );
        let prev_saved = if is_settings_msg {
            (
                self.settings_modal.status_message.take(),
                self.settings_modal.status_message_tab.take(),
                self.settings_modal.status_message_section.take(),
            )
        } else {
            (
                self.settings_modal.status_message.clone(),
                self.settings_modal.status_message_tab,
                self.settings_modal.status_message_section.clone(),
            )
        };

        let task = IcedApp::update(self, msg);
        let mut out = self.take_outcome(task);

        let newly_emitted = if is_settings_msg {
            if self.settings_modal.status_message.is_some() {
                self.settings_modal.status_message.clone()
            } else {
                if !clears_status {
                    self.settings_modal.status_message = prev_saved.0;
                    self.settings_modal.status_message_tab = prev_saved.1;
                    self.settings_modal.status_message_section = prev_saved.2;
                }
                None
            }
        } else if self.settings_modal.status_message != prev_saved.0 {
            self.settings_modal.status_message.clone()
        } else {
            None
        };

        if let Some(raw_status) = newly_emitted {
            let trimmed = raw_status.trim();
            if !trimmed.is_empty() {
                let lower = trimmed.to_ascii_lowercase();
                let is_err = trimmed.starts_with('⚠')
                    || lower.starts_with("error")
                    || lower.starts_with("failed")
                    || lower.starts_with("invalid")
                    || lower.starts_with("cannot");
                let clean = trimmed
                    .trim_start_matches('✓')
                    .trim_start_matches('⚠')
                    .trim()
                    .to_string();
                let status = if is_err {
                    bough_iced::SettingsStatus::Error(clean)
                } else {
                    bough_iced::SettingsStatus::Success(clean)
                };
                out = out.with_settings_status(status);
            }
        }
        out
    }

    fn view<'a>(
        &'a self,
        tab_id: TabId,
        route: &Self::Route,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, Self::Message> {
        self.last_view_palette.set(Some(ctx.palette));
        ContentArea::view_plugin_route(self, tab_id, route, ctx)
    }

    fn supports_custom_container(&self) -> bool {
        true
    }

    fn view_container<'a>(
        &'a self,
        container_id: TabId,
        descendants: &[(TabId, Self::Route)],
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, Self::Message>> {
        self.last_view_palette.set(Some(ctx.palette));
        let title = self
            .tab_tree
            .nodes
            .get(&container_id)
            .map(|n| n.title.as_str())
            .unwrap_or("Container");
        let child_thread_count = descendants
            .iter()
            .filter(|(_, r)| matches!(r, ChanRoute::Thread { .. }))
            .count();
        Some(ContentArea::view_plugin_container(
            self,
            container_id,
            title,
            child_thread_count,
            ctx,
        ))
    }

    fn feed_items(&self, tab_id: TabId, route: &Self::Route) -> Vec<FeedItem> {
        let is_priv = self.is_tab_private(tab_id);
        let store = (!is_priv).then(|| ArchiveStore::new(&self.settings.storage_directory));
        match route {
            ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            } => {
                let Some(tab_state) = self.tab_states.get(&tab_id) else {
                    return Vec::new();
                };
                let Some(ref td) = tab_state.thread_data else {
                    return Vec::new();
                };
                td.posts
                    .iter()
                    .filter(|p| {
                        tab_state.is_post_visible_in_tab(p, board_code, &self.compiled_filters)
                    })
                    .map(|p| {
                        let thumb = if p.has_file() {
                            store
                                .as_ref()
                                .and_then(|s| s.peek_cached_thread_thumbnail(board_code, *thread_no, p))
                        } else {
                            None
                        };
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
                let Some(state) = self.tab_states.get(&tab_id) else {
                    return Vec::new();
                };
                let Some(ref index) = state.board_data else {
                    return Vec::new();
                };
                index
                    .threads
                    .iter()
                    .filter_map(|t| {
                        let op = t.op()?;
                        let thumb = if op.has_file() {
                            store
                                .as_ref()
                                .and_then(|s| s.peek_cached_board_thumbnail(board_code, op))
                        } else {
                            None
                        };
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

    fn view_overlay<'a>(
        &'a self,
        _window_id: Option<iced::window::Id>,
        active_tab: Option<TabId>,
        window_size: iced::Size,
        palette: AppPalette,
    ) -> Option<Element<'a, Self::Message>> {
        if self.detached_qr_open || self.quick_reply_window.detached_window_id.is_some() {
            return None;
        }
        let target_id = self
            .quick_reply_window
            .pinned_tab_id
            .filter(|id| self.tab_tree.nodes.contains_key(id))
            .or_else(|| active_tab.filter(|id| self.tab_tree.nodes.contains_key(id)))?;
        let state = self.tab_states.get(&target_id)?;
        if !state.draft.is_open {
            return None;
        }
        let node = self.tab_tree.nodes.get(&target_id)?;
        let p = palette;
        Some(
            QuickReplyPanel::view(
                &state.draft,
                state.draft_comment_content.as_ref(),
                &state.you_posts,
                &node.kind,
                &self.quick_reply_window,
                self.cookie_store.has_active_pass(),
                false,
                window_size.width,
                window_size.height,
                &p,
            )
            .map(Message::QuickReply)
            .boxed(),
        )
    }

    fn view_auxiliary_window<'a>(
        &'a self,
        aux_key: &str,
        _window_id: iced::window::Id,
        window_size: iced::Size,
        palette: AppPalette,
    ) -> Element<'a, Self::Message> {
        if aux_key == "quick_reply" {
            let target_id = self.quick_reply_target_tab_id();
            let target_state = target_id
                .and_then(|id| self.tab_states.get(&id))
                .unwrap_or(&self.default_state);
            let tab_kind = target_id
                .and_then(|id| self.tab_tree.nodes.get(&id))
                .map(|n| &n.kind)
                .unwrap_or(&TabKind::Container);
            let p = palette;
            return QuickReplyPanel::view(
                &target_state.draft,
                target_state.draft_comment_content.as_ref(),
                &target_state.you_posts,
                tab_kind,
                &self.quick_reply_window,
                self.cookie_store.has_active_pass(),
                true,
                window_size.width.max(self.quick_reply_window.width),
                window_size.height.max(self.quick_reply_window.height),
                &p,
            )
            .map(Message::QuickReply)
            .boxed();
        }
        iced::widget::Space::new().boxed()
    }

    fn auxiliary_window_title(&self, aux_key: &str) -> String {
        if aux_key == "quick_reply" {
            return self.auxiliary_qr_title();
        }
        self.name().to_string()
    }

    fn on_auxiliary_window_resized(
        &mut self,
        aux_key: &str,
        width: f32,
        height: f32,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        if aux_key == "quick_reply" {
            let w = width.max(320.0);
            let h = height.max(240.0);
            self.quick_reply_window.width = w;
            self.quick_reply_window.height = h;
            if (self.settings.quick_reply_width - w).abs() > 0.5
                || (self.settings.quick_reply_height - h).abs() > 0.5
            {
                self.settings.quick_reply_width = w;
                self.settings.quick_reply_height = h;
                return PluginOutcome::none().with_save_settings();
            }
        }
        PluginOutcome::none()
    }

    fn on_auxiliary_window_close_requested(
        &mut self,
        aux_key: &str,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        if aux_key == "quick_reply" {
            self.detached_qr_open = false;
            if let Some(target_id) = self.quick_reply_target_tab_id() {
                let state = self.tab_states.entry(target_id).or_default();
                state.draft.is_open = false;
                state.draft.captcha_focused = false;
            }
            self.quick_reply_window.pinned_tab_id = None;
        }
        PluginOutcome::none()
    }

    fn on_window_resized(
        &mut self,
        active_tab: Option<TabId>,
        content_width: f32,
        content_height: f32,
    ) {
        let vp_w = content_width.max(400.0);
        let vp_h = (content_height - 80.0).max(300.0);
        self.default_state.viewport_width = vp_w;
        self.default_state.viewport_height = vp_h;
        if let Some(tid) = active_tab
            && let Some(state) = self.tab_states.get_mut(&tid)
        {
            state.viewport_width = vp_w;
            state.viewport_height = vp_h;
        }
        for state in self.tab_states.values_mut() {
            state.viewport_width = vp_w;
            state.viewport_height = vp_h;
        }
    }

    fn on_file_dropped(
        &mut self,
        _window_id: iced::window::Id,
        active_tab: Option<TabId>,
        path: PathBuf,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        self.tab_tree.active_tab_id = active_tab.filter(|id| self.tab_tree.nodes.contains_key(id));
        let task = IcedApp::update(self, Message::FileDropped(path));
        self.take_outcome(task)
    }

    fn keybind_specs(&self) -> Vec<PluginKeybindSpec> {
        let defaults = default_keybinds();
        let mut out = Vec::new();
        for section in AppCommand::KEYBIND_SECTIONS {
            for &cmd in section.commands {
                if Self::shell_command_for(cmd).is_some() || cmd == AppCommand::OpenSettings {
                    continue;
                }
                let name = cmd.action_name();
                let seqs = defaults.get(name).cloned().unwrap_or_default();
                out.push(PluginKeybindSpec {
                    action_id: name.to_string(),
                    label: cmd.label().to_string(),
                    default_sequences: seqs,
                    allow_while_input_focused: Self::is_cmd_allowed_while_input_focused(cmd),
                    category: Some(section.title.to_string()),
                });
            }
        }
        out
    }

    fn on_keybind_action(
        &mut self,
        action_id: &str,
        ctx: PluginUpdateContext,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        self.sync_update_ctx(ctx);
        if let Some(cmd) = AppCommand::from_action_name(action_id) {
            let task = self.handle_command(cmd);
            return self.take_outcome(task);
        }
        PluginOutcome::none()
    }

    fn on_raw_key_press(
        &mut self,
        input: &KeyPressInput,
        is_input_focused: bool,
        ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<Self::Route, Self::Message>> {
        self.sync_update_ctx(ctx);
        let qr_target = self
            .quick_reply_window
            .pinned_tab_id
            .filter(|id| self.tab_tree.nodes.contains_key(id))
            .or(self.tab_tree.active_tab_id);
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

        if delete_confirm_has_file.is_none() && !qr_open {
            return None;
        }

        let kp_ctx = KeyPressContext {
            settings_open: false,
            delete_confirm_has_file,
            qr_open,
            qr_captcha_focused,
            qr_captcha_complete,
            is_input_focused,
        };

        let task = match resolve_key_press(input, kp_ctx, &self.compiled_keybinds) {
            KeyPressAction::None | KeyPressAction::SettingsCycleTab { .. } | KeyPressAction::SettingsSelectTabIndex(_) => {
                return None;
            }
            KeyPressAction::Command(cmd) => {
                if cmd == AppCommand::CloseOverlay {
                    return None;
                }
                let is_modal_or_qr_cmd = delete_confirm_has_file.is_some()
                    || matches!(
                        cmd,
                        AppCommand::SubmitPost
                            | AppCommand::LoadCaptcha
                            | AppCommand::ToggleCaptchaFocus
                            | AppCommand::TogglePostPreview
                            | AppCommand::ToggleQuickReply
                    );
                if !is_modal_or_qr_cmd {
                    return None;
                }
                self.handle_command(cmd)
            }
            KeyPressAction::FocusWidget { reverse } => {
                if reverse {
                    iced::widget::operation::focus_previous()
                } else {
                    iced::widget::operation::focus_next()
                }
            }
            KeyPressAction::ConfirmDelete { image_only } => {
                self.handle_quick_reply_message(QuickReplyMessage::ConfirmDelete { image_only })
            }
            KeyPressAction::QrPasteOrAttachClipboard => {
                self.handle_quick_reply_message(QuickReplyMessage::PasteOrAttachClipboard)
            }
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
                self.handle_quick_reply_message(QuickReplyMessage::ToggleRandomizeFilename(!cur))
            }
            KeyPressAction::QrTogglePin => {
                self.handle_quick_reply_message(QuickReplyMessage::TogglePin)
            }
            KeyPressAction::QrToggleDetach => {
                if self.detached_qr_open || self.quick_reply_window.detached_window_id.is_some() {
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
                self.handle_quick_reply_message(QuickReplyMessage::CaptchaMoveFocus { dx, dy })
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
        };

        Some(self.take_outcome(task))
    }

    fn on_close_overlay(
        &mut self,
        is_input_focused: bool,
        ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<Self::Route, Self::Message>> {
        self.sync_update_ctx(ctx);
        let active_id = self.tab_tree.active_tab_id;

        if let Some(id) = active_id
            && self
                .tab_states
                .entry(id)
                .or_default()
                .dismiss_modal_overlay()
        {
            return Some(self.take_outcome(Task::none()));
        }

        if let Some(target_id) = self.quick_reply_target_tab_id()
            && let Some(state) = self.tab_states.get(&target_id)
            && state.draft.is_open
        {
            let task = if state.draft.captcha_focused {
                self.handle_quick_reply_message(QuickReplyMessage::SetCaptchaFocus(false))
            } else {
                let close_task = self.handle_quick_reply_message(QuickReplyMessage::Close);
                let unfocus_task = iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::unfocus(),
                );
                Task::batch(vec![close_task, unfocus_task])
            };
            return Some(self.take_outcome(task));
        }

        if is_input_focused {
            return None;
        }

        let mut handled = false;
        if let Some(player) = &self.video_player {
            let _ = player.stop();
            handled = true;
        }

        if let Some(id) = active_id {
            let tab_kind = self
                .tab_tree
                .get_active_tab()
                .map(|t| t.kind.clone())
                .unwrap_or(TabKind::Blank);
            let state = self.tab_states.entry(id).or_default();
            let had_overlay = state.archive_board_picker_open
                || state.in_page_search_highlight
                || state.screenshot_status.is_some()
                || !state.selected_posts.is_empty()
                || !state.expanded_media.is_empty()
                || !state.expanded_comments.is_empty()
                || state.view_mode != crate::gui::components::thread_view::ThreadViewMode::All;
            if had_overlay {
                state.clear_active_overlays(&tab_kind, &self.compiled_filters, false);
                handled = true;
            }
        }

        handled.then(|| self.take_outcome(Task::none()))
    }

    fn on_mouse_nav(
        &mut self,
        forward: bool,
        ctx: PluginUpdateContext,
    ) -> Option<PluginOutcome<Self::Route, Self::Message>> {
        self.sync_update_ctx(ctx);
        let cmd = if forward {
            AppCommand::JumpForward
        } else {
            AppCommand::JumpBackward
        };
        let task = self.handle_command(cmd);
        Some(self.take_outcome(task))
    }

    fn search_status(&self, tab_id: TabId, query: &str) -> SearchStatus {
        if query.trim().is_empty() {
            return SearchStatus::default();
        }
        let Some(state) = self.tab_states.get(&tab_id) else {
            return SearchStatus::default();
        };
        let board_code = match self.tab_tree.nodes.get(&tab_id).map(|n| &n.kind) {
            Some(TabKind::View(
                ChanRoute::Board { board_code, .. } | ChanRoute::Thread { board_code, .. },
            )) => board_code.as_str(),
            Some(TabKind::View(ChanRoute::Archive { board_code })) => {
                board_code.as_deref().unwrap_or("")
            }
            _ => "",
        };
        let matches = state.matching_visible_post_indices(board_code, &self.compiled_filters);
        let current_match_idx = matches.iter().position(|&idx| idx == state.focused_idx);
        SearchStatus {
            match_count: matches.len(),
            current_match_idx,
        }
    }

    fn on_search_query_changed(
        &mut self,
        tab_id: TabId,
        query: &str,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        self.tab_states
            .entry(tab_id)
            .or_default()
            .in_page_search_query = query.to_string();
        PluginOutcome::none()
    }

    fn on_search_step(
        &mut self,
        tab_id: TabId,
        forward: bool,
        query: &str,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        self.tab_tree.active_tab_id = Some(tab_id);
        self.tab_states
            .entry(tab_id)
            .or_default()
            .in_page_search_query = query.to_string();
        let task = self.navigate_search_match(forward);
        self.take_outcome(task)
    }

    fn on_search_toggle_highlight(
        &mut self,
        tab_id: TabId,
        enabled: bool,
    ) -> PluginOutcome<Self::Route, Self::Message> {
        self.tab_states
            .entry(tab_id)
            .or_default()
            .in_page_search_highlight = enabled;
        PluginOutcome::none()
    }

    fn on_search_closed(&mut self, tab_id: TabId) -> PluginOutcome<Self::Route, Self::Message> {
        self.tab_states
            .entry(tab_id)
            .or_default()
            .in_page_search_highlight = false;
        PluginOutcome::none()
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

    fn view_settings_section<'a>(
        &'a self,
        section_id: &str,
        viewport_size: iced::Size,
        palette: AppPalette,
    ) -> Element<'a, Self::Message> {
        let detail_w = (viewport_size.width - 36.0).max(240.0);
        let vp_h = viewport_size.height.max(320.0);
        let p = palette;
        SettingsModal::view_plugin_section(
            section_id,
            &self.settings_modal,
            &self.settings,
            detail_w,
            vp_h,
            &p,
        )
        .map(Message::Settings)
        .boxed()
    }

    fn subscription(
        &self,
        open_tabs: &[(TabId, Self::Route, TabBadge, bool)],
    ) -> Subscription<Self::Message> {
        let mut subs = Vec::new();

        if self.quick_reply_window.is_dragging || self.quick_reply_window.is_resizing {
            subs.push(iced::event::listen_with(|event, _status, _window_id| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::QuickReply(QuickReplyMessage::PointerMoved(
                        position,
                    )))
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Message::QuickReply(QuickReplyMessage::PointerReleased)),
                _ => None,
            }));
        }

        let has_auto_updating_threads = open_tabs.iter().any(|(id, route, badge, _)| {
            badge.alert_label.is_none()
                && matches!(route, ChanRoute::Thread { .. })
                && self
                    .tab_states
                    .get(id)
                    .map(|s| s.is_auto_update_enabled(self.settings.auto_update_threads))
                    .unwrap_or(self.settings.auto_update_threads)
        });
        if has_auto_updating_threads {
            subs.push(
                iced::time::every(std::time::Duration::from_secs(1))
                    .map(|_| Message::AutoUpdateTick),
            );
        }

        let has_expanded_gifs = self.tab_states.values().any(|state| {
            let has_thread_gif = if let Some(thread) = &state.thread_data {
                thread.posts.iter().any(|p| {
                    state
                        .expanded_media
                        .iter()
                        .any(|path| path.last() == Some(&p.no))
                        && p.ext
                            .as_deref()
                            .is_some_and(|e| e.eq_ignore_ascii_case(".gif"))
                })
            } else {
                false
            };
            let has_merged_gif = state.merged_posts.iter().any(|item| {
                state
                    .expanded_media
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

        if crate::model::api::client::has_active_media_downloads() {
            subs.push(
                iced::time::every(std::time::Duration::from_millis(100))
                    .map(|_| Message::MediaDownloadTick),
            );
        }

        if self
            .tab_states
            .values()
            .any(|s| s.has_pending_frame_request())
        {
            subs.push(iced::window::frames().map(|_| Message::ProcessPendingFrameLifecycle));
        }

        let has_active_captcha_timer = self
            .quick_reply_target_tab_id()
            .and_then(|id| self.tab_states.get(&id))
            .is_some_and(|s| s.draft.is_open && s.draft.captcha_challenge.is_some());
        if has_active_captcha_timer {
            subs.push(
                iced::time::every(std::time::Duration::from_secs(1))
                    .map(|_| Message::AnimationTick),
            );
        }

        Subscription::batch(subs)
    }
}
