use bough_plugin_notes::{NOTES_PLUGIN_ID, NotesMessage, NotesPlugin, NotesRoute};
use iced::Size;
use iced::advanced::Widget as _;
use iced::advanced::layout;
use iced::advanced::renderer::{self, Headless};
use iced::advanced::widget::tree::Tree;
use rschan::bough_core::{
    ContainerViewMode, DomainKeyCode, DomainNamedKey, ExternalOpenRequest, KeyPressInput,
    ParsedShellCli, SettingsBundle, ShellCommand, ShellTabKind, TabTree, parse_shell_cli_args,
    sort_feed_items_chronologically,
};
use rschan::bough_iced::{
    BrowserShell, DARK_PALETTE, DefaultViewMessage, PluginRoute, RouterHeaderAction,
    SearchBarMessage, ShellMessage, ShellProfile, ShellSettingsMessage, SidebarMessage, ViewPlugin,
    ViewRouter, send_external_open_if_running,
};
use rschan::model::api::{Post, Thread};
use rschan::model::settings::TestSandbox;
use rschan::model::tab::ChanRoute;
use rschan::{CHAN_CLI_SUBCOMMANDS, CHAN_PLUGIN_ID, ChanPlugin, execute_plugin_cli};

fn create_multi_plugin_shell(sandbox: &TestSandbox) -> BrowserShell {
    let profile = ShellProfile::sandboxed("bough", "Bough", false, sandbox.path());
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(NotesPlugin::new());
    let (shell, _) = BrowserShell::new(profile, router);
    shell
}

fn create_standalone_chan_shell(sandbox: &TestSandbox) -> BrowserShell {
    let profile = ShellProfile::sandboxed("rschan", "rschan", true, sandbox.path());
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    let (shell, _) = BrowserShell::new(profile, router);
    shell
}

async fn assert_shell_renders_headlessly(shell: &BrowserShell) {
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("tiny-skia"),
    )
    .await
    .expect("headless renderer");

    let mut elem = shell.view();
    let mut tree = Tree::empty();
    tree.diff(&mut elem);
    let limits = layout::Limits::new(Size::ZERO, Size::new(1280.0, 840.0));
    elem.layout(&mut tree, &renderer, &limits);
    assert!(tree.size.width > 0.0 && tree.size.height > 0.0);
}

async fn assert_settings_window_renders_headlessly(shell: &BrowserShell) {
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("tiny-skia"),
    )
    .await
    .expect("headless renderer");

    let mut elem = shell.view_settings_window();
    let mut tree = Tree::empty();
    tree.diff(&mut elem);
    let limits = layout::Limits::new(Size::ZERO, Size::new(880.0, 640.0));
    elem.layout(&mut tree, &renderer, &limits);
    assert!(tree.size.width > 0.0 && tree.size.height > 0.0);
}

#[tokio::test]
async fn test_standalone_rschan_browser_shell_tabs_keybinds_stash_and_settings() {
    let sandbox = TestSandbox::new("standalone_shell");
    let mut shell = create_standalone_chan_shell(&sandbox);

    // 1. Standalone default tree opens /g/ - Technology
    assert_eq!(shell.tab_tree.root_tabs.len(), 1);
    let active = shell.tab_tree.get_active_tab().expect("active tab");
    assert_eq!(active.kind.canonical_uri().as_deref(), Some("/g/"));
    assert_eq!(shell.sidebar_url_input, "/g/");

    // 2. Open a thread via URL bar submission and seed thread posts in ChanPlugin
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "/g/thread/110203754".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let thread_tab_id = shell.tab_tree.active_tab_id.expect("thread tab id");
    assert_eq!(
        shell
            .tab_tree
            .get_active_tab()
            .and_then(|t| t.kind.canonical_uri()),
        Some("/g/thread/110203754".to_string())
    );

    let sample_thread = Thread {
        posts: vec![
            Post {
                no: 110203754,
                resto: 0,
                time: 1_710_000_100,
                now: Some("03/09/24(Sat)12:00:00".to_string()),
                name: "Anonymous".to_string(),
                sub: Some("Unified Bough Shell Thread".to_string()),
                com: Some("Testing ChanPlugin inside BrowserShell".to_string()),
                ..Default::default()
            },
            Post {
                no: 110203760,
                resto: 110203754,
                time: 1_710_000_300,
                now: Some("03/09/24(Sat)12:03:20".to_string()),
                name: "Anonymous".to_string(),
                com: Some(
                    "<a href=\"#p110203754\" class=\"quotelink\">&gt;&gt;110203754</a><br>Second post needle"
                        .to_string(),
                ),
                ..Default::default()
            },
        ],
    };
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        rschan::gui::app::Message::ThreadLoaded {
            tab_id: thread_tab_id,
            result: Ok(sample_thread),
        },
    );

    // 3. Scoped 'j' keybind advances focused post from 0 -> 1 inside ChanPlugin
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|p| p.tab_states.get(&thread_tab_id))
            .map(|s| s.focused_idx),
        Some(1)
    );

    // 4. In-page search bar ('/') highlights and counts matches through ViewPlugin hooks
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSearch));
    assert!(shell.is_search_open);
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::QueryChanged(
        "needle".to_string(),
    )));
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::ToggleHighlight));
    assert_eq!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .map(|p| p.search_status(thread_tab_id, "needle").match_count),
        Some(1)
    );
    assert_shell_renders_headlessly(&shell).await;
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::Close));

    // 5. Stash and restore closed tab preserves ChanPlugin TabSession state
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::CloseActiveTab));
    assert!(!shell.tab_tree.nodes.contains_key(&thread_tab_id));
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ReopenClosedTab));
    let reopened_id = shell.tab_tree.active_tab_id.expect("reopened id");
    assert_eq!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|p| p.tab_states.get(&reopened_id))
            .map(|s| s.focused_idx),
        Some(1),
        "Reopened tab must restore stashed ChanPlugin TabSession state"
    );

    // 6. Detached Quick Reply opens a real AuxiliaryWindow managed by BrowserShell
    if let Some(chan) = shell.plugin_mut::<ChanPlugin>(CHAN_PLUGIN_ID) {
        chan.settings.quick_reply_detached = true;
    }
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("q", DomainKeyCode::KeyQ),
        is_input_focused: false,
    });
    assert_eq!(
        shell.aux_windows.len(),
        1,
        "Detached Quick Reply must register an AuxiliaryWindow in BrowserShell"
    );

    // 7. Ctrl+, opens singleton standalone SettingsWindow without modifying browser tabs,
    // and renders all Shell + ChanPlugin custom sections headlessly.
    let tab_count_before = shell.tab_tree.nodes.len();
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    assert!(shell.is_settings_window_open);
    let settings_wid = shell.settings_window_id.expect("settings window id");
    assert_eq!(shell.tab_tree.nodes.len(), tab_count_before);
    assert_eq!(shell.tab_tree.active_tab_id, Some(reopened_id));
    assert_eq!(
        shell
            .tab_tree
            .get_active_tab()
            .and_then(|t| t.kind.canonical_uri()),
        Some("/g/thread/110203754".to_string())
    );
    for section in [
        "appearance",
        "keybindings",
        "privacy",
        "backup",
        "chan:general",
        "chan:auth",
        "chan:storage",
        "chan:filters",
    ] {
        let _ = shell.update(ShellMessage::SettingsWindowUi(
            ShellSettingsMessage::SelectSection(section.to_string()),
        ));
        assert_eq!(shell.settings_window_section, section);
        assert_settings_window_renders_headlessly(&shell).await;
    }
    // Pressing OpenSettings again keeps the singleton SettingsWindow without spawning a second window or tab
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    assert_eq!(shell.settings_window_id, Some(settings_wid));
    assert_eq!(shell.tab_tree.nodes.len(), tab_count_before);
    assert_eq!(shell.tab_tree.active_tab_id, Some(reopened_id));
}

#[tokio::test]
async fn test_cross_plugin_url_routing_and_gg_chord_sequences() {
    let sandbox = TestSandbox::new("cross_plugin_routing");
    let mut shell = create_multi_plugin_shell(&sandbox);

    // 1. Multi-plugin shell boots on a clean Blank tab; open notes://welcome
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://welcome".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let notes_tab_id = shell.tab_tree.active_tab_id.expect("notes tab");
    assert_eq!(
        shell
            .tab_tree
            .get_node(notes_tab_id)
            .and_then(|n| match &n.kind {
                ShellTabKind::View(r) => Some(r.plugin_id.as_str()),
                _ => None,
            }),
        Some(NOTES_PLUGIN_ID)
    );
    assert_shell_renders_headlessly(&shell).await;

    // 2. Multi-key sequence `g g` dispatches only after second `g`
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert!(
        shell
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|n| n.last_action_log.as_deref())
            .is_none(),
        "First 'g' is a sequence prefix and must wait for second chord"
    );
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|n| n.last_action_log.as_deref()),
        Some("scroll_top")
    );

    // 3. Clicking cross-plugin 4chan URL inside NotesPlugin opens a child tab in ChanPlugin!
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::OpenCrossLink("https://boards.4chan.org/g/".to_string()),
    );
    let chan_child_id = shell.tab_tree.active_tab_id.expect("chan child tab");
    assert_ne!(chan_child_id, notes_tab_id);
    let chan_node = shell.tab_tree.get_node(chan_child_id).expect("chan node");
    assert_eq!(chan_node.parent_id, Some(notes_tab_id));
    assert_eq!(
        match &chan_node.kind {
            ShellTabKind::View(r) => Some((r.plugin_id.as_str(), r.uri.as_str())),
            _ => None,
        },
        Some((CHAN_PLUGIN_ID, "/g/"))
    );

    // 4. Clicking an unclaimed external URL routes to sandboxed external launcher list
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        notes_tab_id,
    )));
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::OpenCrossLink("https://example.com/".to_string()),
    );
    assert_eq!(
        shell.external_urls_launched,
        vec!["https://example.com/".to_string()]
    );
}

