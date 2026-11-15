use bough_plugin_notes::{NOTES_PLUGIN_ID, NotesMessage, NotesPlugin, NotesRoute};
use iced::Size;
use iced::advanced::Widget as _;
use iced::advanced::layout;
use iced::advanced::renderer::{self, Headless};
use iced::advanced::widget::tree::Tree;
use rschan::bough_core::{
    ContainerViewMode, DomainKeyCode, ExternalOpenRequest, KeyPressInput, ParsedShellCli,
    ShellCommand, ShellTabKind, TabTree, parse_shell_cli_args, sort_feed_items_chronologically,
};
use rschan::bough_iced::{
    BrowserShell, DefaultViewMessage, PluginRoute, SearchBarMessage, ShellMessage, ShellProfile,
    ShellSettingsMessage, SidebarMessage, ViewPlugin, ViewRouter,
    send_external_open_if_running,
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

    // 7. Ctrl+, opens deduplicated bough://settings tab and renders ChanPlugin custom sections
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let settings_tab_id = shell.tab_tree.active_tab_id.expect("settings tab");
    assert_eq!(
        shell
            .tab_tree
            .get_active_tab()
            .and_then(|t| t.kind.canonical_uri()),
        Some("bough://settings".to_string())
    );
    for section in ["chan:general", "chan:auth", "chan:storage", "chan:filters"] {
        let _ = shell.update(ShellMessage::SettingsUi(
            ShellSettingsMessage::SelectSection(section.to_string()),
        ));
        assert_shell_renders_headlessly(&shell).await;
    }
    // Pressing OpenSettings again deduplicates and focuses the existing settings tab
    let tab_count_before = shell.tab_tree.nodes.len();
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    assert_eq!(shell.tab_tree.nodes.len(), tab_count_before);
    assert_eq!(shell.tab_tree.active_tab_id, Some(settings_tab_id));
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
