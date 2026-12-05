#![allow(dead_code)]

use std::ops::{Deref, DerefMut};
use std::path::PathBuf;

use scry_core::{
    KeyPressInput, PluginTabStore, RouteMeta, ShellCommand, ShellTabKind, TabId, TabModifyOp,
    TabNode, TabTree,
};
use scry_iced::{
    BrowserShell, PluginRoute, PluginRouteMeta, PluginTopology, RouterHeaderAction, RouterMessage,
    SearchBarMessage, ShellMessage, ShellProfile, SidebarMessage, ViewEvent, ViewRouter,
    key_press_input_from_iced,
};
use scry_plugin_chan::gui::app::{
    CHAN_PLUGIN_ID, ChanIcedEvent, ChanIcedView, ChanPlugin, ChanTopology, ChanViewMessage,
    Message, QUICK_REPLY_PANEL_KEY, TabSession,
};

pub trait IntoChanTestEvent {
    fn into_chan_event(self) -> ChanIcedEvent;
}

impl IntoChanTestEvent for Message {
    fn into_chan_event(self) -> ChanIcedEvent {
        self.into()
    }
}

impl IntoChanTestEvent for scry_plugin_chan::core::Message {
    fn into_chan_event(self) -> ChanIcedEvent {
        ViewEvent::Core(self)
    }
}

impl IntoChanTestEvent for ChanViewMessage {
    fn into_chan_event(self) -> ChanIcedEvent {
        ViewEvent::View(self)
    }
}

impl IntoChanTestEvent for ChanIcedEvent {
    fn into_chan_event(self) -> ChanIcedEvent {
        self
    }
}
use scry_plugin_chan::model::command::ChanCommand;
use scry_plugin_chan::model::settings::TestSandbox;
use scry_plugin_chan::model::tab::{ChanRoute, TabKind};

pub struct TestApp {
    pub shell: BrowserShell,
    pub temp_dir: PathBuf,
    _sandbox: Option<TestSandbox>,
}

impl Deref for TestApp {
    type Target = BrowserShell;

    fn deref(&self) -> &Self::Target {
        &self.shell
    }
}

impl DerefMut for TestApp {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.shell
    }
}

pub fn parse_shell_key_command(
    input: &KeyPressInput,
    is_input_focused: bool,
) -> Option<ShellCommand> {
    scry_core::parse_action_with_compiled(
        input,
        is_input_focused,
        &scry_core::CompiledKeybinds::<ShellCommand>::default(),
    )
}

pub fn chan_tab_kind_to_shell(kind: TabKind) -> ShellTabKind<PluginRoute> {
    match kind {
        TabKind::View(route) => {
            let meta = PluginRouteMeta {
                canonical_uri: route.canonical_uri(),
                default_title: route.default_title(),
                icon: route.default_icon().to_string(),
                display_type: route.display_type().to_string(),
            };
            ShellTabKind::View(
                PluginRoute::from_typed(CHAN_PLUGIN_ID, meta, &route)
                    .expect("ChanRoute should serialize"),
            )
        }
        TabKind::Container => ShellTabKind::Container,
        TabKind::Blank => ShellTabKind::Blank,
    }
}

pub fn shell_tab_kind_to_chan(kind: &ShellTabKind<PluginRoute>) -> Option<TabKind> {
    match kind {
        ShellTabKind::View(route) if route.plugin_id == CHAN_PLUGIN_ID => {
            route.decode_payload::<ChanRoute>().map(TabKind::View)
        }
        ShellTabKind::Container => Some(TabKind::Container),
        ShellTabKind::Blank => Some(TabKind::Blank),
        ShellTabKind::View(_) => None,
    }
}