#[tokio::test]
async fn test_plugin_theme_override_and_sidebar_global_theme_lock() {
    let sandbox = TestSandbox::new("plugin_theme_override");
    let mut shell = create_multi_plugin_shell(&sandbox);

    // Open a Notes tab and a Chan tab
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://welcome".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let notes_id = shell.tab_tree.active_tab_id.expect("notes id");

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewTab));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "/v/".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let chan_id = shell.tab_tree.active_tab_id.expect("chan id");

    // Global theme = Dark; override Chan = Yotsuba, Notes = CatppuccinMocha
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetGlobalTheme("dark".to_string()),
    ));
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetPluginThemeOverride {
            plugin_id: CHAN_PLUGIN_ID.to_string(),
            theme: Some("yotsuba".to_string()),
        },
    ));
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetPluginThemeOverride {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            theme: Some("catppuccin_mocha".to_string()),
        },
    ));

    let dark_bg = shell.shell_settings.resolve_content_colors(None).bg_base;
    let yotsuba_bg = shell
        .shell_settings
        .resolve_content_colors(Some(CHAN_PLUGIN_ID))
        .bg_base;
    let mocha_bg = shell
        .shell_settings
        .resolve_content_colors(Some(NOTES_PLUGIN_ID))
        .bg_base;
    assert_ne!(dark_bg, yotsuba_bg);
    assert_ne!(yotsuba_bg, mocha_bg);

    // Default (`keep_sidebar_global_theme == false`): both content and sidebar adopt active plugin theme
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(chan_id)));
    assert_eq!(
        shell
            .shell_settings
            .resolve_chrome_colors(Some(CHAN_PLUGIN_ID))
            .bg_base,
        yotsuba_bg
    );

    // Switch to Notes tab -> window & sidebar adopt CatppuccinMocha
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(notes_id)));
    assert_eq!(
        shell
            .shell_settings
            .resolve_chrome_colors(Some(NOTES_PLUGIN_ID))
            .bg_base,
        mocha_bg
    );

    // Enable "Keep sidebar on global theme when viewing plugin tabs" -> sidebar locks to Dark while content keeps plugin override
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::ToggleKeepSidebarGlobal(true),
    ));
    assert_eq!(
        shell
            .shell_settings
            .resolve_chrome_colors(Some(CHAN_PLUGIN_ID))
            .bg_base,
        dark_bg
    );
    assert_eq!(
        shell
            .shell_settings
            .resolve_content_colors(Some(CHAN_PLUGIN_ID))
            .bg_base,
        yotsuba_bg
    );
}

#[tokio::test]
async fn test_three_mode_container_homogeneous_merged_and_heterogeneous_unified_feed() {
    let sandbox = TestSandbox::new("container_modes_and_feed");
    let mut shell = create_multi_plugin_shell(&sandbox);

    // Create a Container folder
    let container_id =
        shell
            .tab_tree
            .add_tab(None, "Research Folder".to_string(), ShellTabKind::Container);

    // Add two ChanPlugin Thread children with seeded posts
    let chan_route_1 = ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 1001,
        title: "/g/ - Thread 1001".to_string(),
        site: "4chan".to_string(),
    };
    let meta_1 = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan plugin")
        .route_meta(&chan_route_1);
    let t1_id = shell.tab_tree.add_tab(
        Some(container_id),
        "/g/ - Thread 1001".to_string(),
        ShellTabKind::View(
            PluginRoute::from_typed(CHAN_PLUGIN_ID, meta_1, &chan_route_1)
                .expect("typed chan route 1"),
        ),
    );

    let chan_route_2 = ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 1002,
        title: "/g/ - Thread 1002".to_string(),
        site: "4chan".to_string(),
    };
    let meta_2 = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan plugin")
        .route_meta(&chan_route_2);
    let t2_id = shell.tab_tree.add_tab(
        Some(container_id),
        "/g/ - Thread 1002".to_string(),
        ShellTabKind::View(
            PluginRoute::from_typed(CHAN_PLUGIN_ID, meta_2, &chan_route_2)
                .expect("typed chan route 2"),
        ),
    );
    shell.sync_plugins_open_tree();

    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        rschan::gui::app::Message::ThreadLoaded {
            tab_id: t1_id,
            result: Ok(Thread {
                posts: vec![Post {
                    no: 1001,
                    resto: 0,
                    time: 1_710_000_100,
                    now: Some("03/09/24(Sat)12:00:00".to_string()),
                    name: "Anonymous".to_string(),
                    sub: Some("Earlier Chan Thread".to_string()),
                    com: Some("Chan post at t=100".to_string()),
                    ..Default::default()
                }],
            }),
        },
    );
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        rschan::gui::app::Message::ThreadLoaded {
            tab_id: t2_id,
            result: Ok(Thread {
                posts: vec![Post {
                    no: 1002,
                    resto: 0,
                    time: 1_710_000_300,
                    now: Some("03/09/24(Sat)12:05:00".to_string()),
                    name: "Anonymous".to_string(),
                    sub: Some("Later Chan Thread".to_string()),
                    com: Some("Chan post at t=300".to_string()),
                    ..Default::default()
                }],
            }),
        },
    );

    // 1. Homogeneous Chan container defaults (`Auto`) to `PluginMerged` (`ContainerMergedView`)
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        container_id,
    )));
    assert_eq!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|p| p.tab_states.get(&container_id))
            .map(|s| s.merged_posts.len()),
        Some(2),
        "Homogeneous Chan container must populate ContainerMergedView posts"
    );
    assert_shell_renders_headlessly(&shell).await;

    // 2. Add a NotesPlugin child (`t=200` in welcome note) -> heterogeneous (`chan` + `notes`)!
    let notes_route = NotesRoute {
        slug: "welcome".to_string(),
    };
    let notes_meta = shell
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .expect("notes plugin")
        .route_meta(&notes_route);
    let notes_child_id = shell.tab_tree.add_tab(
        Some(container_id),
        "Welcome to Bough Notes".to_string(),
        ShellTabKind::View(
            PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta, &notes_route)
                .expect("typed notes route"),
        ),
    );
    shell.sync_plugins_open_tree();

    // Verify chronological FeedItem interleaving across both plugins (`1002 @ t=300`, `welcome @ t=200`, `1001 @ t=100`)
    let (mut all_items, unprojected_tabs) = shell.router.collect_feed_items(
        &shell.tab_tree,
        container_id,
        &shell.shell_settings,
        shell.profile.is_standalone,
    );
    sort_feed_items_chronologically(&mut all_items, true);
    assert_eq!(unprojected_tabs, 0);
    assert_eq!(all_items.len(), 3);
    assert_eq!(all_items[0].plugin_id, CHAN_PLUGIN_ID);
    assert_eq!(all_items[0].timestamp_unix, 1_710_000_300);
    assert_eq!(all_items[1].plugin_id, NOTES_PLUGIN_ID);
    assert_eq!(all_items[1].timestamp_unix, 1_710_000_200);
    assert_eq!(all_items[2].plugin_id, CHAN_PLUGIN_ID);
    assert_eq!(all_items[2].timestamp_unix, 1_710_000_100);

    // Render UnifiedFeed and FolderOverview modes headlessly
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        container_id,
    )));
    assert_shell_renders_headlessly(&shell).await;

    let _ = shell.update(ShellMessage::DefaultView(
        DefaultViewMessage::SetContainerMode(container_id, ContainerViewMode::FolderOverview),
    ));
    assert_eq!(
        shell
            .tab_tree
            .get_node(container_id)
            .map(|n| n.container_view_mode),
        Some(ContainerViewMode::FolderOverview)
    );
    assert_shell_renders_headlessly(&shell).await;

    // Clicking a FeedItem focuses the originating child tab
    let _ = shell.update(ShellMessage::DefaultView(
        DefaultViewMessage::OpenFeedItem {
            source_tab_id: notes_child_id,
            target_url: "notes://welcome".to_string(),
        },
    ));
    assert_eq!(shell.tab_tree.active_tab_id, Some(notes_child_id));
}

#[tokio::test]
async fn test_plugin_disable_dormant_tabs_reenable_and_priority_reordering() {
    let sandbox = TestSandbox::new("dormant_tabs_and_priority");
    let mut shell = create_multi_plugin_shell(&sandbox);

    // Open a Notes tab
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://welcome".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let notes_id = shell.tab_tree.active_tab_id.expect("notes tab");

    // Disable NotesPlugin in `bough://settings/plugins`
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::TogglePluginEnabled {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            enabled: false,
        },
    ));
    assert!(!shell.shell_settings.is_plugin_enabled(NOTES_PLUGIN_ID));
    assert!(
        shell.tab_tree.nodes.contains_key(&notes_id),
        "Disabling a plugin must keep existing tabs non-destructively as dormant tabs"
    );

    // Dormant tab renders cleanly without panics
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(notes_id)));
    assert_shell_renders_headlessly(&shell).await;

    // While NotesPlugin is disabled, `notes://other` is unclaimed (routes to external launcher)
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://other".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(
        shell.external_urls_launched,
        vec!["notes://other".to_string()]
    );

    // Re-enabling via Dormant Tab's EnablePlugin button restores live plugin routing
    let _ = shell.update(ShellMessage::DefaultView(DefaultViewMessage::EnablePlugin(
        NOTES_PLUGIN_ID.to_string(),
    )));
    assert!(shell.shell_settings.is_plugin_enabled(NOTES_PLUGIN_ID));
    assert_shell_renders_headlessly(&shell).await;

    // Reorder plugin priority in settings and verify persistence to shell.json
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::MovePluginPriority {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            up: true,
        },
    ));
    let effective = shell
        .shell_settings
        .effective_plugin_order(&[CHAN_PLUGIN_ID, NOTES_PLUGIN_ID]);
    assert_eq!(effective.first().map(String::as_str), Some(NOTES_PLUGIN_ID));

    let saved_json =
        std::fs::read_to_string(shell.profile.shell_settings_path()).expect("saved shell.json");
    let reloaded: rschan::bough_core::ShellSettings =
        serde_json::from_str(&saved_json).expect("valid shell.json");
    let reloaded_order = reloaded.effective_plugin_order(&[CHAN_PLUGIN_ID, NOTES_PLUGIN_ID]);
    assert_eq!(
        reloaded_order.first().map(String::as_str),
        Some(NOTES_PLUGIN_ID)
    );
}

#[tokio::test]
async fn test_single_instance_unix_ipc_window_privacy_targeting_and_unclaimed_loop_guard() {
    let sandbox = TestSandbox::new("ipc_and_loop_guard");
    let mut shell = create_multi_plugin_shell(&sandbox);
    let regular_win_id = iced::window::Id::unique();
    let _ = shell.update(ShellMessage::MainWindowOpened(regular_win_id));

    // Open a PrivateWindow and focus it so `shell.tab_tree` currently holds the PrivateWindow!
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewPrivateWindow));
    assert!(
        shell.tab_tree.is_private_window,
        "Active window before IPC arrival should be the PrivateWindow"
    );

    // Test real Unix domain socket roundtrip for `send_external_open_if_running`
    let sock_path = sandbox.path().join("bough_test.sock");
    let listener =
        std::os::unix::net::UnixListener::bind(&sock_path).expect("bind test unix socket");
    let sock_clone = sock_path.clone();
    let client_handle = std::thread::spawn(move || {
        let req = ExternalOpenRequest {
            urls: vec!["notes://welcome".to_string()],
            ..Default::default()
        };
        send_external_open_if_running(&sock_clone, &req)
    });

    let (mut stream, _) = listener.accept().expect("accept ipc client");
    let mut line = String::new();
    {
        use std::io::{BufRead, Write};
        let mut reader = std::io::BufReader::new(&mut stream);
        reader.read_line(&mut line).expect("read ipc payload");
        stream.write_all(b"OK\n").expect("write ipc ack");
        stream.flush().expect("flush ipc ack");
    }
    assert!(client_handle.join().expect("client thread"));

    let decoded_req: ExternalOpenRequest =
        serde_json::from_str(line.trim()).expect("decode ExternalOpenRequest");
    let _ = shell.update(ShellMessage::ExternalOpen(decoded_req));

    // ExternalOpen MUST switch back to the regular window rather than opening inside PrivateWindow!
    assert!(
        !shell.tab_tree.is_private_window,
        "IPC URL open without --private-window must target the last-focused non-private window"
    );
    assert_eq!(
        shell
            .tab_tree
            .get_active_tab()
            .and_then(|t| t.kind.canonical_uri()),
        Some("notes://welcome".to_string())
    );

    // Unclaimed URL from CLI/IPC with NO explicit fallback browser MUST open safe `bough://unclaimed` tab (no OS xdg-open loop!)
    assert!(shell.shell_settings.fallback_browser_command.is_none());
    let _ = shell.update(ShellMessage::ExternalOpen(ExternalOpenRequest {
        urls: vec!["https://unknown-site.example/article".to_string()],
        ..Default::default()
    }));
    assert!(
        shell.external_urls_launched.is_empty(),
        "CLI/IPC unclaimed URL without explicit fallback browser must NOT spawn OS default browser"
    );
    let active_route = match &shell.tab_tree.get_active_tab().expect("active tab").kind {
        ShellTabKind::View(r) => r.clone(),
        other => panic!("expected bough://unclaimed View tab, got {:?}", other),
    };
    assert_eq!(
        active_route.unclaimed_url(),
        Some("https://unknown-site.example/article")
    );
    assert_shell_renders_headlessly(&shell).await;

    // Once an explicit fallback browser binary is configured, CLI/IPC unclaimed URL routes to it directly
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetFallbackBrowser("firefox".to_string()),
    ));
    let _ = shell.update(ShellMessage::ExternalOpen(ExternalOpenRequest {
        urls: vec!["https://second-unknown.example/".to_string()],
        ..Default::default()
    }));
    assert_eq!(
        shell.external_urls_launched,
        vec!["https://second-unknown.example/".to_string()]
    );
}

#[test]
fn test_cli_subcommand_routing_standalone_vs_multi_plugin_and_isolated_rescan() {
    // 1. Standalone `rschan` mounts plugin subcommands at top level (including leading flags)
    let standalone_dl = parse_shell_cli_args(
        ["download", "https://boards.4chan.org/g/thread/110203754"],
        Some((CHAN_PLUGIN_ID, CHAN_CLI_SUBCOMMANDS)),
        &[],
    )
    .expect("parse standalone download");
    assert_eq!(
        standalone_dl,
        ParsedShellCli::PluginSubcommand {
            plugin_id: "chan".to_string(),
            subcommand: "download".to_string(),
            args: vec!["https://boards.4chan.org/g/thread/110203754".to_string()],
        }
    );

    let standalone_with_flag = parse_shell_cli_args(
        ["-c", "/tmp/custom.json", "rescan"],
        Some((CHAN_PLUGIN_ID, CHAN_CLI_SUBCOMMANDS)),
        &[],
    )
    .expect("parse standalone with leading flag");
    assert_eq!(
        standalone_with_flag,
        ParsedShellCli::PluginSubcommand {
            plugin_id: "chan".to_string(),
            subcommand: "rescan".to_string(),
            args: vec!["-c".to_string(), "/tmp/custom.json".to_string()],
        }
    );

    // 2. Multi-plugin `bough` mounts plugin subcommands under `<plugin_id>`
    let multi_shot = parse_shell_cli_args(
        ["chan", "screenshot", "/g/110203754", "--width", "960"],
        None,
        &[(CHAN_PLUGIN_ID, CHAN_CLI_SUBCOMMANDS)],
    )
    .expect("parse bough chan screenshot");
    assert_eq!(
        multi_shot,
        ParsedShellCli::PluginSubcommand {
            plugin_id: "chan".to_string(),
            subcommand: "screenshot".to_string(),
            args: vec![
                "/g/110203754".to_string(),
                "--width".to_string(),
                "960".to_string(),
            ],
        }
    );

    // 3. End-to-end `execute_plugin_cli` rescan writes archive.db inside `<profile.data_dir>/plugins/chan/storage/`
    let sandbox = TestSandbox::new("plugin_cli_rescan");
    let profile = ShellProfile::sandboxed("bough", "Bough", false, sandbox.path());
    let expected_storage = profile
        .plugin_context(CHAN_PLUGIN_ID)
        .plugin_data_dir
        .join("storage");
    std::fs::create_dir_all(&expected_storage).expect("create storage dir");

    execute_plugin_cli(&profile, "rescan", &[]).expect("execute rescan");
    assert!(
        expected_storage.join("archive.db").exists(),
        "Plugin CLI rescan must isolate archive.db inside <data_dir>/plugins/chan/storage/"
    );

    let tree: TabTree<PluginRoute> = TabTree::new();
    assert!(tree.nodes.is_empty());
}