pub fn chan_tree_to_shell_tree(tree: &TabTree<ChanRoute>) -> TabTree<PluginRoute> {
    let mut out = if tree.is_private_window {
        TabTree::new_private_window()
    } else {
        TabTree::new()
    };
    out.root_tabs = tree.root_tabs.clone();
    out.active_tab_id = tree.active_tab_id;
    for (&id, node) in &tree.nodes {
        let mut mapped = TabNode::new(
            node.id,
            node.parent_id,
            node.title.clone(),
            chan_tab_kind_to_shell(node.kind.clone()),
        );
        mapped.children = node.children.clone();
        mapped.is_collapsed = node.is_collapsed;
        mapped.badge = node.badge.clone();
        mapped.is_private = node.is_private;
        mapped.container_view_mode = node.container_view_mode;
        out.nodes.insert(id, mapped);
    }
    out
}

fn is_tab_disk_seeded_in(shell: &BrowserShell, _temp_dir: &std::path::Path, tab_id: TabId) -> bool {
    let Some(chan) = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID) else {
        return false;
    };
    if !chan.repo.is_fixture() {
        return false;
    }
    let Some(node) = shell.workspace().get_tab(tab_id) else {
        return false;
    };
    let archives_dir = &chan.settings.storage_directory;
    match shell_tab_kind_to_chan(&node.kind) {
        Some(TabKind::View(ChanRoute::Archive { .. })) => false,
        Some(TabKind::View(ChanRoute::Thread {
            board_code,
            thread_no,
            ..
        })) => {
            if !archives_dir.exists() {
                return false;
            }
            chan.repo.maintenance().invalidate_negative_caches();
            chan.repo
                .maintenance()
                .archive()
                .load_thread(&board_code, thread_no)
                .is_some()
        }
        Some(TabKind::View(ChanRoute::Board {
            board_code, page, ..
        })) => {
            let clean_b = scry_plugin_chan::model::repository::ChanRepository::clean_board(&board_code);
            archives_dir
                .join(&clean_b)
                .join("index")
                .join(format!("index_page_{page}.json"))
                .exists()
                || archives_dir
                    .join(&clean_b)
                    .join(format!("index_page_{page}.json"))
                    .exists()
        }
        Some(TabKind::View(ChanRoute::Catalog { board_code, .. })) => {
            let clean_b = scry_plugin_chan::model::repository::ChanRepository::clean_board(&board_code);
            archives_dir
                .join(&clean_b)
                .join("index")
                .join("catalog.json")
                .exists()
                || archives_dir.join(&clean_b).join("catalog.json").exists()
        }
        Some(TabKind::Container) => {
            let already_merged = shell
                .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
                .and_then(|tabs| tabs.get(tab_id))
                .is_some_and(|s| !s.merged_posts().is_empty());
            if already_merged {
                return false;
            }
            let topo = PluginTopology::new(shell.workspace(), CHAN_PLUGIN_ID, Some(tab_id), &[]);
            let children = scry_plugin_chan::ChanCore::collect_child_threads(topo, tab_id);
            let has_in_ram = shell
                .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
                .is_some_and(|tabs| {
                    children
                        .iter()
                        .any(|c| tabs.get(c.tab_id).is_some_and(|s| s.thread_data().is_some()))
                });
            if has_in_ram {
                return true;
            }
            if !archives_dir.exists() {
                return false;
            }
            chan.repo.maintenance().invalidate_negative_caches();
            children.iter().any(|c| {
                chan.repo
                    .maintenance()
                    .archive()
                    .load_thread(&c.board_code, c.thread_no)
                    .is_some()
            })
        }
        _ => false,
    }
}

fn configure_sandboxed_chan(shell: &mut BrowserShell, temp_dir: &std::path::Path) {
    let test_storage_dir = temp_dir.join("archives");
    let test_screenshots_dir = temp_dir.join("screenshots");
    let test_cookie_path = temp_dir.join("cookies.json");
    let priv_bytes = shell.media_cache().private_bytes().clone();

    shell.enable_headless_task_capture();
    shell.clear_pending_plugin_tasks();

    if let Some(chan) = shell.plugin_mut::<ChanPlugin>(CHAN_PLUGIN_ID) {
        chan.settings.storage_directory = test_storage_dir;
        chan.screenshot_prefs.screenshots_directory = test_screenshots_dir;
        chan.cookie_store.set_cookie_path(Some(test_cookie_path));
        chan.compiled_filters = chan.settings.compile_filters();
        chan.settings_state.sync_from_settings(&chan.settings);
        chan.rebuild_repo_storage();
        chan.rebuild_repo_transport();
        chan.repo.bind_private_bytes(priv_bytes);
    }

    if let Some(active_id) = shell.focused_tree().and_then(|t| t.active_tab_id)
        && is_tab_disk_seeded_in(shell, temp_dir, active_id)
    {
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(active_id)));
        shell.settle_plugin_tasks();
    } else {
        shell.clear_pending_plugin_tasks();
    }
}