#[tokio::test]
async fn test_settings_window_lifecycle_shortcuts_independent_tab_and_settings_bundle_backup_reset()
{
    let sandbox = TestSandbox::new("settings_window_and_bundle");
    let mut shell = create_multi_plugin_shell(&sandbox);
    let _ = shell.ensure_main_window_opened();
    let main_wid = shell.main_window_id.expect("main window id");

    // 1. Open notes://welcome in the main browser window
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://welcome".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let notes_tab_id = shell.tab_tree.active_tab_id.expect("notes tab id");
    assert_eq!(shell.sidebar_url_input, "notes://welcome");

    // 2. Sidebar ⚙ Settings button opens standalone SettingsWindow without modifying tab_tree
    let tabs_before = shell.tab_tree.nodes.len();
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::HeaderAction(
        RouterHeaderAction::OpenSettings,
    )));
    assert!(shell.is_settings_window_open);
    let settings_wid = shell.settings_window_id.expect("settings window id");
    assert_eq!(shell.settings_window_section, "appearance");
    assert_eq!(shell.tab_tree.nodes.len(), tabs_before);
    assert_eq!(shell.tab_tree.active_tab_id, Some(notes_tab_id));
    assert_eq!(shell.window_title(settings_wid), "Bough — Settings");
    assert_settings_window_renders_headlessly(&shell).await;

    // 3. Global Shell Theme isolation on SettingsWindow even when active plugin has PluginThemeOverride
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SetPluginThemeOverride {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            theme: Some("yotsuba_b".to_string()),
        },
    ));
    assert_ne!(
        shell.theme(main_wid).seed().background,
        DARK_PALETTE.bg_base
    );
    assert_eq!(
        shell.theme(settings_wid).seed().background,
        DARK_PALETTE.bg_base,
        "SettingsWindow must always use Global Shell Theme regardless of PluginThemeOverride"
    );

    // 4. Entering bough://settings/privacy in URL bar opens an inline SettingsTab whose active
    //    section is completely independent from SettingsWindow!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "bough://settings/privacy".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let settings_tab_id = shell.tab_tree.active_tab_id.expect("settings tab id");
    assert_ne!(settings_tab_id, notes_tab_id);
    assert_eq!(shell.sidebar_url_input, "bough://settings/privacy");
    assert_eq!(shell.settings_window_section, "appearance");

    // Changing section in SettingsWindow does NOT touch inline SettingsTab
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SelectSection("plugins".to_string()),
    ));
    assert_eq!(shell.settings_window_section, "plugins");
    assert_eq!(
        shell
            .tab_tree
            .get_node(settings_tab_id)
            .and_then(|n| n.kind.canonical_uri()),
        Some("bough://settings/privacy".to_string())
    );

    // Changing section in inline SettingsTab does NOT touch SettingsWindow
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SelectSection("keybindings".to_string()),
    ));
    assert_eq!(
        shell
            .tab_tree
            .get_node(settings_tab_id)
            .and_then(|n| n.kind.canonical_uri()),
        Some("bough://settings/keybindings".to_string())
    );
    assert_eq!(shell.settings_window_section, "plugins");
    assert_shell_renders_headlessly(&shell).await;
    assert_settings_window_renders_headlessly(&shell).await;

    // 5. Resizing SettingsWindow persists dimensions (>= 560x420) to shell.json
    let _ = shell.update(ShellMessage::WindowResized {
        window_id: settings_wid,
        width: 960.0,
        height: 700.0,
    });
    assert_eq!(shell.shell_settings.settings_window_width, 960.0);
    assert_eq!(shell.shell_settings.settings_window_height, 700.0);
    let _ = shell.update(ShellMessage::WindowResized {
        window_id: settings_wid,
        width: 300.0,
        height: 200.0,
    });
    assert_eq!(shell.shell_settings.settings_window_width, 560.0);
    assert_eq!(shell.shell_settings.settings_window_height, 420.0);

    // 6. SettingsWindow-scoped keyboard shortcuts (only when window_id == Some(settings_wid))
    //    Ctrl+Tab -> "backup", Ctrl+Shift+Tab -> "plugins"
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(shell.settings_window_section, "backup");
    assert_eq!(shell.tab_tree.active_tab_id, Some(settings_tab_id));

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert_eq!(shell.settings_window_section, "plugins");

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::PageDown, DomainKeyCode::PageDown).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(shell.settings_window_section, "backup");

    // Escape while input is focused unfocuses input WITHOUT closing SettingsWindow
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: true,
    });
    assert!(shell.is_settings_window_open);

    // Second Escape with no focused input closes SettingsWindow, never enters closed_windows,
    // and remembers settings_window_section ("backup") when re-opened!
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(!shell.is_settings_window_open);
    assert!(shell.settings_window_id.is_none());
    assert!(shell.tab_tree.closed_windows.is_empty());

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    assert!(shell.is_settings_window_open);
    assert_eq!(shell.settings_window_section, "backup");
    let settings_wid_2 = shell.settings_window_id.expect("reopened settings window");

    // Ctrl+w while SettingsWindow is focused closes SettingsWindow immediately without closing browser tabs
    let tab_count_now = shell.tab_tree.nodes.len();
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid_2),
        input: KeyPressInput::char("w", DomainKeyCode::KeyW).with_ctrl(),
        is_input_focused: false,
    });
    assert!(!shell.is_settings_window_open);
    assert_eq!(shell.tab_tree.nodes.len(), tab_count_now);

    // In-app OpenSettingsSection link opens SettingsWindow at requested section
    let _ = shell.update(ShellMessage::DefaultView(
        DefaultViewMessage::OpenSettingsSection("backup".to_string()),
    ));
    assert!(shell.is_settings_window_open);
    assert_eq!(shell.settings_window_section, "backup");

    // 7. SettingsBundle Export All Settings, Cross-Build Import All Settings, and Two-Step Reset All
    let chan_ctx = shell.profile.plugin_context(CHAN_PLUGIN_ID);
    std::fs::create_dir_all(&chan_ctx.plugin_data_dir).expect("chan data dir");
    let cookie_sentinel_path = chan_ctx.plugin_data_dir.join("cookies.json");
    std::fs::write(&cookie_sentinel_path, r#"{"4chan_pass":"secret_token"}"#)
        .expect("write cookie sentinel");
    let archive_dir = chan_ctx.plugin_data_dir.join("storage");
    std::fs::create_dir_all(&archive_dir).expect("create storage dir");
    let archive_sentinel_path = archive_dir.join("archive.db");
    std::fs::write(&archive_sentinel_path, b"SQLITE_SENTINEL").expect("write archive sentinel");

    // Customize Shell, NotesPlugin, and ChanPlugin settings
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SetGlobalTheme("tomorrow".to_string()),
    ));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::ToggleKeepSidebarGlobal(true),
    ));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SetFallbackBrowser("firefox".to_string()),
    ));
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::SetDefaultAuthor("Ada Lovelace".to_string()),
    );
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::ToggleShowTimestamps(false),
    );
    if let Some(chan) = shell.plugin_mut::<ChanPlugin>(CHAN_PLUGIN_ID) {
        chan.settings.auto_update_interval_secs = 120;
        chan.settings.post_font_scale = 1.4;
        chan.settings.default_post_name = "Tripfag".to_string();
    }

    let backup_file = sandbox.path().join("exported-all-settings.json");
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::BackupPathChanged(backup_file.to_string_lossy().to_string()),
    ));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::ExportAllSettings,
    ));
    assert!(backup_file.exists(), "ExportAllSettings must write backup JSON");
    assert!(
        shell
            .settings_backup_status
            .as_ref()
            .is_some_and(|s| s.is_success())
    );

    let raw_bundle_json = std::fs::read_to_string(&backup_file).expect("read exported bundle");
    assert!(
        !raw_bundle_json.contains("secret_token"),
        "Exported SettingsBundle must never include auth cookies"
    );
    let parsed_bundle = SettingsBundle::from_json_str(&raw_bundle_json).expect("valid bundle");
    assert_eq!(parsed_bundle.version, 1);
    assert!(parsed_bundle.plugins.contains_key(NOTES_PLUGIN_ID));
    assert!(parsed_bundle.plugins.contains_key(CHAN_PLUGIN_ID));

    // Cross-build import: import multi-plugin `bough` bundle into standalone `rschan` (only `chan` registered)
    let standalone_sandbox = TestSandbox::new("standalone_cross_import");
    let mut standalone_shell = create_standalone_chan_shell(&standalone_sandbox);
    let _ = standalone_shell.import_all_settings_from_path(&backup_file);
    assert_eq!(standalone_shell.shell_settings.theme, "tomorrow");
    assert_eq!(
        standalone_shell
            .shell_settings
            .fallback_browser_command
            .as_deref(),
        Some("firefox")
    );
    let imported_chan = standalone_shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("standalone chan");
    assert_eq!(imported_chan.settings.auto_update_interval_secs, 120);
    assert!((imported_chan.settings.post_font_scale - 1.4).abs() < f32::EPSILON);
    assert_eq!(imported_chan.settings.default_post_name, "Tripfag");
    assert_eq!(
        imported_chan.settings.storage_directory,
        standalone_shell
            .profile
            .plugin_context(CHAN_PLUGIN_ID)
            .plugin_data_dir
            .join("storage"),
        "Cross-profile import must bind default ChanPlugin storage_directory to target profile's data_dir/storage"
    );

    // Two-step Reset All Settings to Default inside multi-plugin `shell`
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::RequestResetAllSettings,
    ));
    assert!(shell.confirming_reset_all_settings);
    assert_eq!(
        shell.shell_settings.theme, "tomorrow",
        "RequestResetAllSettings must wait for explicit confirmation before resetting"
    );
    assert_settings_window_renders_headlessly(&shell).await;

    // Escape cancels Reset All confirmation first without closing SettingsWindow!
    let settings_wid_3 = shell.settings_window_id.expect("settings window open");
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid_3),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(!shell.confirming_reset_all_settings);
    assert!(shell.is_settings_window_open);

    // Now request and confirm Reset All Settings to Default
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::RequestResetAllSettings,
    ));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::ConfirmResetAllSettings,
    ));
    assert!(!shell.confirming_reset_all_settings);
    assert_eq!(shell.shell_settings.theme, "dark");
    assert!(!shell.shell_settings.keep_sidebar_global_theme);
    assert!(shell.shell_settings.fallback_browser_command.is_none());
    let reset_notes = shell
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .expect("notes plugin");
    assert_eq!(reset_notes.settings.default_author, "Anonymous Author");
    assert!(reset_notes.settings.show_timestamps);
    let reset_chan = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan plugin");
    assert_eq!(reset_chan.settings.auto_update_interval_secs, 30);
    assert!((reset_chan.settings.post_font_scale - 1.0).abs() < f32::EPSILON);

    // Verify cookies.json, archive.db, and open tabs in tab_tree remain completely untouched!
    assert_eq!(
        std::fs::read_to_string(&cookie_sentinel_path).expect("cookie sentinel intact"),
        r#"{"4chan_pass":"secret_token"}"#
    );
    assert_eq!(
        std::fs::read(&archive_sentinel_path).expect("archive sentinel intact"),
        b"SQLITE_SENTINEL"
    );
    assert!(shell.tab_tree.nodes.contains_key(&notes_tab_id));
    assert!(shell.tab_tree.nodes.contains_key(&settings_tab_id));

    // Re-importing from backup_file restores customized settings back onto the reset shell!
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::ImportAllSettings,
    ));
    assert_eq!(shell.shell_settings.theme, "tomorrow");
    assert_eq!(
        shell
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .map(|n| n.settings.default_author.as_str()),
        Some("Ada Lovelace")
    );
    assert_eq!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .map(|c| c.settings.auto_update_interval_secs),
        Some(120)
    );

    // 8. Closing the last main browser window automatically closes SettingsWindow too
    let _ = shell.update(ShellMessage::WindowCloseRequested(main_wid));
    assert!(!shell.is_settings_window_open);
    assert!(shell.settings_window_id.is_none());
}

#[tokio::test]
async fn test_code_review_regressions_ipc_socket_storage_dir_window_dims_keybinds_and_nonblocking_feed() {
    let sandbox = TestSandbox::new("code_review_regressions");

    // 1. `<runtime_dir>/<profile>/ipc.sock` path & `--profile-dir` override & no-arg IPC forwarding
    let os_prof = ShellProfile::multi_plugin("bough", "Bough");
    assert!(
        os_prof.runtime_socket_path.ends_with("bough/ipc.sock"),
        "Single-instance socket must live at <runtime_dir>/<profile>/ipc.sock, got {:?}",
        os_prof.runtime_socket_path
    );
    let custom_dir = sandbox.path().join("custom_profile");
    let custom_prof = os_prof.with_profile_dir(&custom_dir);
    assert_eq!(custom_prof.config_dir, custom_dir.join("config"));
    assert_eq!(custom_prof.data_dir, custom_dir.join("data"));
    assert_eq!(
        custom_prof.runtime_socket_path,
        custom_dir.join("run").join("bough").join("ipc.sock")
    );

    std::fs::create_dir_all(custom_prof.runtime_socket_path.parent().expect("sock parent"))
        .expect("create sock parent");
    let listener = std::os::unix::net::UnixListener::bind(&custom_prof.runtime_socket_path)
        .expect("bind custom profile ipc.sock");
    let sock_for_client = custom_prof.runtime_socket_path.clone();
    let client_jh = std::thread::spawn(move || {
        // Empty default request (no-arg launch) forwards to running instance!
        send_external_open_if_running(&sock_for_client, &ExternalOpenRequest::default())
    });
    let (mut stream, _) = listener.accept().expect("accept no-arg ipc client");
    {
        use std::io::{BufRead, Write};
        let mut line = String::new();
        let mut reader = std::io::BufReader::new(&mut stream);
        reader.read_line(&mut line).expect("read no-arg ipc line");
        let req: ExternalOpenRequest = serde_json::from_str(line.trim()).expect("parse req");
        assert!(req.is_empty_default());
        stream.write_all(b"OK\n").expect("write ack");
        stream.flush().expect("flush ack");
    }
    assert!(client_jh.join().expect("join ipc client"));

    // 2. CLI `execute_plugin_cli` and GUI `ChanPlugin` share `plugins/chan/storage/archive.db`
    let mut shell = create_multi_plugin_shell(&sandbox);
    let main_wid = iced::window::Id::unique();
    shell.main_window_id = Some(main_wid);
    shell.app_window_order.push(main_wid);

    let gui_storage_dir = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan plugin")
        .settings
        .storage_directory
        .clone();
    assert_eq!(
        gui_storage_dir,
        shell
            .profile
            .plugin_context(CHAN_PLUGIN_ID)
            .plugin_data_dir
            .join("storage")
    );
    bough_plugin_chan::execute_plugin_cli(&shell.profile, "rescan", &[])
        .expect("CLI rescan into default profile storage");
    assert!(
        gui_storage_dir.join("archive.db").exists(),
        "CLI rescan and GUI ChanPlugin must share plugins/chan/storage/archive.db"
    );

    // 3. SettingsBackupStatus::Error vs Success polarity & headless rendering
    let _ = shell.open_settings(Some("backup"));
    let missing_backup = sandbox.path().join("does-not-exist.json");
    let _ = shell.import_all_settings_from_path(&missing_backup);
    assert!(
        shell
            .settings_backup_status
            .as_ref()
            .is_some_and(|s| s.is_error()),
        "Failed import must record SettingsBackupStatus::Error"
    );
    assert_settings_window_renders_headlessly(&shell).await;

    // 4. Main browser window resize persists in ShellSettings and reloads on startup
    let _ = shell.update(ShellMessage::WindowResized {
        window_id: main_wid,
        width: 1440.0,
        height: 920.0,
    });
    assert_eq!(shell.shell_settings.window_width, 1440.0);
    assert_eq!(shell.shell_settings.window_height, 920.0);
    let reloaded_shell = create_multi_plugin_shell(&sandbox);
    assert_eq!(reloaded_shell.window_width, 1440.0);
    assert_eq!(reloaded_shell.window_height, 920.0);

    // 5. Exclusive keybind conflict removal within shell & plugin scopes
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SetShellKeybind {
            action_name: "toggle_sidebar".to_string(),
            raw_csv: "Ctrl+l".to_string(),
        },
    ));
    assert_eq!(
        shell.shell_settings.shell_keybinds.get("focus_url_input"),
        Some(&Vec::<String>::new()),
        "Claiming Ctrl+l on toggle_sidebar must strip Ctrl+l from focus_url_input"
    );
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SetPluginKeybind {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            action_id: "new_linked_note".to_string(),
            raw_csv: "g g".to_string(),
        },
    ));
    assert_eq!(
        shell
            .shell_settings
            .plugin_keybinds
            .get(NOTES_PLUGIN_ID)
            .and_then(|m| m.get("scroll_top")),
        Some(&Vec::<String>::new()),
        "Claiming 'g g' on new_linked_note must strip 'g g' from scroll_top in notes scope"
    );

    // 6. Non-blocking ChanPlugin::feed_items + Container Auto button + FeedItem thumbnail preview
    // Write a thread on disk WITHOUT loading it into `tab_states`: `feed_items` must NOT do disk I/O!
    let store = rschan::model::archive_store::ArchiveStore::new(&gui_storage_dir);
    let mock_op = Post {
        no: 99001,
        resto: 0,
        time: 1_710_000_900,
        now: Some("03/09/24(Sat)12:15:00".to_string()),
        name: "Anonymous".to_string(),
        sub: Some("Feed Subject".to_string()),
        com: Some("OP with thumb".to_string()),
        tim: Some(1_710_000_999_001),
        filename: Some("diagram".to_string()),
        ext: Some(".png".to_string()),
        ..Default::default()
    };
    let mock_thread = Thread {
        posts: vec![mock_op.clone()],
    };
    store.save_thread("g", 99001, &mock_thread);

    // Write valid 1x1 PNG thumbnail via write_atomic so VALID_MEDIA_CACHE is warmed
    let png_1x1: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
        b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, b'I', b'D', b'A', b'T', 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, b'I',
        b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82,
    ];
    let thumb_path = store
        .thread_thumbnails_dir("g", mock_op.time, 99001)
        .join("1710000999001s.png");
    rschan::model::archive_store::ArchiveStore::write_atomic(&thumb_path, png_1x1)
        .expect("write 1x1 png");

    let folder_id = shell
        .tab_tree
        .add_container(None, "Mixed Research".to_string());
    let chan_typed_route = ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 99001,
        title: "/g/ - #99001".to_string(),
        site: "4chan".to_string(),
    };
    let chan_meta = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan plugin")
        .route_meta(&chan_typed_route);
    let chan_route =
        PluginRoute::from_typed(CHAN_PLUGIN_ID, chan_meta, &chan_typed_route).expect("chan route");
    let chan_tid = shell.tab_tree.add_tab_unfocused(
        Some(folder_id),
        "/g/ #99001".to_string(),
        ShellTabKind::View(chan_route),
    );
    let notes_typed_route = NotesRoute {
        slug: "welcome".to_string(),
    };
    let notes_meta = shell
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .expect("notes plugin")
        .route_meta(&notes_typed_route);
    let note_route = PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta, &notes_typed_route)
        .expect("note route");
    let _note_tid = shell.tab_tree.add_tab_unfocused(
        Some(folder_id),
        "Welcome".to_string(),
        ShellTabKind::View(note_route),
    );

    shell.sync_plugins_open_tree();

    // Before `tab_states` is hydrated, `collect_feed_items` must NOT load `thread.json` from disk!
    let (items_before, _) = shell.router.collect_feed_items(
        &shell.tab_tree,
        folder_id,
        &shell.shell_settings,
        shell.profile.is_standalone,
    );
    assert!(
        items_before.iter().all(|i| i.plugin_id != CHAN_PLUGIN_ID),
        "ChanPlugin::feed_items must never read thread.json synchronously from disk during view"
    );

    // Hydrate `chan_tid` via `ThreadLoaded` (as async background fetch does) and verify thumbnail preview!
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        rschan::gui::app::Message::ThreadLoaded {
            tab_id: chan_tid,
            result: Ok(mock_thread),
        },
    );
    let (items_after, _) = shell.router.collect_feed_items(
        &shell.tab_tree,
        folder_id,
        &shell.shell_settings,
        shell.profile.is_standalone,
    );
    let chan_item = items_after
        .iter()
        .find(|i| i.plugin_id == CHAN_PLUGIN_ID)
        .expect("hydrated chan feed item");
    assert_eq!(chan_item.thumbnail_path.as_deref(), Some(thumb_path.as_path()));

    // Switch container between FolderOverview and Auto via DefaultViewMessage and render UnifiedFeed + thumbnail!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(folder_id)));
    let _ = shell.update(ShellMessage::DefaultView(
        DefaultViewMessage::SetContainerMode(folder_id, ContainerViewMode::FolderOverview),
    ));
    assert_eq!(
        shell.tab_tree.container_view_mode(folder_id),
        ContainerViewMode::FolderOverview
    );
    let _ = shell.update(ShellMessage::DefaultView(
        DefaultViewMessage::SetContainerMode(folder_id, ContainerViewMode::Auto),
    ));
    assert_eq!(
        shell.tab_tree.container_view_mode(folder_id),
        ContainerViewMode::Auto
    );
    assert_shell_renders_headlessly(&shell).await;
}