pub fn create_test_app() -> TestApp {
    let sandbox = TestSandbox::lazy("env");
    let temp_dir = sandbox.path().to_path_buf();

    let profile = ShellProfile::sandboxed("scry-chan", "scry-chan", true, &temp_dir);
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());

    let mut tree = TabTree::new();
    let default_route = ChanRoute::Board {
        board_code: "g".to_string(),
        page: 1,
        site: "4chan".to_string(),
    };
    let default_id = tree.add_tab(
        None,
        "/g/ - Technology".to_string(),
        chan_tab_kind_to_shell(TabKind::View(default_route)),
    );
    tree.select_tab(default_id);

    let (mut shell, _) = BrowserShell::new_with_tree(profile, router, tree);
    configure_sandboxed_chan(&mut shell, &temp_dir);

    TestApp {
        shell,
        temp_dir,
        _sandbox: Some(sandbox),
    }
}

pub fn create_test_app_with_shell_tree(
    temp_dir: PathBuf,
    tree: TabTree<PluginRoute>,
) -> TestApp {
    let profile = ShellProfile::sandboxed("scry-chan", "scry-chan", true, &temp_dir);
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    let (mut shell, _) = BrowserShell::new_with_tree(profile, router, tree);
    configure_sandboxed_chan(&mut shell, &temp_dir);
    TestApp {
        shell,
        temp_dir,
        _sandbox: None,
    }
}

pub fn create_test_app_with_chan_tree(
    temp_dir: PathBuf,
    tree: &TabTree<ChanRoute>,
) -> TestApp {
    create_test_app_with_shell_tree(temp_dir, chan_tree_to_shell_tree(tree))
}

impl TestApp {
    pub fn chan(&self) -> &ChanPlugin {
        self.shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("ChanPlugin registered")
    }

    pub fn chan_mut(&mut self) -> &mut ChanPlugin {
        self.shell
            .plugin_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("ChanPlugin registered")
    }

    pub fn tabs(&self) -> &PluginTabStore<TabSession> {
        self.shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("ChanPlugin TabStore registered")
    }

    pub fn tabs_mut(&mut self) -> &mut PluginTabStore<TabSession> {
        self.shell
            .plugin_tabs_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("ChanPlugin TabStore registered")
    }

    pub fn chan_with_tabs(&self) -> (&ChanPlugin, &PluginTabStore<TabSession>) {
        self.shell
            .plugin_with_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("ChanPlugin and TabStore registered")
    }

    pub fn chan_with_tabs_mut(&mut self) -> (&mut ChanPlugin, &mut PluginTabStore<TabSession>) {
        self.shell
            .plugin_with_tabs_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("ChanPlugin and TabStore registered")
    }

    pub fn chan_with_tabs_and_topology_mut(
        &mut self,
    ) -> (
        &mut ChanPlugin,
        &mut PluginTabStore<TabSession>,
        ChanTopology<'_>,
    ) {
        let active_id = self.active_tab_id();
        let (chan, tabs, ws) = self
            .shell
            .plugin_with_tabs_and_workspace_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("ChanPlugin and TabStore registered");
        let topo = PluginTopology::new(ws, CHAN_PLUGIN_ID, active_id, &[]);
        (chan, tabs, topo)
    }

    pub fn set_primary_badge(&mut self, id: TabId, primary_count: usize) {
        let mut badge = self
            .shell
            .workspace()
            .get_tab(id)
            .map(|n| n.badge.clone())
            .unwrap_or_default();
        badge.primary_count = primary_count;
        let _ = self
            .shell
            .modify_focused_tab(TabModifyOp::SetBadge { tab_id: id, badge });
    }