#[tokio::test]
async fn test_settings_window_5_chan_sections_scrollable_responsive_top_bar_and_inline_status() {
    let sandbox = TestSandbox::new("settings_5_sections_responsive");
    let mut shell = create_multi_plugin_shell(&sandbox);

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let settings_wid = shell.settings_window_id.expect("settings window id");

    // 1. Ordered sections include all 5 ChanPlugin sections + NotesPlugin section
    let summaries = shell
        .router
        .settings_summaries(&shell.shell_settings, shell.profile.is_standalone);
    let ordered = rschan::bough_iced::ordered_settings_sections(
        shell.profile.is_standalone,
        &summaries,
    );
    assert_eq!(
        ordered,
        vec![
            "appearance",
            "keybindings",
            "privacy",
            "plugins",
            "backup",
            "chan:general",
            "chan:auth",
            "chan:storage",
            "chan:screenshots",
            "chan:filters",
            "notes:general",
        ]
    );

    // 2. Scoped inline status badges in ChanPlugin sections do not leak across sections
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        rschan::gui::app::Message::Settings(
            rschan::gui::components::settings_modal::SettingsMessage::SaveScreenshotsDirectory,
        ),
    );
    {
        let chan = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan");
        assert!(
            chan.settings_modal
                .status_for_plugin_section("screenshots")
                .is_some_and(|s| s.starts_with('✓')),
            "SaveScreenshotsDirectory must display inline status on chan:screenshots"
        );
        assert!(
            chan.settings_modal
                .status_for_plugin_section("storage")
                .is_none(),
            "Screenshots status must not leak into chan:storage"
        );
    }

    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        rschan::gui::app::Message::Settings(
            rschan::gui::components::settings_modal::SettingsMessage::ResetStorageDirectoryToDefault,
        ),
    );
    {
        let chan = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan");
        assert!(
            chan.settings_modal
                .status_for_plugin_section("storage")
                .is_some_and(|s| s.starts_with('✓')),
            "ResetStorageDirectoryToDefault must display inline status on chan:storage"
        );
        assert!(
            chan.settings_modal
                .status_for_plugin_section("screenshots")
                .is_none(),
            "Storage status must replace previous section status cleanly"
        );
    }

    // 3. Headless layout across EVERY section at both narrow (< 680px top-bar collapse + < 520px
    //    single-column stacking + scrollable plugin panes) and wide (1040x720 left-rail) viewports
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("tiny-skia"),
    )
    .await
    .expect("headless renderer");

    for &(vp_w, vp_h) in &[(560.0_f32, 420.0_f32), (1040.0_f32, 720.0_f32)] {
        let _ = shell.update(ShellMessage::WindowResized {
            window_id: settings_wid,
            width: vp_w,
            height: vp_h,
        });
        for sec in &ordered {
            let _ = shell.update(ShellMessage::SettingsWindowUi(
                ShellSettingsMessage::SelectSection(sec.clone()),
            ));
            assert_eq!(&shell.settings_window_section, sec);
            {
                let mut win_elem = shell.view_settings_window();
                let mut win_tree = Tree::empty();
                win_tree.diff(&mut win_elem);
                let win_limits = layout::Limits::new(Size::ZERO, Size::new(vp_w, vp_h));
                win_elem.layout(&mut win_tree, &renderer, &win_limits);
                assert!(
                    win_tree.size.width > 0.0
                        && win_tree.size.height > 0.0
                        && win_tree.size.width <= vp_w + 0.5
                        && win_tree.size.height <= vp_h + 0.5,
                    "SettingsWindow section '{sec}' overflowed {vp_w}x{vp_h}: {:?}",
                    win_tree.size
                );
            }

            // Also verify inline bough://settings/<sec> tab layout
            let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
                format!("bough://settings/{sec}"),
            )));
            let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
            shell.window_width = vp_w + 260.0;
            shell.window_height = vp_h;
            {
                let mut tab_elem = shell.view();
                let mut tab_tree = Tree::empty();
                tab_tree.diff(&mut tab_elem);
                let tab_limits = layout::Limits::new(Size::ZERO, Size::new(vp_w + 260.0, vp_h));
                tab_elem.layout(&mut tab_tree, &renderer, &tab_limits);
                assert!(
                    tab_tree.size.width > 0.0 && tab_tree.size.height > 0.0,
                    "Inline SettingsTab section '{sec}' failed headless layout"
                );
            }
        }
    }
}

#[tokio::test]
async fn test_custom_theme_seeding_load_preset_per_plugin_custom_and_hex_draft_validation() {
    let sandbox = TestSandbox::new("settings_custom_theme_and_plugin_override");
    let mut shell = create_multi_plugin_shell(&sandbox);

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SelectSection("appearance".to_string()),
    ));

    // 1. Switching from Photon -> Custom seeds all 19 tokens from Photon's palette
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetGlobalTheme("photon".to_string()),
    ));
    assert!(shell.shell_settings.custom_colors.is_none());
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetGlobalTheme("custom".to_string()),
    ));
    assert_eq!(
        shell.shell_settings.custom_colors,
        Some(rschan::bough_core::ThemePreset::Photon.colors()),
        "First switch to Custom must seed all 19 tokens from the previously active palette"
    );

    // 2. LoadPresetIntoGlobalCustom overwrites all 19 tokens into Custom
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::LoadPresetIntoGlobalCustom("yotsuba_b".to_string()),
    ));
    let yotsuba_b_colors = rschan::bough_core::ThemePreset::YotsubaB.colors();
    assert_eq!(
        shell.shell_settings.custom_colors.as_ref(),
        Some(&yotsuba_b_colors)
    );

    // 3. Invalid draft hex keeps raw draft buffer while preserving last valid CustomColors token
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetCustomColorField {
            field: "accent".to_string(),
            value: "#12".to_string(),
        },
    ));
    assert_eq!(
        shell.custom_color_drafts.get("global:accent").map(String::as_str),
        Some("#12")
    );
    assert_eq!(
        shell
            .shell_settings
            .custom_colors
            .as_ref()
            .map(|c| c.accent.as_str()),
        Some(yotsuba_b_colors.accent.as_str()),
        "Malformed hex draft must NOT overwrite last valid CustomColors token"
    );

    // Valid hex commits normalized #rrggbb and updates live global palette
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetCustomColorField {
            field: "accent".to_string(),
            value: "ABCDEF".to_string(),
        },
    ));
    assert_eq!(
        shell
            .shell_settings
            .custom_colors
            .as_ref()
            .map(|c| c.accent.as_str()),
        Some("#abcdef")
    );
    assert_eq!(
        shell.global_palette().accent,
        rschan::bough_iced::hex_to_color("#abcdef").expect("hex color")
    );

    // 4. Per-plugin Custom theme override: Tomorrow -> Custom seeds Tomorrow, LoadPresetIntoPluginCustom,
    //    and SetPluginCustomColorField updates only that plugin's resolved palette
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetPluginThemeOverride {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            theme: Some("tomorrow".to_string()),
        },
    ));
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetPluginThemeOverride {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            theme: Some("custom".to_string()),
        },
    ));
    assert_eq!(
        shell
            .shell_settings
            .plugin_themes
            .get(NOTES_PLUGIN_ID)
            .and_then(|ov| ov.custom_colors.as_ref()),
        Some(&rschan::bough_core::ThemePreset::Tomorrow.colors())
    );

    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::LoadPresetIntoPluginCustom {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            preset_id: "catppuccin_mocha".to_string(),
        },
    ));
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetPluginCustomColorField {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            field: "bg_base".to_string(),
            value: "#112233".to_string(),
        },
    ));
    let global_bg = shell.global_palette().bg_base;
    let notes_bg = shell.content_palette_for_plugin(Some(NOTES_PLUGIN_ID)).bg_base;
    assert_eq!(
        notes_bg,
        rschan::bough_iced::hex_to_color("#112233").expect("hex color")
    );
    assert_ne!(
        notes_bg, global_bg,
        "Per-plugin Custom color edit must stay isolated from Global Shell Theme"
    );

    // Render Appearance with both Global Custom and Per-Plugin Custom expanded at narrow & wide sizes
    let settings_wid = shell.settings_window_id.expect("settings window");
    for &(w, h) in &[(560.0_f32, 420.0_f32), (1040.0_f32, 720.0_f32)] {
        let _ = shell.update(ShellMessage::WindowResized {
            window_id: settings_wid,
            width: w,
            height: h,
        });
        assert_settings_window_renders_headlessly(&shell).await;
    }
}

#[tokio::test]
async fn test_keybindings_live_drafts_chord_search_factory_defaults_and_bulk_resets() {
    let sandbox = TestSandbox::new("settings_keybindings_overhaul");
    let mut shell = create_multi_plugin_shell(&sandbox);

    // 1. Even after mutating ChanPlugin's active keybinds, ChanPlugin::keybind_specs() MUST still
    //    report factory default_keybinds() and populate category!
    {
        let chan = shell
            .plugin_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan plugin");
        chan.settings
            .keybinds
            .insert("refresh_view".to_string(), vec!["F9".to_string()]);
    }
    {
        let chan = shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan plugin");
        let specs = chan.keybind_specs();
        let refresh_spec = specs
            .iter()
            .find(|s| s.action_id == "refresh_view")
            .expect("refresh_view spec");
        assert_eq!(
            refresh_spec.default_sequences,
            vec!["r".to_string()],
            "ChanPlugin::keybind_specs must expose factory defaults, not mutated active bindings"
        );
        assert!(
            refresh_spec.category.is_some(),
            "ChanPlugin::keybind_specs must populate category for grouped keybinding cards"
        );
    }

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let settings_wid = shell.settings_window_id.expect("settings window");
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SelectSection("keybindings".to_string()),
    ));

    // 2. Typing partial modifier "Ctrl+" keeps draft text without clobbering active binding;
    //    typing "Ctrl+t, " preserves trailing comma+space; "" unbinds cleanly to []
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetShellKeybind {
            action_name: "new_tab".to_string(),
            raw_csv: "Ctrl+".to_string(),
        },
    ));
    assert_eq!(
        shell.keybind_drafts.get("shell:new_tab").map(String::as_str),
        Some("Ctrl+")
    );
    assert!(
        !shell.shell_settings.shell_keybinds.contains_key("new_tab"),
        "Partial invalid chord 'Ctrl+' must not overwrite active shell keybind"
    );

    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetShellKeybind {
            action_name: "new_tab".to_string(),
            raw_csv: "Ctrl+t, ".to_string(),
        },
    ));
    assert_eq!(
        shell.keybind_drafts.get("shell:new_tab").map(String::as_str),
        Some("Ctrl+t, "),
        "Trailing comma+space must be preserved while typing a second chord"
    );
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetShellKeybind {
            action_name: "new_tab".to_string(),
            raw_csv: "Ctrl+t, Alt+n".to_string(),
        },
    ));
    assert_eq!(
        shell.shell_settings.shell_keybinds.get("new_tab"),
        Some(&vec!["Ctrl+t".to_string(), "Alt+n".to_string()])
    );

    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetShellKeybind {
            action_name: "new_tab".to_string(),
            raw_csv: String::new(),
        },
    ));
    assert_eq!(
        shell.shell_settings.shell_keybinds.get("new_tab"),
        Some(&Vec::<String>::new()),
        "Empty string must unbind action cleanly"
    );

    // 3. Plugin sequence draft preserves trailing space "z " before completing "z z"
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetPluginKeybind {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            action_id: "scroll_top".to_string(),
            raw_csv: "z ".to_string(),
        },
    ));
    assert_eq!(
        shell
            .keybind_drafts
            .get("plugin:notes:scroll_top")
            .map(String::as_str),
        Some("z ")
    );
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetPluginKeybind {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            action_id: "scroll_top".to_string(),
            raw_csv: "z z".to_string(),
        },
    ));
    assert_eq!(
        shell
            .shell_settings
            .plugin_keybinds
            .get(NOTES_PLUGIN_ID)
            .and_then(|m| m.get("scroll_top")),
        Some(&vec!["z z".to_string()])
    );

    // 4. Chord search filter ("z z") renders headlessly
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::FilterKeybindsChanged("z z".to_string()),
    ));
    assert_settings_window_renders_headlessly(&shell).await;
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::FilterKeybindsChanged(String::new()),
    ));

    // 5. Per-section ResetAllShellKeybinds & ResetAllPluginKeybinds, plus top-level
    //    RequestResetAllKeybindings confirmation (Escape cancels first, Confirm resets all)
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::ResetAllShellKeybinds,
    ));
    assert!(shell.shell_settings.shell_keybinds.is_empty());

    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetShellKeybind {
            action_name: "focus_url_input".to_string(),
            raw_csv: "Alt+d".to_string(),
        },
    ));
    assert!(!shell.shell_settings.shell_keybinds.is_empty());

    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::RequestResetAllKeybindings,
    ));
    assert_eq!(
        shell.pending_settings_reset,
        Some(rschan::bough_iced::PendingSettingsReset::AllKeybindings)
    );

    // Escape cancels AllKeybindings confirmation without closing SettingsWindow
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(shell.pending_settings_reset.is_none());
    assert!(shell.is_settings_window_open);
    assert!(!shell.shell_settings.shell_keybinds.is_empty());

    // ConfirmPendingReset clears both shell_keybinds and plugin_keybinds
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::RequestResetAllKeybindings,
    ));
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::ConfirmPendingReset,
    ));
    assert!(shell.pending_settings_reset.is_none());
    assert!(shell.shell_settings.shell_keybinds.is_empty());
    assert!(shell.shell_settings.plugin_keybinds.is_empty());
}

#[tokio::test]
async fn test_toolbar_per_plugin_reset_space_preserving_fallback_and_profile_folder_actions() {
    let sandbox = TestSandbox::new("settings_per_plugin_reset_and_folders");
    let mut shell = create_multi_plugin_shell(&sandbox);

    // Seed sentinels for cookies.json and archive.db
    let chan_ctx = shell.profile.plugin_context(CHAN_PLUGIN_ID);
    std::fs::create_dir_all(&chan_ctx.plugin_data_dir).expect("chan data dir");
    let cookie_path = chan_ctx.plugin_data_dir.join("cookies.json");
    std::fs::write(&cookie_path, "{\"cf_clearance\":\"keep_me\"}").expect("write cookies");
    let archive_db_path = chan_ctx.plugin_data_dir.join("archive.db");
    std::fs::write(&archive_db_path, b"sqlite_keep_me").expect("write archive sentinel");

    // Customize Global Shell, ChanPlugin, and NotesPlugin
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetGlobalTheme("tomorrow".to_string()),
    ));
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetPluginThemeOverride {
            plugin_id: CHAN_PLUGIN_ID.to_string(),
            theme: Some("photon".to_string()),
        },
    ));
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetPluginKeybind {
            plugin_id: CHAN_PLUGIN_ID.to_string(),
            action_id: "refresh_view".to_string(),
            raw_csv: "F5".to_string(),
        },
    ));
    {
        let chan = shell
            .plugin_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan plugin");
        chan.settings.post_font_scale = 1.45;
        chan.settings.save().expect("save chan settings");
    }
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetPluginThemeOverride {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            theme: Some("yotsuba".to_string()),
        },
    ));
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::SetDefaultAuthor("Grace Hopper".to_string()),
    );

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let settings_wid = shell.settings_window_id.expect("settings window");
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SelectSection("chan:screenshots".to_string()),
    ));
    let tab_count_before = shell.tab_tree.nodes.len();

    // 1. Toolbar RequestResetPluginSettings opens inline confirmation banner; Escape cancels first
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::RequestResetPluginSettings {
            plugin_id: CHAN_PLUGIN_ID.to_string(),
            plugin_name: "4chan & Archives".to_string(),
        },
    ));
    assert_eq!(
        shell.pending_settings_reset,
        Some(rschan::bough_iced::PendingSettingsReset::PluginSettings {
            plugin_id: CHAN_PLUGIN_ID.to_string(),
            plugin_name: "4chan & Archives".to_string(),
        })
    );
    assert_settings_window_renders_headlessly(&shell).await;

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(shell.pending_settings_reset.is_none());
    assert!(shell.is_settings_window_open);

    // 2. Confirming Reset <Plugin> resets ONLY ChanPlugin (plugins/chan.json + plugin_themes["chan"]
    //    + plugin_keybinds["chan"]) while preserving NotesPlugin, Global Theme, cookies, archives, & tabs!
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::RequestResetPluginSettings {
            plugin_id: CHAN_PLUGIN_ID.to_string(),
            plugin_name: "4chan & Archives".to_string(),
        },
    ));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::ConfirmPendingReset,
    ));
    assert!(shell.pending_settings_reset.is_none());
    assert_eq!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .settings
            .post_font_scale,
        1.0
    );
    assert!(!shell.shell_settings.plugin_themes.contains_key(CHAN_PLUGIN_ID));
    assert!(!shell.shell_settings.plugin_keybinds.contains_key(CHAN_PLUGIN_ID));

    // NotesPlugin, Global Theme, cookies.json, archive.db, and open tabs remain untouched!
    assert_eq!(shell.shell_settings.theme, "tomorrow");
    assert_eq!(
        shell
            .shell_settings
            .plugin_themes
            .get(NOTES_PLUGIN_ID)
            .map(|ov| ov.theme.as_str()),
        Some("yotsuba")
    );
    assert_eq!(
        shell
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .expect("notes")
            .settings
            .default_author,
        "Grace Hopper"
    );
    assert_eq!(
        std::fs::read_to_string(&cookie_path).expect("cookies intact"),
        "{\"cf_clearance\":\"keep_me\"}"
    );
    assert_eq!(
        std::fs::read(&archive_db_path).expect("archive intact"),
        b"sqlite_keep_me"
    );
    assert_eq!(shell.tab_tree.nodes.len(), tab_count_before);

    // 3. Space-preserving Fallback External Browser Command draft while typing multi-flag command
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetFallbackBrowser("firefox ".to_string()),
    ));
    assert_eq!(
        shell.fallback_browser_draft, "firefox ",
        "Trailing space must be preserved in fallback_browser_draft while typing flags"
    );
    assert_eq!(
        shell.shell_settings.fallback_browser_command.as_deref(),
        Some("firefox")
    );
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetFallbackBrowser("firefox --new-tab %u".to_string()),
    ));
    assert_eq!(
        shell.shell_settings.fallback_browser_command.as_deref(),
        Some("firefox --new-tab %u")
    );

    // 4. Sandboxed OpenProfileConfigFolder & OpenProfileDataFolder record paths without spawning OS viewers
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::OpenProfileConfigFolder,
    ));
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::OpenProfileDataFolder,
    ));
    assert_eq!(
        shell.opened_profile_folders,
        vec![
            shell.profile.config_dir.clone(),
            shell.profile.data_dir.clone(),
        ]
    );
}

fn assert_all_descendant_bounds_within_width(
    tree: &Tree,
    origin_x: f32,
    max_width: f32,
    ctx_label: &str,
) {
    let x = origin_x + tree.translation.x;
    if tree.size.width > 0.0 && tree.size.height > 0.0 {
        assert!(
            x >= -1.0 && x + tree.size.width <= max_width + 1.5,
            "{ctx_label}: child at x={x} size={:?} overflowed pane width {max_width}",
            tree.size
        );
    }
    for child in &tree.children {
        assert_all_descendant_bounds_within_width(child, x, max_width, ctx_label);
    }
}

fn collect_tree_geometry(tree: &Tree, out: &mut Vec<iced::Rectangle>) {
    out.push(iced::Rectangle {
        x: tree.translation.x,
        y: tree.translation.y,
        width: tree.size.width,
        height: tree.size.height,
    });
    for child in &tree.children {
        collect_tree_geometry(child, out);
    }
}