    pub fn recompute_thread_unread_count(&mut self, tab_id: TabId) {
        let badge_updates = {
            let (chan, tabs, topo) = self.chan_with_tabs_and_topology_mut();
            let mut out = scry_plugin_chan::gui::app::ChanOutcome::none();
            chan.update_thread_unread_count(tabs, topo, &mut out, tab_id);
            out.badge_updates
        };
        for (tab_id, badge) in badge_updates {
            let _ = self
                .shell
                .modify_focused_tab(TabModifyOp::SetBadge { tab_id, badge });
        }
    }

    pub fn recompute_container_unread_counts(&mut self, container_id: TabId) {
        let badge_updates = {
            let (chan, tabs, topo) = self.chan_with_tabs_and_topology_mut();
            let mut out = scry_plugin_chan::gui::app::ChanOutcome::none();
            chan.update_container_unread_counts(tabs, topo, &mut out, container_id);
            out.badge_updates
        };
        for (tab_id, badge) in badge_updates {
            let _ = self
                .shell
                .modify_focused_tab(TabModifyOp::SetBadge { tab_id, badge });
        }
    }

    pub fn resize_focused_window(&mut self, width: f32, height: f32) {
        if let Some(wid) = self.shell.focused_window_id() {
            let _ = self.shell.update(ShellMessage::WindowResized {
                window_id: wid,
                width,
                height,
            });
        }
    }

    pub fn try_tab(&self, id: TabId) -> Option<&TabSession> {
        self.tabs().get(id)
    }

    pub fn tab(&self, id: TabId) -> &TabSession {
        self.tabs()
            .get(id)
            .unwrap_or_else(|| panic!("expected TabSession for tab {id:?}"))
    }

    pub fn tab_mut(&mut self, id: TabId) -> &mut TabSession {
        let is_priv = self.is_tab_private(id);
        self.tabs_mut().entry_or_default(id, is_priv)
    }

    pub fn chan_view(&self) -> &ChanIcedView {
        self.shell
            .plugin_view::<ChanIcedView>(CHAN_PLUGIN_ID)
            .expect("ChanIcedView registered")
    }

    pub fn chan_view_mut(&mut self) -> &mut ChanIcedView {
        self.shell
            .plugin_view_mut::<ChanIcedView>(CHAN_PLUGIN_ID)
            .expect("ChanIcedView registered")
    }

    pub fn view_cache(&self, id: TabId) -> &scry_plugin_chan::gui::app::ChanTabViewCache {
        self.chan_view().view_caches.get_or_default(id)
    }

    pub fn view_cache_mut(&mut self, id: TabId) -> &mut scry_plugin_chan::gui::app::ChanTabViewCache {
        let is_priv = self.is_tab_private(id);
        self.chan_view_mut().view_caches.entry_mut(id, is_priv)
    }

    pub fn ensure_comment_contents(&mut self, id: TabId) {
        let is_priv = self.is_tab_private(id);
        let session = self.tab_mut(id).clone();
        self.chan_view_mut()
            .view_caches
            .entry_mut(id, is_priv)
            .ensure_comment_contents(&session);
    }

    pub fn is_tab_private(&self, id: TabId) -> bool {
        if self.shell.workspace().get_tab(id).is_some() {
            return self.shell.workspace().is_tab_private(id);
        }
        self.tabs().is_tab_private(id)
    }

    pub fn is_active_context_private(&self) -> bool {
        self.shell
            .focused_tree()
            .is_some_and(|t| t.is_private_context(t.active_tab_id))
    }

    pub fn tree(&self) -> &TabTree<PluginRoute> {
        self.shell.focused_tree().expect("focused window tree")
    }