#[tokio::test]
async fn test_settings_zero_collisions_shell_close_overlay_editable_profile_paths_and_footer_no_shift() {
    let sandbox = TestSandbox::new("settings_zero_collisions_paths_footer");
    let mut shell = create_multi_plugin_shell(&sandbox);

    // 1. Out-of-the-box: zero keybind collisions in both multi-plugin Bough and standalone rschan,
    //    and ChanPlugin no longer exposes a duplicate `close_overlay` plugin keybind.
    let initial_collisions = shell.router.keybind_collisions(
        &shell.compiled_keybinds,
        &shell.shell_settings,
        shell.profile.is_standalone,
    );
    assert!(
        initial_collisions.is_empty(),
        "Factory defaults must have 0 shell/plugin keybind collisions, got: {:?}",
        initial_collisions
    );

    let chan_specs = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .keybind_specs();
    assert!(
        !chan_specs.iter().any(|s| s.action_id == "close_overlay"),
        "ChanPlugin must delegate CloseOverlay to BrowserShell rather than exposing a duplicate plugin action"
    );

    let standalone_sandbox = TestSandbox::new("standalone_zero_collisions");
    let standalone_shell = create_standalone_chan_shell(&standalone_sandbox);
    assert!(
        standalone_shell
            .router
            .keybind_collisions(
                &standalone_shell.compiled_keybinds,
                &standalone_shell.shell_settings,
                standalone_shell.profile.is_standalone,
            )
            .is_empty(),
        "Standalone rschan factory defaults must have 0 keybind collisions"
    );

    // Introduce an intentional collision, then verify Reset All Keybindings restores 0 collisions!
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetPluginKeybind {
            plugin_id: CHAN_PLUGIN_ID.to_string(),
            action_id: "refresh_view".to_string(),
            raw_csv: "Ctrl+t".to_string(),
        },
    ));
    assert_eq!(
        shell
            .router
            .keybind_collisions(
                &shell.compiled_keybinds,
                &shell.shell_settings,
                shell.profile.is_standalone,
            )
            .len(),
        1
    );
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::RequestResetAllKeybindings,
    ));
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::ConfirmPendingReset,
    ));
    assert!(
        shell
            .router
            .keybind_collisions(
                &shell.compiled_keybinds,
                &shell.shell_settings,
                shell.profile.is_standalone,
            )
            .is_empty(),
        "Reset All Keybindings must leave 0 collisions"
    );

    // 2. Shell `CloseOverlay` (`Escape` and custom rebound chord) drives `ViewPlugin::on_close_overlay`
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/g/thread/77777".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let thread_tab_id = shell.tab_tree.active_tab_id.expect("thread tab");
    {
        let chan = shell
            .plugin_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan mut");
        let st = chan.tab_states.entry(thread_tab_id).or_default();
        st.draft.is_open = true;
        st.expanded_media.push(vec![77777]);
    }

    // Pressing Escape even while focused inside Quick Reply closes Quick Reply first, leaving expanded_media
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: shell.main_window_id,
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: true,
    });
    {
        let chan = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan");
        let st = chan.tab_states.get(&thread_tab_id).expect("state");
        assert!(!st.draft.is_open, "Shell Escape must close Quick Reply");
        assert!(
            st.expanded_media.contains(&vec![77777]),
            "Closing Quick Reply must not clear expanded media simultaneously"
        );
    }

    // Pressing Escape while focused in URL bar (with Quick Reply closed) unfocuses input without clearing expanded_media
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: shell.main_window_id,
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: true,
    });
    assert!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .tab_states
            .get(&thread_tab_id)
            .expect("state")
            .expanded_media
            .contains(&vec![77777])
    );

    // Rebind ShellCommand::CloseOverlay to Alt+Escape and trigger it unfocused -> clears expanded_media!
    let _ = shell.update(ShellMessage::SettingsUi(
        ShellSettingsMessage::SetShellKeybind {
            action_name: "close_overlay".to_string(),
            raw_csv: "Alt+Escape".to_string(),
        },
    ));
    let mut alt_esc = KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape);
    alt_esc.alt = true;
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: shell.main_window_id,
        input: alt_esc,
        is_input_focused: false,
    });
    assert!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .tab_states
            .get(&thread_tab_id)
            .expect("state")
            .expanded_media
            .is_empty(),
        "ShellCommand::CloseOverlay must clear expanded media via ViewPlugin::on_close_overlay"
    );

    // 3. Keybindings section header (`Reset All Keybindings`) never overflows at ANY width (380px..1040px),
    //    and status footer notifications never push settings content vertically!
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("tiny-skia"),
    )
    .await
    .expect("headless renderer");

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let settings_wid = shell.settings_window_id.expect("settings wid");
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SelectSection("keybindings".to_string()),
    ));

    for &vp_w in &[380.0_f32, 480.0, 540.0, 620.0, 680.0, 740.0, 820.0, 880.0, 1040.0] {
        let _ = shell.update(ShellMessage::WindowResized {
            window_id: settings_wid,
            width: vp_w,
            height: 640.0,
        });
        let mut elem = shell.view_settings_window();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        let limits = layout::Limits::new(Size::ZERO, Size::new(vp_w, 640.0));
        elem.layout(&mut tree, &renderer, &limits);
        // PageLayout -> column![toolbar, page_body] -> page_body -> main_area -> right_pane
        let page_col = &tree.children[0];
        let toolbar_tree = &page_col.children[0];
        assert_all_descendant_bounds_within_width(
            toolbar_tree,
            0.0,
            vp_w,
            &format!("toolbar@{vp_w}px"),
        );
        let page_body_tree = &page_col.children[1];
        let main_area_tree = &page_body_tree.children[0];
        let right_pane_tree = &main_area_tree.children[1];
        assert_all_descendant_bounds_within_width(
            right_pane_tree,
            -right_pane_tree.translation.x,
            right_pane_tree.size.width,
            &format!("keybindings_pane@{vp_w}px"),
        );
    }

    // Measure `chan:storage` layout BEFORE and AFTER `SaveStorageDirectory` -> zero vertical shift!
    let _ = shell.update(ShellMessage::WindowResized {
        window_id: settings_wid,
        width: 880.0,
        height: 640.0,
    });
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SelectSection("chan:storage".to_string()),
    ));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::DismissSettingsStatus,
    ));
    assert!(shell.settings_backup_status.is_none());

    let main_bounds_before = {
        let mut elem = shell.view_settings_window();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(880.0, 640.0)),
        );
        let page_body = &tree.children[0].children[1];
        let mut geom = Vec::new();
        // Every widget inside main_area (`page_body.children[0]`) plus outer footer frame (`page_body.children[1]`)
        collect_tree_geometry(&page_body.children[0], &mut geom);
        geom.push(iced::Rectangle {
            x: page_body.children[1].translation.x,
            y: page_body.children[1].translation.y,
            width: page_body.children[1].size.width,
            height: page_body.children[1].size.height,
        });
        geom
    };

    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        rschan::gui::app::Message::Settings(
            rschan::gui::components::settings_modal::SettingsMessage::SaveStorageDirectory,
        ),
    );
    assert!(
        shell
            .settings_backup_status
            .as_ref()
            .is_some_and(|s| s.is_success() && s.message().contains("Saved")),
        "Plugin Save Path notification must route to persistent bottom SettingsStatus footer"
    );

    let main_bounds_after = {
        let mut elem = shell.view_settings_window();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(880.0, 640.0)),
        );
        let page_body = &tree.children[0].children[1];
        let mut geom = Vec::new();
        collect_tree_geometry(&page_body.children[0], &mut geom);
        geom.push(iced::Rectangle {
            x: page_body.children[1].translation.x,
            y: page_body.children[1].translation.y,
            width: page_body.children[1].size.width,
            height: page_body.children[1].size.height,
        });
        geom
    };
    assert_eq!(
        main_bounds_before, main_bounds_after,
        "Saving a path must display in the fixed-height footer without shifting settings layout"
    );

    // 4. Editable Active Profile Paths (Config Dir, Data Dir, Session File) + cold restart reload + Reset
    let reloc_cfg = sandbox.path().join("custom_cfg");
    let reloc_data = sandbox.path().join("custom_data");
    let reloc_sess = sandbox.path().join("custom_sessions").join("my_tabs.json");

    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::ProfileConfigDirChanged(reloc_cfg.to_string_lossy().to_string()),
    ));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SaveProfileConfigDir,
    ));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::ProfileDataDirChanged(reloc_data.to_string_lossy().to_string()),
    ));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SaveProfileDataDir,
    ));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::ProfileSessionFileChanged(reloc_sess.to_string_lossy().to_string()),
    ));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::SaveProfileSessionFile,
    ));

    assert_eq!(shell.profile.config_dir, reloc_cfg);
    assert_eq!(shell.profile.data_dir, reloc_data);
    assert_eq!(shell.profile.session_file_path(), reloc_sess);
    assert!(reloc_cfg.join("shell.json").is_file());
    assert!(shell.profile.bootstrap_shell_settings_path().is_file());
    assert!(reloc_cfg.join("plugins").join("chan.json").is_file());
    assert!(reloc_sess.is_file());
    assert_eq!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .settings
            .storage_directory,
        reloc_data.join("plugins").join("chan").join("storage"),
        "ChanPlugin default storage directory must rebind when profile Data Directory changes"
    );

    // Cold restart from same sandbox discovers custom profile paths via bootstrap shell.json!
    let cold_shell = create_multi_plugin_shell(&sandbox);
    assert_eq!(cold_shell.profile.config_dir, reloc_cfg);
    assert_eq!(cold_shell.profile.data_dir, reloc_data);
    assert_eq!(cold_shell.profile.session_file_path(), reloc_sess);

    // Resetting each profile path restores factory defaults
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::ResetProfileConfigDir,
    ));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::ResetProfileDataDir,
    ));
    let _ = shell.update(ShellMessage::SettingsWindowUi(
        ShellSettingsMessage::ResetProfileSessionFile,
    ));
    assert_eq!(shell.profile.config_dir, shell.profile.default_config_dir);
    assert_eq!(shell.profile.data_dir, shell.profile.default_data_dir);
    assert_eq!(
        shell.profile.session_file_path(),
        shell.profile.default_session_file_path()
    );
}