    pub fn reset_empty_tree(&mut self) {
        let profile = ShellProfile::sandboxed("scry-chan", "scry-chan", true, &self.temp_dir);
        let mut router = ViewRouter::new();
        router.register_plugin(ChanPlugin::new_plugin());
        let (mut shell, _) = BrowserShell::new_with_tree(profile, router, TabTree::new());
        configure_sandboxed_chan(&mut shell, &self.temp_dir);
        self.shell = shell;
    }

    pub fn settle_tasks(&mut self) {
        self.shell.settle_plugin_tasks();
    }

    pub async fn settle_tasks_async(&mut self) {
        self.shell.settle_plugin_tasks_async().await;
    }

    fn settle_active_if_disk_seeded(&mut self) {
        if !self.chan().repo.is_fixture() {
            return;
        }
        if let Some(active_id) = self.active_tab_id()
            && is_tab_disk_seeded_in(&self.shell, &self.temp_dir, active_id)
        {
            self.shell.settle_plugin_tasks();
        } else {
            self.shell.clear_pending_plugin_tasks();
        }
    }

    pub fn chan_topology(&self) -> ChanTopology<'_> {
        PluginTopology::new(
            self.shell.workspace(),
            CHAN_PLUGIN_ID,
            self.active_tab_id(),
            &[],
        )
    }

    pub fn active_tab_id(&self) -> Option<TabId> {
        self.tree().active_tab_id
    }

    pub fn active_chan_kind(&self) -> Option<TabKind> {
        let active = self.tree().get_active_tab()?;
        shell_tab_kind_to_chan(&active.kind)
    }

    pub fn active_chan_route(&self) -> Option<ChanRoute> {
        match self.active_chan_kind()? {
            TabKind::View(r) => Some(r),
            _ => None,
        }
    }

    pub fn chan_kind_of(&self, id: TabId) -> Option<TabKind> {
        let node = self.shell.workspace().get_tab(id)?;
        shell_tab_kind_to_chan(&node.kind)
    }

    pub fn chan_route_of(&self, id: TabId) -> Option<ChanRoute> {
        match self.chan_kind_of(id)? {
            TabKind::View(r) => Some(r),
            _ => None,
        }
    }

    pub fn is_node_dead(&self, id: TabId) -> bool {
        self.shell
            .workspace()
            .get_tab(id)
            .is_some_and(|node| node.badge.alert_label.as_deref() == Some("404"))
    }

    pub fn add_tab(
        &mut self,
        parent: Option<TabId>,
        title: impl Into<String>,
        kind: TabKind,
    ) -> TabId {
        let is_priv = self.tree().is_private_window;
        let has_session = matches!(kind, TabKind::View(_) | TabKind::Container);
        let (id_opt, _) = self.shell.modify_focused_tab(TabModifyOp::AddTab {
            parent_id: parent,
            title: title.into(),
            kind: chan_tab_kind_to_shell(kind),
            force_private: false,
            select: true,
        });
        let id = id_opt.expect("focused window exists");
        if has_session {
            let vp_w = self.chan().default_state.viewport_width();
            let vp_h = self.chan().default_state.viewport_height();
            let st = self.tabs_mut().entry_or_default(id, is_priv);
            st.ensure_default_viewport(vp_w, vp_h);
        }
        self.settle_active_if_disk_seeded();
        id
    }

    pub fn add_private_tab(
        &mut self,
        parent: Option<TabId>,
        title: impl Into<String>,
        kind: TabKind,
    ) -> TabId {
        let has_session = matches!(kind, TabKind::View(_) | TabKind::Container);
        let (id_opt, _) = self.shell.modify_focused_tab(TabModifyOp::AddTab {
            parent_id: parent,
            title: title.into(),
            kind: chan_tab_kind_to_shell(kind),
            force_private: true,
            select: true,
        });
        let id = id_opt.expect("focused window exists");
        if has_session {
            let vp_w = self.chan().default_state.viewport_width();
            let vp_h = self.chan().default_state.viewport_height();
            let st = self.tabs_mut().entry_or_default(id, true);
            st.ensure_default_viewport(vp_w, vp_h);
        }
        if self.chan().repo.is_fixture() {
            self.shell.clear_pending_plugin_tasks();
        }
        id
    }

    pub fn add_container(&mut self, parent: Option<TabId>, title: impl Into<String>) -> TabId {
        let is_priv = self.tree().is_private_window;
        let (id_opt, _) = self.shell.modify_focused_tab(TabModifyOp::AddContainer {
            parent_id: parent,
            title: title.into(),
            select: true,
        });
        let id = id_opt.expect("focused window exists");
        let vp_w = self.chan().default_state.viewport_width();
        let vp_h = self.chan().default_state.viewport_height();
        let st = self.tabs_mut().entry_or_default(id, is_priv);
        st.ensure_default_viewport(vp_w, vp_h);
        self.settle_active_if_disk_seeded();
        id
    }

    pub fn select_tab(&mut self, id: TabId) -> iced::Task<ShellMessage> {
        let task = self
            .shell
            .update(ShellMessage::Sidebar(SidebarMessage::TabSelected(id)));
        self.settle_active_if_disk_seeded();
        task
    }

    pub fn send(&mut self, msg: impl IntoChanTestEvent) -> iced::Task<ShellMessage> {
        let ev = msg.into_chan_event();
        let is_timer_only_completion = matches!(
            &ev,
            ViewEvent::Core(
                scry_plugin_chan::core::Message::ScreenshotCompleted { .. }
                    | scry_plugin_chan::core::Message::SequenceScreenshotCompleted(_)
                    | scry_plugin_chan::core::Message::CommandTriggered(
                        ChanCommand::ScreenshotSelectedPosts | ChanCommand::ScreenshotThread
                    )
                    | scry_plugin_chan::core::Message::QuickReply(
                        scry_plugin_chan::core::QuickReplyMessage::CaptchaLoaded { .. }
                    )
                    | scry_plugin_chan::core::Message::QuickReplyForTab(
                        _,
                        scry_plugin_chan::core::QuickReplyMessage::CaptchaLoaded { .. }
                    )
            )
        );
        let should_settle_fixture_io = self.chan().repo.is_fixture()
            && matches!(
                &ev,
                ViewEvent::Core(
                    scry_plugin_chan::core::Message::Archive(_)
                        | scry_plugin_chan::core::Message::OpenArchive { .. }
                        | scry_plugin_chan::core::Message::PostStream(
                            scry_plugin_chan::core::PostStreamMessage::TogglePostYou(_)
                        )
                        | scry_plugin_chan::core::Message::Board(
                            scry_plugin_chan::core::BoardMessage::TogglePostYou(_)
                                | scry_plugin_chan::core::BoardMessage::OpenArchive(_)
                        )
                        | scry_plugin_chan::core::Message::QuickReply(
                            scry_plugin_chan::core::QuickReplyMessage::ToggleYouPost { .. }
                        )
                        | scry_plugin_chan::core::Message::QuickReplyForTab(
                            _,
                            scry_plugin_chan::core::QuickReplyMessage::ToggleYouPost { .. }
                        )
                        | scry_plugin_chan::core::Message::CommandTriggered(
                            ChanCommand::TogglePostYou | ChanCommand::OpenArchive
                        )
                )
            );
        let is_post_submitted = matches!(
            &ev,
            ViewEvent::Core(
                scry_plugin_chan::core::Message::QuickReply(
                    scry_plugin_chan::core::QuickReplyMessage::PostSubmitted { .. }
                ) | scry_plugin_chan::core::Message::QuickReplyForTab(
                    _,
                    scry_plugin_chan::core::QuickReplyMessage::PostSubmitted { .. }
                )
            )
        );
        let task = self
            .shell
            .update(ShellMessage::Plugin(RouterMessage::new(CHAN_PLUGIN_ID, ev)));
        if is_timer_only_completion {
            if self.chan().repo.is_fixture() {
                self.shell.clear_pending_plugin_tasks();
            }
        } else if should_settle_fixture_io {
            self.shell.settle_plugin_tasks();
        } else if is_post_submitted && self.chan().repo.is_fixture() {
            if let Some(active_id) = self.active_tab_id()
                && is_tab_disk_seeded_in(&self.shell, &self.temp_dir, active_id)
            {
                self.shell.settle_plugin_tasks();
            } else {
                let pending = self.shell.take_pending_plugin_tasks();
                if !pending.is_empty() {
                    let _ = std::thread::spawn(move || {
                        if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                        {
                            rt.block_on(async move {
                                for pt in pending {
                                    let _ = pt.collect_all().await;
                                }
                            });
                        }
                    })
                    .join();
                }
            }
        } else {
            self.settle_active_if_disk_seeded();
        }
        task
    }

    pub fn send_thread_loaded(
        &mut self,
        tab_id: TabId,
        result: Result<scry_plugin_chan::model::api::Thread, scry_plugin_chan::model::api::ChanTaskError>,
    ) -> iced::Task<ShellMessage> {
        let (board_code, thread_no) = match self.chan_route_of(tab_id) {
            Some(ChanRoute::Thread {
                board_code,
                thread_no,
                ..
            }) => (board_code, thread_no),
            _ => {
                let fallback_no = result
                    .as_ref()
                    .ok()
                    .and_then(|t| t.op().map(|p| p.no))
                    .unwrap_or(1);
                ("g".to_string(), fallback_no)
            }
        };
        let is_priv = self.is_tab_private(tab_id);
        let repo = self.chan().repo.clone();
        let msg = Message::prepared_thread(&repo, is_priv, tab_id, board_code, thread_no, false, result);
        let task = self.shell.update(ShellMessage::Plugin(RouterMessage::new(
            CHAN_PLUGIN_ID,
            msg.into_chan_event(),
        )));
        if self.chan().repo.is_fixture() {
            self.shell.settle_plugin_tasks();
        }
        task
    }

    pub fn send_thread_auto_updated(
        &mut self,
        tab_id: TabId,
        board_code: impl Into<String>,
        thread_no: u64,
        result: Result<scry_plugin_chan::model::api::Thread, scry_plugin_chan::model::api::ChanTaskError>,
    ) -> iced::Task<ShellMessage> {
        let is_priv = self.is_tab_private(tab_id);
        let repo = self.chan().repo.clone();
        let msg = Message::prepared_thread(&repo, is_priv, tab_id, board_code, thread_no, true, result);
        let task = self.shell.update(ShellMessage::Plugin(RouterMessage::new(
            CHAN_PLUGIN_ID,
            msg.into_chan_event(),
        )));
        if self.chan().repo.is_fixture() {
            self.shell.settle_plugin_tasks();
        }
        task
    }

    pub fn send_board_loaded(
        &mut self,
        tab_id: TabId,
        result: Result<scry_plugin_chan::model::api::index::IndexPage, String>,
    ) -> iced::Task<ShellMessage> {
        let (board_code, page) = match self.chan_route_of(tab_id) {
            Some(ChanRoute::Board {
                board_code, page, ..
            }) => (board_code, page),
            _ => ("g".to_string(), 1),
        };
        let is_priv = self.is_tab_private(tab_id);
        let repo = self.chan().repo.clone();
        let msg = Message::prepared_board(&repo, is_priv, tab_id, board_code, page, result);
        let task = self.shell.update(ShellMessage::Plugin(RouterMessage::new(
            CHAN_PLUGIN_ID,
            msg.into_chan_event(),
        )));
        if self.chan().repo.is_fixture() {
            self.shell.settle_plugin_tasks();
        }
        task
    }

    pub fn send_catalog_loaded(
        &mut self,
        tab_id: TabId,
        result: Result<scry_plugin_chan::model::api::catalog::CatalogResponse, String>,
    ) -> iced::Task<ShellMessage> {
        let board_code = match self.chan_route_of(tab_id) {
            Some(ChanRoute::Catalog { board_code, .. }) => board_code,
            Some(ChanRoute::Board { board_code, .. }) => board_code,
            _ => "g".to_string(),
        };
        let is_priv = self.is_tab_private(tab_id);
        let repo = self.chan().repo.clone();
        let msg = Message::prepared_catalog(&repo, is_priv, tab_id, board_code, result);
        let task = self.shell.update(ShellMessage::Plugin(RouterMessage::new(
            CHAN_PLUGIN_ID,
            msg.into_chan_event(),
        )));
        if self.chan().repo.is_fixture() {
            self.shell.settle_plugin_tasks();
        }
        task
    }

    pub fn send_merged_loaded(
        &mut self,
        tab_id: TabId,
        result: Result<Vec<scry_plugin_chan::model::session::MergedPostItem>, String>,
    ) -> iced::Task<ShellMessage> {
        let children = scry_plugin_chan::ChanCore::collect_child_threads(self.chan_topology(), tab_id);
        let is_priv = self.is_tab_private(tab_id);
        let repo = self.chan().repo.clone();
        let msg = Message::prepared_merged(&repo, is_priv, tab_id, &children, result);
        let task = self.shell.update(ShellMessage::Plugin(RouterMessage::new(
            CHAN_PLUGIN_ID,
            msg.into_chan_event(),
        )));
        if self.chan().repo.is_fixture() {
            self.shell.settle_plugin_tasks();
        }
        task
    }

    pub fn cmd(&mut self, cmd: ChanCommand) -> iced::Task<ShellMessage> {
        self.send(Message::CommandTriggered(cmd))
    }

    pub fn shell_cmd(&mut self, cmd: ShellCommand) -> iced::Task<ShellMessage> {
        let task = self.shell.update(ShellMessage::ShellCmd(cmd));
        self.settle_active_if_disk_seeded();
        task
    }

    #[allow(dead_code)]
    pub fn shell_settings_msg(
        &mut self,
        msg: scry_iced::ShellSettingsMessage,
    ) -> iced::Task<ShellMessage> {
        self.shell.update(ShellMessage::Settings(
            scry_iced::SettingsEvent::ui(msg, true),
        ))
    }

    pub fn sidebar(&mut self, msg: SidebarMessage<RouterHeaderAction>) -> iced::Task<ShellMessage> {
        let task = self.shell.update(ShellMessage::Sidebar(msg));
        self.settle_active_if_disk_seeded();
        task
    }

    pub fn open_archive_from_sidebar(&mut self) -> iced::Task<ShellMessage> {
        let task = self.sidebar(SidebarMessage::HeaderAction(
            RouterHeaderAction::PluginAction {
                plugin_id: CHAN_PLUGIN_ID.to_string(),
                action_id: "open_archives".to_string(),
            },
        ));
        if self.chan().repo.is_fixture() {
            self.shell.settle_plugin_tasks();
        }
        task
    }

    pub fn open_settings_from_sidebar(&mut self) -> iced::Task<ShellMessage> {
        self.sidebar(SidebarMessage::HeaderAction(
            RouterHeaderAction::OpenSettings,
        ))
    }

    pub fn search_bar(&mut self, msg: SearchBarMessage) -> iced::Task<ShellMessage> {
        self.shell.update(ShellMessage::SearchBar(msg))
    }

    pub fn press_key(
        &mut self,
        input: KeyPressInput,
        is_input_focused: bool,
    ) -> iced::Task<ShellMessage> {
        self.shell.update(ShellMessage::KeyPressed {
            window_id: None,
            input,
            is_input_focused,
        })
    }

    pub fn press_iced_key(
        &mut self,
        key: &iced::keyboard::Key,
        code: &iced::keyboard::key::Code,
        modifiers: &iced::keyboard::Modifiers,
        is_input_focused: bool,
    ) -> iced::Task<ShellMessage> {
        let input = key_press_input_from_iced(key, code, modifiers);
        self.press_key(input, is_input_focused)
    }

    pub fn is_quick_reply_panel_open_for_tab(&self, tab_id: TabId) -> bool {
        self.shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tab_id)
            .is_some_and(|p| p.is_open)
    }

    pub fn is_quick_reply_panel_open(&self) -> bool {
        self.tree()
            .active_tab_id
            .is_some_and(|tid| self.is_quick_reply_panel_open_for_tab(tid))
    }
}
