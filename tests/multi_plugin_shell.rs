#![recursion_limit = "512"]
#![cfg(all(
    feature = "iced",
    feature = "chan",
    feature = "notes",
    feature = "x",
    feature = "reddit",
    feature = "rss"
))]

use scry_plugin_notes::{
    NOTES_PLUGIN_ID, NoteTabState, NotesMessage, NotesPlugin, NotesRoute, QUICK_NOTE_PANEL_KEY,
};
use iced::Size;
use iced::advanced::Widget as _;
use iced::advanced::layout;
use iced::advanced::renderer::{self, Headless};
use iced::advanced::widget::tree::Tree;
use scry_core::{
    ContainerViewMode, DockablePanelPrefs, DomainKeyCode, DomainNamedKey, ExternalOpenRequest,
    KeyPressInput, ParsedShellCli, PluginThemeOverride, SettingsBundle, ShellCommand,
    ShellSettings, ShellTabKind, TabTree, ThemePreset, parse_shell_cli_args,
    sort_feed_items_chronologically,
};
#[cfg(unix)]
use scry_iced::send_external_open_if_running;
use scry_iced::{
    BrowserShell, DARK_PALETTE, DOCKABLE_COLLAPSED_HEIGHT, DefaultViewMessage,
    DockablePanelAction, DockablePanelId, PendingSettingsReset, PluginCore, PluginRoute,
    ProfilePathKind, RouterHeaderAction, SETTINGS_DETAIL_PANE_ID, SETTINGS_STATUS_FOOTER_ID,
    SearchBarMessage, SettingsOutcome, ShellMessage, ShellProfile, SidebarMessage, ViewPlugin,
    ViewRouter,
};
use scry_plugin_chan::QUICK_REPLY_PANEL_KEY;
use scry_plugin_chan::model::settings::{SettingsMessage, SettingsNumericField};
use scry_plugin_chan::model::api::{Post, Thread};
use scry_plugin_chan::model::settings::TestSandbox;
use scry_plugin_chan::model::tab::ChanRoute;
use scry_plugin_chan::{
    CHAN_CLI_SUBCOMMANDS, CHAN_PLUGIN_ID, ChanPlugin, execute_cli_with_context, execute_plugin_cli,
};

fn create_multi_plugin_shell(sandbox: &TestSandbox) -> BrowserShell {
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(NotesPlugin::new());
    let (shell, _) = BrowserShell::new(profile, router);
    shell
}

fn create_standalone_chan_shell(sandbox: &TestSandbox) -> BrowserShell {
    let profile = ShellProfile::sandboxed("scry-chan", "scry-chan", true, sandbox.path());
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    let (shell, _) = BrowserShell::new(profile, router);
    shell
}

async fn assert_shell_renders_headlessly(shell: &BrowserShell) {
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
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
        Some("vello-cpu"),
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

async fn assert_window_renders_headlessly(shell: &BrowserShell, window_id: iced::window::Id) {
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");

    let mut elem = shell.view_window(window_id);
    let mut tree = Tree::empty();
    tree.diff(&mut elem);
    let limits = layout::Limits::new(Size::ZERO, Size::new(640.0, 520.0));
    elem.layout(&mut tree, &renderer, &limits);
    assert!(tree.size.width > 0.0 && tree.size.height > 0.0);
}

#[tokio::test]
async fn test_standalone_scry_chan_browser_shell_tabs_keybinds_stash_and_settings() {
    let sandbox = TestSandbox::new("standalone_shell");
    let mut shell = create_standalone_chan_shell(&sandbox);

    // 1. Standalone default tree opens /g/ - Technology
    assert_eq!(shell.focused_tree().expect("tree").root_tabs.len(), 1);
    let active = shell
        .focused_tree()
        .expect("tree")
        .get_active_tab()
        .expect("active tab");
    assert_eq!(
        active.kind.canonical_uri().as_deref(),
        Some("https://boards.4chan.org/g/")
    );
    assert_eq!(shell.active_url_input(), "https://boards.4chan.org/g/");

    // 2. Open a thread via URL bar submission and seed thread posts in ChanPlugin
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "/g/thread/110203754".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let thread_tab_id = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("thread tab id");
    assert_eq!(
        shell
            .focused_tree()
            .expect("tree")
            .get_active_tab()
            .and_then(|t| t.kind.canonical_uri()),
        Some("https://boards.4chan.org/g/thread/110203754".to_string())
    );

    let sample_thread = Thread {
        posts: vec![
            Post {
                no: 110203754,
                resto: 0,
                time: 1_710_000_100,
                now: Some("03/09/24(Sat)12:00:00".to_string()),
                name: "Anonymous".to_string(),
                sub: Some("Unified scry Shell Thread".to_string()),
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
        ..Default::default()
    };
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &repo,
            false,
            thread_tab_id,
            "g",
            110203754,
            false,
            Ok(sample_thread),
        ),
    );

    // 3. Scoped 'j' keybind advances focused post from 0 -> 1 inside ChanPlugin
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(thread_tab_id))
            .map(|s| s.focused_idx()),
        Some(1)
    );

    // 4. In-page search bar ('/') highlights and counts matches through ViewPlugin hooks
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSearch));
    assert!(shell.is_search_open());
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::QueryChanged(
        "needle".to_string(),
    )));
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::ToggleHighlight));
    assert_eq!(
        shell
            .router()
            .search_status(
                shell.workspace(),
                CHAN_PLUGIN_ID,
                thread_tab_id,
                "needle",
                shell.media_cache(),
            )
            .match_count,
        1
    );
    assert_shell_renders_headlessly(&shell).await;
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::Close));

    // 5. Stash and restore closed tab preserves ChanPlugin TabSession state
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::CloseActiveTab));
    assert!(
        !shell
            .focused_tree()
            .expect("tree")
            .nodes
            .contains_key(&thread_tab_id)
    );
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ReopenClosedTab));
    let reopened_id = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("reopened id");
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(reopened_id))
            .map(|s| s.focused_idx()),
        Some(1),
        "Reopened tab must restore stashed ChanPlugin TabSession state"
    );

    // 6. Detached Quick Reply opens a detached DockablePanel window managed by BrowserShell
    shell.settings_mut().save_panel_prefs(
        "chan:quick_reply".to_string(),
        DockablePanelPrefs {
            detached: true,
            ..Default::default()
        },
    );
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("a", DomainKeyCode::KeyA),
        is_input_focused: false,
    });
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, reopened_id)
            .is_some_and(|p| p.is_open && p.is_detached && p.detached_window_id.is_some()),
        "Detached Quick Reply must open a detached DockablePanel window in BrowserShell"
    );

    // 7. Ctrl+, opens singleton standalone SettingsWindow without modifying browser tabs,
    // and renders all Shell + ChanPlugin custom sections headlessly.
    let tab_count_before = shell.focused_tree().expect("tree").nodes.len();
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    assert!(shell.is_settings_window_open());
    let settings_wid = shell.settings_window_id().expect("settings window id");
    assert_eq!(
        shell.focused_tree().expect("tree").nodes.len(),
        tab_count_before
    );
    assert_eq!(
        shell.focused_tree().expect("tree").active_tab_id,
        Some(reopened_id)
    );
    assert_eq!(
        shell
            .focused_tree()
            .expect("tree")
            .get_active_tab()
            .and_then(|t| t.kind.canonical_uri()),
        Some("https://boards.4chan.org/g/thread/110203754".to_string())
    );
    for section in [
        "appearance",
        "keybindings",
        "privacy",
        "screenshots",
        "backup",
        "chan:general",
        "chan:auth",
        "chan:storage",
        "chan:filters",
    ] {
        shell.settings_mut().select_window_section(section);
        assert_eq!(shell.settings_window_section(), section);
        assert_settings_window_renders_headlessly(&shell).await;
    }
    // Pressing OpenSettings again keeps the singleton SettingsWindow without spawning a second window or tab
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    assert_eq!(shell.settings_window_id(), Some(settings_wid));
    assert_eq!(
        shell.focused_tree().expect("tree").nodes.len(),
        tab_count_before
    );
    assert_eq!(
        shell.focused_tree().expect("tree").active_tab_id,
        Some(reopened_id)
    );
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
    let notes_tab_id = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("notes tab");
    assert_eq!(
        shell
            .focused_tree()
            .expect("tree")
            .get_node(notes_tab_id)
            .and_then(|n| match &n.kind {
                ShellTabKind::View(r) => Some(r.plugin_id.as_str()),
                _ => None,
            }),
        Some(NOTES_PLUGIN_ID)
    );
    assert_shell_renders_headlessly(&shell).await;

    // 2. Factory SharedKeybind single-stroke `g` dispatches `stream_top` to NotesPlugin;
    //    rebinding `stream_top` to multi-chord `"g g"` waits on prefix `'g'` and fires on second `'g'`,
    //    and `Alt+n` toggles `Panel("quick_note")` (`"toggle_scratchpad"`).
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|n| n.last_action_log.as_deref()),
        Some("stream_top"),
        "Factory single-stroke 'g' must dispatch SharedKeybind 'stream_top' to NotesPlugin"
    );

    if let Some(n) = shell.plugin_mut::<NotesPlugin>(NOTES_PLUGIN_ID) {
        n.last_action_log = None;
    }
    shell
        .settings_mut()
        .set_stream_keybind("stream_top", "g g");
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
        "First 'g' of rebound 'g g' is a sequence prefix and must wait for second chord"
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
        Some("stream_top")
    );
    shell.settings_mut().reset_stream_keybind("stream_top");

    // Open Quick Note panel via Reply/Scratchpad (`q`) and verify `Panel("quick_note")` `"toggle_scratchpad"` (`Alt+n`) closes it
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("q", DomainKeyCode::KeyQ),
        is_input_focused: false,
    });
    assert!(
        shell
            .dockable_panel(NOTES_PLUGIN_ID, "quick_note")
            .is_some_and(|s| s.is_open),
        "SharedKeybind 'q' must toggle open NotesPlugin's quick_note panel"
    );
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("n", DomainKeyCode::KeyN).with_alt(),
        is_input_focused: true,
    });
    assert_eq!(
        shell
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|n| n.last_action_log.as_deref()),
        Some("toggle_scratchpad"),
        "Panel('quick_note') Alt+n must fire 'toggle_scratchpad' even while input is focused"
    );
    assert!(
        !shell
            .dockable_panel(NOTES_PLUGIN_ID, "quick_note")
            .is_some_and(|s| s.is_open)
    );

    // 3. Clicking cross-plugin 4chan URL inside NotesPlugin opens a child tab in ChanPlugin!
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::OpenCrossLink("https://boards.4chan.org/g/".to_string()),
    );
    let chan_child_id = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("chan child tab");
    assert_ne!(chan_child_id, notes_tab_id);
    let chan_node = shell
        .focused_tree()
        .expect("tree")
        .get_node(chan_child_id)
        .expect("chan node");
    assert_eq!(chan_node.parent_id, Some(notes_tab_id));
    assert_eq!(
        match &chan_node.kind {
            ShellTabKind::View(r) => Some((r.plugin_id.as_str(), r.uri.as_str())),
            _ => None,
        },
        Some((CHAN_PLUGIN_ID, "https://boards.4chan.org/g/"))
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
        shell.external_urls_launched(),
        &["https://example.com/".to_string()]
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
    let notes_id = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("notes id");

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewTab));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "/v/".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let chan_id = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("chan id");

    // Global theme = Dark; override Chan = Yotsuba, Notes = CatppuccinMocha
    let _ = shell.apply_settings(|ctrl, _| ctrl.set_global_theme("dark"));
    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.set_plugin_theme_override(CHAN_PLUGIN_ID, Some("yotsuba".to_string()))
    });
    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.set_plugin_theme_override(NOTES_PLUGIN_ID, Some("catppuccin_mocha".to_string()))
    });

    let dark_bg = shell.shell_settings().resolve_content_colors(None).bg_base;
    let yotsuba_bg = shell
        .shell_settings()
        .resolve_content_colors(Some(CHAN_PLUGIN_ID))
        .bg_base;
    let mocha_bg = shell
        .shell_settings()
        .resolve_content_colors(Some(NOTES_PLUGIN_ID))
        .bg_base;
    assert_ne!(dark_bg, yotsuba_bg);
    assert_ne!(yotsuba_bg, mocha_bg);

    // Default (`keep_sidebar_global_theme == false`): both content and sidebar adopt active plugin theme
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(chan_id)));
    assert_eq!(
        shell
            .shell_settings()
            .resolve_chrome_colors(Some(CHAN_PLUGIN_ID))
            .bg_base,
        yotsuba_bg
    );

    // Switch to Notes tab -> window & sidebar adopt CatppuccinMocha
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(notes_id)));
    assert_eq!(
        shell
            .shell_settings()
            .resolve_chrome_colors(Some(NOTES_PLUGIN_ID))
            .bg_base,
        mocha_bg
    );

    // Enable "Keep sidebar on global theme when viewing plugin tabs" -> sidebar locks to Dark while content keeps plugin override
    shell.settings_mut().set_keep_sidebar_global(true);
    assert_eq!(
        shell
            .shell_settings()
            .resolve_chrome_colors(Some(CHAN_PLUGIN_ID))
            .bg_base,
        dark_bg
    );
    assert_eq!(
        shell
            .shell_settings()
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
    let container_id = shell
        .modify_focused_tab(scry_core::TabModifyOp::AddContainer {
            parent_id: None,
            title: "Research Folder".to_string(),
            select: false,
        })
        .0
        .expect("container");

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
    let t1_id = shell
        .modify_focused_tab(scry_core::TabModifyOp::AddTab {
            parent_id: Some(container_id),
            title: "/g/ - Thread 1001".to_string(),
            kind: ShellTabKind::View(
                PluginRoute::from_typed(CHAN_PLUGIN_ID, meta_1, &chan_route_1)
                    .expect("typed chan route 1"),
            ),
            force_private: false,
            select: false,
        })
        .0
        .expect("t1");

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
    let t2_id = shell
        .modify_focused_tab(scry_core::TabModifyOp::AddTab {
            parent_id: Some(container_id),
            title: "/g/ - Thread 1002".to_string(),
            kind: ShellTabKind::View(
                PluginRoute::from_typed(CHAN_PLUGIN_ID, meta_2, &chan_route_2)
                    .expect("typed chan route 2"),
            ),
            force_private: false,
            select: false,
        })
        .0
        .expect("t2");

    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &repo,
            false,
            t1_id,
            "g",
            1001,
            false,
            Ok(Thread {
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
                ..Default::default()
            }),
        ),
    );
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &repo,
            false,
            t2_id,
            "g",
            1002,
            false,
            Ok(Thread {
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
                ..Default::default()
            }),
        ),
    );

    // 1. Homogeneous Chan container defaults (`Auto`) to `PluginMerged` (`ContainerMergedView`)
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        container_id,
    )));
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(container_id))
            .map(|s| s.merged_posts().len()),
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
    let notes_child_id = shell
        .modify_focused_tab(scry_core::TabModifyOp::AddTab {
            parent_id: Some(container_id),
            title: "Welcome to scry Notes".to_string(),
            kind: ShellTabKind::View(
                PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta, &notes_route)
                    .expect("typed notes route"),
            ),
            force_private: false,
            select: false,
        })
        .0
        .expect("notes_child");

    // Verify chronological FeedItem interleaving across both plugins (`1002 @ t=300`, `welcome @ t=200`, `1001 @ t=100`)
    let (mut all_items, unprojected_tabs) = shell.router().collect_feed_items(
        shell.workspace(),
        shell.focused_tree().expect("tree"),
        container_id,
        shell.media_cache(),
        shell.shell_settings(),
        shell.profile().is_standalone,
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
            .focused_tree()
            .expect("tree")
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
    assert_eq!(
        shell.focused_tree().expect("tree").active_tab_id,
        Some(notes_child_id)
    );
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
    let notes_id = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("notes tab");

    // Disable NotesPlugin in `scry://settings/plugins`
    let _ = shell.apply_settings(|ctrl, _| ctrl.set_plugin_enabled(NOTES_PLUGIN_ID, false));
    assert!(!shell.shell_settings().is_plugin_enabled(NOTES_PLUGIN_ID));
    assert!(
        shell
            .focused_tree()
            .expect("tree")
            .nodes
            .contains_key(&notes_id),
        "Disabling a plugin must keep existing tabs non-destructively as dormant tabs"
    );

    // Dormant tab renders cleanly without panics
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(notes_id)));
    assert_shell_renders_headlessly(&shell).await;

    // While NotesPlugin is disabled, `notes://other` is unclaimed AND rejected by the external
    // launcher's strict http(s)-only scheme guard (preventing non-HTTP URI handler execution).
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://other".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    assert!(
        shell.external_urls_launched().is_empty(),
        "Non-HTTP unclaimed URI schemes must never be forwarded to the OS external launcher"
    );
    // An unclaimed `https://` URL still routes cleanly to the external launcher.
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://example.invalid/unclaimed".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(
        shell.external_urls_launched(),
        &["https://example.invalid/unclaimed".to_string()]
    );

    // Re-enabling via Dormant Tab's EnablePlugin button restores live plugin routing
    let _ = shell.update(ShellMessage::DefaultView(DefaultViewMessage::EnablePlugin(
        NOTES_PLUGIN_ID.to_string(),
    )));
    assert!(shell.shell_settings().is_plugin_enabled(NOTES_PLUGIN_ID));
    assert_shell_renders_headlessly(&shell).await;

    // Reorder plugin priority in settings and verify persistence to shell.json
    let _ = shell.apply_settings(|ctrl, router| {
        ctrl.move_plugin_priority(NOTES_PLUGIN_ID, true, router);
        SettingsOutcome::none()
    });
    let effective = shell
        .shell_settings()
        .effective_plugin_order(&[CHAN_PLUGIN_ID, NOTES_PLUGIN_ID]);
    assert_eq!(effective.first().map(String::as_str), Some(NOTES_PLUGIN_ID));

    let saved_json =
        std::fs::read_to_string(shell.profile().shell_settings_path()).expect("saved shell.json");
    let reloaded: ShellSettings = serde_json::from_str(&saved_json).expect("valid shell.json");
    let reloaded_order = reloaded.effective_plugin_order(&[CHAN_PLUGIN_ID, NOTES_PLUGIN_ID]);
    assert_eq!(
        reloaded_order.first().map(String::as_str),
        Some(NOTES_PLUGIN_ID)
    );
}

#[cfg(unix)]
#[tokio::test]
async fn test_single_instance_unix_ipc_window_privacy_targeting_and_unclaimed_loop_guard() {
    let sandbox = TestSandbox::new("ipc_and_loop_guard");
    let mut shell = create_multi_plugin_shell(&sandbox);
    let regular_win_id = iced::window::Id::unique();
    let _ = shell.update(ShellMessage::MainWindowOpened(regular_win_id));

    // Open a PrivateWindow and focus it so `focused_tree` currently holds the PrivateWindow!
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewPrivateWindow));
    assert!(
        shell.focused_tree().expect("tree").is_private_window,
        "Active window before IPC arrival should be the PrivateWindow"
    );

    // Test real Unix domain socket roundtrip for `send_external_open_if_running`
    let sock_path = sandbox.path().join("scry_test.sock");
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
        !shell.focused_tree().expect("tree").is_private_window,
        "IPC URL open without --private-window must target the last-focused non-private window"
    );
    assert_eq!(
        shell
            .focused_tree()
            .expect("tree")
            .get_active_tab()
            .and_then(|t| t.kind.canonical_uri()),
        Some("notes://welcome".to_string())
    );

    // Unclaimed URL from CLI/IPC with NO explicit fallback browser MUST open safe `scry://unclaimed` tab (no OS xdg-open loop!)
    assert!(shell.shell_settings().fallback_browser_command.is_none());
    let _ = shell.update(ShellMessage::ExternalOpen(ExternalOpenRequest {
        urls: vec!["https://unknown-site.example/article".to_string()],
        ..Default::default()
    }));
    assert!(
        shell.external_urls_launched().is_empty(),
        "CLI/IPC unclaimed URL without explicit fallback browser must NOT spawn OS default browser"
    );
    let active_route = match &shell
        .focused_tree()
        .expect("tree")
        .get_active_tab()
        .expect("active tab")
        .kind
    {
        ShellTabKind::View(r) => r.clone(),
        other => panic!("expected scry://unclaimed View tab, got {:?}", other),
    };
    assert_eq!(
        active_route.unclaimed_url(),
        Some("https://unknown-site.example/article")
    );
    assert_shell_renders_headlessly(&shell).await;

    // Once an explicit fallback browser binary is configured, CLI/IPC unclaimed URL routes to it directly
    shell.settings_mut().set_fallback_browser("firefox");
    let _ = shell.update(ShellMessage::ExternalOpen(ExternalOpenRequest {
        urls: vec!["https://second-unknown.example/".to_string()],
        ..Default::default()
    }));
    assert_eq!(
        shell.external_urls_launched(),
        &["https://second-unknown.example/".to_string()]
    );
}

#[test]
fn test_cli_subcommand_routing_standalone_vs_multi_plugin_and_isolated_rescan() {
    // 1. Standalone `scry-chan` mounts plugin subcommands at top level (including leading flags)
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

    // 2. Multi-plugin `scry` mounts plugin subcommands under `<plugin_id>`
    let multi_shot = parse_shell_cli_args(
        ["chan", "screenshot", "/g/110203754", "--width", "960"],
        None,
        &[(CHAN_PLUGIN_ID, CHAN_CLI_SUBCOMMANDS)],
    )
    .expect("parse scry chan screenshot");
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
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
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
    let main_wid = shell.primary_window_id().expect("main window id");

    // 1. Open notes://welcome in the main browser window
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://welcome".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let notes_tab_id = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("notes tab id");
    assert_eq!(shell.active_url_input(), "notes://welcome");

    // 2. Sidebar ⚙ Settings button opens standalone SettingsWindow without modifying tab_tree
    let tabs_before = shell.focused_tree().expect("tree").nodes.len();
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::HeaderAction(
        RouterHeaderAction::OpenSettings,
    )));
    assert!(shell.is_settings_window_open());
    let settings_wid = shell.settings_window_id().expect("settings window id");
    assert_eq!(shell.settings_window_section(), "appearance");
    assert_eq!(shell.focused_tree().expect("tree").nodes.len(), tabs_before);
    assert_eq!(
        shell.focused_tree().expect("tree").active_tab_id,
        Some(notes_tab_id)
    );
    assert_eq!(shell.window_title(settings_wid), "scry — Settings");
    assert_settings_window_renders_headlessly(&shell).await;

    // 3. Global Shell Theme isolation on SettingsWindow even when active plugin has PluginThemeOverride
    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.set_plugin_theme_override(NOTES_PLUGIN_ID, Some("yotsuba_b".to_string()))
    });
    assert_ne!(
        shell.theme(main_wid).seed().background,
        DARK_PALETTE.bg_base
    );
    assert_eq!(
        shell.theme(settings_wid).seed().background,
        DARK_PALETTE.bg_base,
        "SettingsWindow must always use Global Shell Theme regardless of PluginThemeOverride"
    );

    // 4. Entering scry://settings/privacy in URL bar opens an inline SettingsTab whose active
    //    section is completely independent from SettingsWindow!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "scry://settings/privacy".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let settings_tab_id = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("settings tab id");
    assert_ne!(settings_tab_id, notes_tab_id);
    assert_eq!(shell.active_url_input(), "scry://settings/privacy");
    assert_eq!(shell.settings_window_section(), "appearance");

    // Changing section in SettingsWindow does NOT touch inline SettingsTab
    shell.settings_mut().select_window_section("plugins");
    assert_eq!(shell.settings_window_section(), "plugins");
    assert_eq!(
        shell
            .focused_tree()
            .expect("tree")
            .get_node(settings_tab_id)
            .and_then(|n| n.kind.canonical_uri()),
        Some("scry://settings/privacy".to_string())
    );

    // Changing section in inline SettingsTab does NOT touch SettingsWindow
    let _ = shell.open_settings_tab(Some("keybindings"));
    assert_eq!(
        shell
            .focused_tree()
            .expect("tree")
            .get_node(settings_tab_id)
            .and_then(|n| n.kind.canonical_uri()),
        Some("scry://settings/keybindings".to_string())
    );
    assert_eq!(shell.settings_window_section(), "plugins");
    assert_shell_renders_headlessly(&shell).await;
    assert_settings_window_renders_headlessly(&shell).await;

    // 5. Resizing SettingsWindow persists dimensions (>= 560x420) to shell.json
    let _ = shell.update(ShellMessage::WindowResized {
        window_id: settings_wid,
        width: 960.0,
        height: 700.0,
    });
    assert_eq!(shell.shell_settings().settings_window_width, 960.0);
    assert_eq!(shell.shell_settings().settings_window_height, 700.0);
    let _ = shell.update(ShellMessage::WindowResized {
        window_id: settings_wid,
        width: 300.0,
        height: 200.0,
    });
    assert_eq!(shell.shell_settings().settings_window_width, 560.0);
    assert_eq!(shell.shell_settings().settings_window_height, 420.0);

    // 6. SettingsWindow-scoped keyboard shortcuts (only when window_id == Some(settings_wid))
    //    Ctrl+Tab -> "backup", Ctrl+Shift+Tab -> "plugins"
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(shell.settings_window_section(), "backup");
    assert_eq!(
        shell.focused_tree().expect("tree").active_tab_id,
        Some(settings_tab_id)
    );

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert_eq!(shell.settings_window_section(), "plugins");

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::PageDown, DomainKeyCode::PageDown).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(shell.settings_window_section(), "backup");

    // Escape while input is focused unfocuses input WITHOUT closing SettingsWindow
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: true,
    });
    assert!(shell.is_settings_window_open());

    // Second Escape with no focused input closes SettingsWindow, never enters closed_windows,
    // and remembers settings_window_section ("backup") when re-opened!
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(!shell.is_settings_window_open());
    assert!(shell.settings_window_id().is_none());
    assert!(shell.workspace().closed_windows().is_empty());

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    assert!(shell.is_settings_window_open());
    assert_eq!(shell.settings_window_section(), "backup");
    let settings_wid_2 = shell
        .settings_window_id()
        .expect("reopened settings window");

    // Ctrl+w while SettingsWindow is focused closes SettingsWindow immediately without closing browser tabs
    let tab_count_now = shell.focused_tree().expect("tree").nodes.len();
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid_2),
        input: KeyPressInput::char("w", DomainKeyCode::KeyW).with_ctrl(),
        is_input_focused: false,
    });
    assert!(!shell.is_settings_window_open());
    assert_eq!(
        shell.focused_tree().expect("tree").nodes.len(),
        tab_count_now
    );

    // In-app OpenSettingsSection link opens SettingsWindow at requested section
    let _ = shell.update(ShellMessage::DefaultView(
        DefaultViewMessage::OpenSettingsSection("backup".to_string()),
    ));
    assert!(shell.is_settings_window_open());
    assert_eq!(shell.settings_window_section(), "backup");

    // 7. SettingsBundle Export All Settings, Cross-Build Import All Settings, and Two-Step Reset All
    let chan_ctx = shell.profile().plugin_context(CHAN_PLUGIN_ID);
    std::fs::create_dir_all(&chan_ctx.plugin_data_dir).expect("chan data dir");
    let cookie_sentinel_path = chan_ctx.plugin_data_dir.join("cookies.json");
    std::fs::write(&cookie_sentinel_path, r#"{"4chan_pass":"secret_token"}"#)
        .expect("write cookie sentinel");
    let archive_dir = chan_ctx.plugin_data_dir.join("storage");
    std::fs::create_dir_all(&archive_dir).expect("create storage dir");
    let archive_sentinel_path = archive_dir.join("archive.db");
    std::fs::write(&archive_sentinel_path, b"SQLITE_SENTINEL").expect("write archive sentinel");

    // Customize Shell, NotesPlugin, and ChanPlugin settings
    let _ = shell.apply_settings(|ctrl, _| ctrl.set_global_theme("tomorrow"));
    shell.settings_mut().set_keep_sidebar_global(true);
    shell.settings_mut().set_fallback_browser("firefox");
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::SetDefaultAuthor("Ada Lovelace".to_string()),
    );
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::ToggleShowTimestamps(false),
    );
    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.step_ui_scale(0.4);
        scry_iced::SettingsOutcome::none()
    });
    if let Some(chan) = shell.plugin_mut::<ChanPlugin>(CHAN_PLUGIN_ID) {
        chan.settings.auto_update_interval_secs = 120;
        chan.settings.default_post_name = "Tripfag".to_string();
    }

    let backup_file = sandbox.path().join("exported-all-settings.json");
    shell
        .settings_mut()
        .set_backup_path_draft(backup_file.to_string_lossy().to_string());
    let _ = shell.apply_settings(|ctrl, router| ctrl.export_to_draft_path(router));
    assert!(
        backup_file.exists(),
        "ExportAllSettings must write backup JSON"
    );
    assert!(shell.settings_status().is_some_and(|s| s.is_success()));

    let raw_bundle_json = std::fs::read_to_string(&backup_file).expect("read exported bundle");
    assert!(
        !raw_bundle_json.contains("secret_token"),
        "Exported SettingsBundle must never include auth cookies"
    );
    let parsed_bundle = SettingsBundle::from_json_str(&raw_bundle_json).expect("valid bundle");
    assert_eq!(parsed_bundle.version, 1);
    assert!(parsed_bundle.plugins.contains_key(NOTES_PLUGIN_ID));
    assert!(parsed_bundle.plugins.contains_key(CHAN_PLUGIN_ID));

    // Cross-build import: import multi-plugin `scry` bundle into standalone `scry-chan` (only `chan` registered)
    let standalone_sandbox = TestSandbox::new("standalone_cross_import");
    let mut standalone_shell = create_standalone_chan_shell(&standalone_sandbox);
    let _ = standalone_shell.import_all_settings_from_path(&backup_file);
    assert_eq!(standalone_shell.shell_settings().theme, "tomorrow");
    assert_eq!(
        standalone_shell
            .shell_settings()
            .fallback_browser_command
            .as_deref(),
        Some("firefox")
    );
    let imported_chan = standalone_shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("standalone chan");
    assert!((standalone_shell.shell_settings().ui_scale - 1.4).abs() < 1e-4);
    assert_eq!(imported_chan.settings.auto_update_interval_secs, 120);
    assert_eq!(imported_chan.settings.default_post_name, "Tripfag");
    assert_eq!(
        imported_chan.settings.storage_directory,
        standalone_shell
            .profile()
            .plugin_context(CHAN_PLUGIN_ID)
            .plugin_data_dir
            .join("storage"),
        "Cross-profile import must bind default ChanPlugin storage_directory to target profile's data_dir/storage"
    );

    // Two-step Reset All Settings to Default inside multi-plugin `shell`
    shell
        .settings_mut()
        .request_reset(PendingSettingsReset::AllSettings);
    assert_eq!(
        shell.pending_settings_reset(),
        Some(&PendingSettingsReset::AllSettings)
    );
    assert_eq!(
        shell.shell_settings().theme,
        "tomorrow",
        "RequestResetAllSettings must wait for explicit confirmation before resetting"
    );
    assert_settings_window_renders_headlessly(&shell).await;

    // Escape cancels Reset All confirmation first without closing SettingsWindow!
    let settings_wid_3 = shell.settings_window_id().expect("settings window open");
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid_3),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(shell.pending_settings_reset().is_none());
    assert!(shell.is_settings_window_open());

    // Now request and confirm Reset All Settings to Default
    shell
        .settings_mut()
        .request_reset(PendingSettingsReset::AllSettings);
    let _ = shell.apply_settings(|ctrl, router| ctrl.confirm_pending_reset(router));
    assert!(shell.pending_settings_reset().is_none());
    assert_eq!(shell.shell_settings().theme, "dark");
    assert!(!shell.shell_settings().keep_sidebar_global_theme);
    assert!(shell.shell_settings().fallback_browser_command.is_none());
    let reset_notes = shell
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .expect("notes plugin");
    assert_eq!(reset_notes.settings.default_author, "Anonymous Author");
    assert!(reset_notes.settings.show_timestamps);
    let reset_chan = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan plugin");
    assert_eq!(reset_chan.settings.auto_update_interval_secs, 60);
    assert!((shell.shell_settings().ui_scale - 1.0).abs() < 1e-4);

    // Verify cookies.json, archive.db, and open tabs in tab_tree remain completely untouched!
    assert_eq!(
        std::fs::read_to_string(&cookie_sentinel_path).expect("cookie sentinel intact"),
        r#"{"4chan_pass":"secret_token"}"#
    );
    assert_eq!(
        std::fs::read(&archive_sentinel_path).expect("archive sentinel intact"),
        b"SQLITE_SENTINEL"
    );
    assert!(
        shell
            .focused_tree()
            .expect("tree")
            .nodes
            .contains_key(&notes_tab_id)
    );
    assert!(
        shell
            .focused_tree()
            .expect("tree")
            .nodes
            .contains_key(&settings_tab_id)
    );

    // Re-importing from backup_file restores customized settings back onto the reset shell!
    let _ = shell.apply_settings(|ctrl, router| ctrl.import_from_draft_path(router));
    assert_eq!(shell.shell_settings().theme, "tomorrow");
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
    assert!(!shell.is_settings_window_open());
    assert!(shell.settings_window_id().is_none());
}

#[tokio::test]
async fn test_code_review_regressions_ipc_socket_storage_dir_window_dims_keybinds_and_nonblocking_feed()
 {
    let sandbox = TestSandbox::new("code_review_regressions");

    // 1. `<runtime_dir>/<profile>/<app>-<toolkit>.sock` path & `--profile-dir` override & no-arg IPC forwarding
    let os_prof = ShellProfile::multi_plugin("scry", "scry").with_toolkit_id("iced");
    assert!(
        os_prof
            .runtime_socket_path
            .ends_with("scry/scry-iced.sock"),
        "Single-instance socket must live at <runtime_dir>/<profile>/scry-iced.sock, got {:?}",
        os_prof.runtime_socket_path
    );
    let custom_dir = sandbox.path().join("custom_profile");
    let custom_prof = os_prof.with_profile_dir(&custom_dir);
    assert_eq!(custom_prof.config_dir, custom_dir.join("config"));
    assert_eq!(custom_prof.data_dir, custom_dir.join("data"));
    assert_eq!(
        custom_prof.runtime_socket_path,
        custom_dir.join("run").join("scry").join("scry-iced.sock")
    );

    #[cfg(unix)]
    {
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
    }

    // 2. CLI `execute_plugin_cli` and GUI `ChanPlugin` share `plugins/chan/storage/archive.db`
    let mut shell = create_multi_plugin_shell(&sandbox);
    let main_wid = iced::window::Id::unique();
    let _ = shell.update(ShellMessage::MainWindowOpened(main_wid));

    let gui_storage_dir = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan plugin")
        .settings
        .storage_directory
        .clone();
    assert_eq!(
        gui_storage_dir,
        shell
            .profile()
            .plugin_context(CHAN_PLUGIN_ID)
            .plugin_data_dir
            .join("storage")
    );
    scry_plugin_chan::execute_plugin_cli(shell.profile(), "rescan", &[])
        .expect("CLI rescan into default profile storage");
    assert!(
        gui_storage_dir.join("archive.db").exists(),
        "CLI rescan and GUI ChanPlugin must share plugins/chan/storage/archive.db"
    );

    // 3. SettingsStatus::Error vs Success polarity & headless rendering
    let _ = shell.open_settings(Some("backup"));
    let missing_backup = sandbox.path().join("does-not-exist.json");
    let _ = shell.import_all_settings_from_path(&missing_backup);
    assert!(
        shell.settings_status().is_some_and(|s| s.is_error()),
        "Failed import must record SettingsStatus::Error"
    );
    assert_settings_window_renders_headlessly(&shell).await;

    // 4. Main browser window resize persists in ShellSettings and reloads on startup
    let _ = shell.update(ShellMessage::WindowResized {
        window_id: main_wid,
        width: 1440.0,
        height: 920.0,
    });
    assert_eq!(shell.shell_settings().window_width, 1440.0);
    assert_eq!(shell.shell_settings().window_height, 920.0);
    let reloaded_shell = create_multi_plugin_shell(&sandbox);
    assert_eq!(
        reloaded_shell.focused_window().expect("win").geometry.width,
        1440.0
    );
    assert_eq!(
        reloaded_shell
            .focused_window()
            .expect("win")
            .geometry
            .height,
        920.0
    );

    // 5. Exclusive keybind conflict removal within shell, shared stream, & plugin scopes
    shell
        .settings_mut()
        .set_shell_keybind("toggle_sidebar", "Ctrl+l");
    assert_eq!(
        shell
            .shell_settings()
            .shell_keybinds
            .get("focus_url_input"),
        Some(&Vec::<String>::new()),
        "Claiming Ctrl+l on toggle_sidebar must strip Ctrl+l from focus_url_input"
    );
    shell
        .settings_mut()
        .set_stream_keybind("open_composer", "g");
    assert_eq!(
        shell
            .shell_settings()
            .stream_keybinds
            .get("stream_top"),
        Some(&vec!["Home".to_string()]),
        "Claiming 'g' on open_composer in shared stream scope must strip 'g' from stream_top while preserving 'Home'"
    );
    let _ = shell.apply_settings(|ctrl, router| {
        ctrl.set_plugin_keybind(CHAN_PLUGIN_ID, "cycle_catalog_sort", "v", router);
        ctrl.set_plugin_keybind(NOTES_PLUGIN_ID, "toggle_scratchpad", "Alt+n", router);
        SettingsOutcome::none()
    });
    assert_eq!(
        shell
            .shell_settings()
            .plugin_keybinds
            .get(CHAN_PLUGIN_ID)
            .and_then(|m| m.get("toggle_gallery")),
        Some(&Vec::<String>::new()),
        "Claiming 'v' on cycle_catalog_sort must strip 'v' from toggle_gallery in chan scope"
    );
    assert_eq!(
        shell
            .shell_settings()
            .plugin_keybinds
            .get(NOTES_PLUGIN_ID)
            .and_then(|m| m.get("toggle_scratchpad")),
        Some(&vec!["Alt+n".to_string()]),
        "NotesPlugin Panel('quick_note') toggle_scratchpad override persists in notes scope without mutating chan's jump_to_new_posts"
    );
    assert!(
        !shell
            .shell_settings()
            .plugin_keybinds
            .get(CHAN_PLUGIN_ID)
            .is_some_and(|m| m.contains_key("jump_to_new_posts")),
        "Cross-plugin assignment in notes scope must never strip Alt+n from chan scope"
    );

    // 6. Non-blocking ChanPlugin::feed_items + Container Auto button + FeedItem thumbnail preview
    // Write a thread on disk WITHOUT loading it into `PluginTabStore`: `feed_items` must NOT do disk I/O!
    let store = scry_plugin_chan::model::archive_store::ArchiveStore::new(&gui_storage_dir);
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
    let mock_thread = Thread::new(vec![mock_op.clone()]);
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
    scry_plugin_chan::model::archive_store::ArchiveStore::write_atomic(&thumb_path, png_1x1)
        .expect("write 1x1 png");

    let folder_id = shell
        .modify_focused_tab(scry_core::TabModifyOp::AddContainer {
            parent_id: None,
            title: "Mixed Research".to_string(),
            select: false,
        })
        .0
        .expect("folder");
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
    let chan_tid = shell
        .modify_focused_tab(scry_core::TabModifyOp::AddTab {
            parent_id: Some(folder_id),
            title: "/g/ #99001".to_string(),
            kind: ShellTabKind::View(chan_route),
            force_private: false,
            select: false,
        })
        .0
        .expect("chan_tid");
    let notes_typed_route = NotesRoute {
        slug: "welcome".to_string(),
    };
    let notes_meta = shell
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .expect("notes plugin")
        .route_meta(&notes_typed_route);
    let note_route = PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta, &notes_typed_route)
        .expect("note route");
    let _note_tid = shell
        .modify_focused_tab(scry_core::TabModifyOp::AddTab {
            parent_id: Some(folder_id),
            title: "Welcome".to_string(),
            kind: ShellTabKind::View(note_route),
            force_private: false,
            select: false,
        })
        .0
        .expect("note_tid");

    // Before `PluginTabStore` is hydrated, `collect_feed_items` must NOT load `thread.json` from disk!
    let (items_before, _) = shell.router().collect_feed_items(
        shell.workspace(),
        shell.focused_tree().expect("tree"),
        folder_id,
        shell.media_cache(),
        shell.shell_settings(),
        shell.profile().is_standalone,
    );
    assert!(
        items_before.iter().all(|i| i.plugin_id != CHAN_PLUGIN_ID),
        "ChanPlugin::feed_items must never read thread.json synchronously from disk during view"
    );

    // Hydrate `chan_tid` via `PreparedThreadLoaded` (as async background fetch does) and verify thumbnail preview!
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(&repo, false, chan_tid, "g", 99001, false, Ok(mock_thread)),
    );
    let (items_after, _) = shell.router().collect_feed_items(
        shell.workspace(),
        shell.focused_tree().expect("tree"),
        folder_id,
        shell.media_cache(),
        shell.shell_settings(),
        shell.profile().is_standalone,
    );
    let chan_item = items_after
        .iter()
        .find(|i| i.plugin_id == CHAN_PLUGIN_ID)
        .expect("hydrated chan feed item");
    assert_eq!(
        chan_item
            .thumbnail_path
            .as_ref()
            .and_then(|k| k.as_disk_path()),
        Some(thumb_path.as_path())
    );

    // Switch container between FolderOverview and Auto via DefaultViewMessage and render UnifiedFeed + thumbnail!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        folder_id,
    )));
    let _ = shell.update(ShellMessage::DefaultView(
        DefaultViewMessage::SetContainerMode(folder_id, ContainerViewMode::FolderOverview),
    ));
    assert_eq!(
        shell
            .focused_tree()
            .expect("tree")
            .container_view_mode(folder_id),
        ContainerViewMode::FolderOverview
    );
    let _ = shell.update(ShellMessage::DefaultView(
        DefaultViewMessage::SetContainerMode(folder_id, ContainerViewMode::Auto),
    ));
    assert_eq!(
        shell
            .focused_tree()
            .expect("tree")
            .container_view_mode(folder_id),
        ContainerViewMode::Auto
    );
    assert_shell_renders_headlessly(&shell).await;
}

#[tokio::test]
async fn test_settings_window_5_chan_sections_scrollable_responsive_top_bar_and_inline_status() {
    let sandbox = TestSandbox::new("settings_5_sections_responsive");
    let mut shell = create_multi_plugin_shell(&sandbox);

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let settings_wid = shell.settings_window_id().expect("settings window id");

    // 1. Ordered sections include all 5 ChanPlugin sections + NotesPlugin section
    let summaries = shell
        .router()
        .settings_summaries(shell.shell_settings(), shell.profile().is_standalone);
    let ordered = scry_iced::ordered_settings_sections(
        shell.profile().is_standalone,
        &summaries,
    );
    assert_eq!(
        ordered,
        vec![
            "appearance",
            "media",
            "screenshots",
            "keybindings",
            "privacy",
            "plugins",
            "backup",
            "chan:general",
            "chan:auth",
            "chan:storage",
            "chan:external_archives",
            "chan:filters",
            "notes:general",
        ]
    );

    // 2. Plugin settings status notifications route cleanly into unified SettingsController footer
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Settings(SettingsMessage::SaveStorageDirectory),
    );
    assert!(
        shell.settings_status().is_some_and(|s| {
            s.is_success() && s.message().contains("Saved storage directory")
        }),
        "SaveStorageDirectory must route success status to unified SettingsController"
    );

    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Settings(SettingsMessage::ResetStorageDirectoryToDefault),
    );
    assert!(
        shell.settings_status().is_some_and(|s| {
            s.is_success() && s.message().contains("Reset storage directory to default")
        }),
        "ResetStorageDirectoryToDefault must replace previous status cleanly in unified SettingsController"
    );

    // 3. Headless layout across EVERY section at both narrow (< 680px top-bar collapse + < 520px
    //    single-column stacking + scrollable plugin panes) and wide (1040x720 left-rail) viewports
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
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
            shell.settings_mut().select_window_section(sec.clone());
            assert_eq!(shell.settings_window_section(), sec);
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

            // Also verify inline scry://settings/<sec> tab layout
            let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
                format!("scry://settings/{sec}"),
            )));
            let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
            if let Some(wid) = shell.focused_window_id() {
                let _ = shell.update(ShellMessage::WindowResized {
                    window_id: wid,
                    width: vp_w + 260.0,
                    height: vp_h,
                });
            }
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
    shell.settings_mut().select_window_section("appearance");

    // 1. Switching from Photon -> Custom seeds all 19 tokens from Photon's palette
    let _ = shell.apply_settings(|ctrl, _| ctrl.set_global_theme("photon"));
    assert!(shell.shell_settings().custom_colors.is_none());
    let _ = shell.apply_settings(|ctrl, _| ctrl.set_global_theme("custom"));
    assert_eq!(
        shell.shell_settings().custom_colors,
        Some(ThemePreset::Photon.colors()),
        "First switch to Custom must seed all 19 tokens from the previously active palette"
    );

    // 2. LoadPresetIntoGlobalCustom overwrites all 19 tokens into Custom
    let _ = shell.apply_settings(|ctrl, _| ctrl.load_preset_into_global_custom("yotsuba_b"));
    let yotsuba_b_colors = ThemePreset::YotsubaB.colors();
    assert_eq!(
        shell.shell_settings().custom_colors.as_ref(),
        Some(&yotsuba_b_colors)
    );

    // 3. Invalid draft hex keeps raw draft buffer while preserving last valid CustomColors token
    let _ = shell.apply_settings(|ctrl, _| ctrl.set_custom_color("accent", "#12"));
    assert_eq!(shell.settings().global_color_draft("accent"), Some("#12"));
    assert_eq!(
        shell
            .shell_settings()
            .custom_colors
            .as_ref()
            .map(|c| c.accent.as_str()),
        Some(yotsuba_b_colors.accent.as_str()),
        "Malformed hex draft must NOT overwrite last valid CustomColors token"
    );

    // Valid hex commits normalized #rrggbb and updates live global palette
    let _ = shell.apply_settings(|ctrl, _| ctrl.set_custom_color("accent", "ABCDEF"));
    assert_eq!(
        shell
            .shell_settings()
            .custom_colors
            .as_ref()
            .map(|c| c.accent.as_str()),
        Some("#abcdef")
    );
    assert_eq!(
        shell.global_palette().accent,
        scry_iced::hex_to_color("#abcdef").expect("hex color")
    );

    // 4. Per-plugin Custom theme override: Tomorrow -> Custom seeds Tomorrow, LoadPresetIntoPluginCustom,
    //    and SetPluginCustomColorField updates only that plugin's resolved palette
    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.set_plugin_theme_override(NOTES_PLUGIN_ID, Some("tomorrow".to_string()))
    });
    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.set_plugin_theme_override(NOTES_PLUGIN_ID, Some("custom".to_string()))
    });
    assert_eq!(
        shell
            .shell_settings()
            .plugin_themes
            .get(NOTES_PLUGIN_ID)
            .and_then(|ov| ov.custom_colors.as_ref()),
        Some(&ThemePreset::Tomorrow.colors())
    );

    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.load_preset_into_plugin_custom(NOTES_PLUGIN_ID, "catppuccin_mocha")
    });
    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.set_plugin_custom_color(NOTES_PLUGIN_ID, "bg_base", "#112233")
    });
    let global_bg = shell.global_palette().bg_base;
    let notes_bg = shell
        .content_palette_for_plugin(Some(NOTES_PLUGIN_ID))
        .bg_base;
    assert_eq!(
        notes_bg,
        scry_iced::hex_to_color("#112233").expect("hex color")
    );
    assert_ne!(
        notes_bg, global_bg,
        "Per-plugin Custom color edit must stay isolated from Global Shell Theme"
    );

    // Render Appearance with both Global Custom and Per-Plugin Custom expanded at narrow & wide sizes
    let settings_wid = shell.settings_window_id().expect("settings window");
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

    // 1. Even after mutating ChanPlugin's active keybinds in ShellSettings, ChanPlugin::keybind_specs()
    //    MUST still report factory default_keybinds() and populate category!
    let _ = shell.apply_settings(|ctrl, router| {
        ctrl.set_plugin_keybind(CHAN_PLUGIN_ID, "refresh_all_threads", "F9", router);
        SettingsOutcome::none()
    });
    {
        let chan = shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan plugin");
        let specs = chan.keybind_specs();
        let refresh_spec = specs
            .iter()
            .find(|s| s.action_id == "refresh_all_threads")
            .expect("refresh_all_threads spec");
        assert_eq!(
            refresh_spec.default_sequences,
            vec!["R".to_string()],
            "ChanPlugin::keybind_specs must expose factory defaults, not mutated active bindings"
        );
        assert!(
            refresh_spec.category.is_some(),
            "ChanPlugin::keybind_specs must populate category for grouped keybinding cards"
        );
    }

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let settings_wid = shell.settings_window_id().expect("settings window");
    shell.settings_mut().select_window_section("keybindings");

    // 2. Typing partial modifier "Ctrl+" keeps draft text without clobbering active binding;
    //    typing "Ctrl+t, " preserves trailing comma+space; "" unbinds cleanly to []
    shell.settings_mut().set_shell_keybind("new_tab", "Ctrl+");
    assert_eq!(
        shell.settings().shell_keybind_draft("new_tab"),
        Some("Ctrl+")
    );
    assert!(
        !shell.shell_settings().shell_keybinds.contains_key("new_tab"),
        "Partial invalid chord 'Ctrl+' must not overwrite active shell keybind"
    );

    shell
        .settings_mut()
        .set_shell_keybind("new_tab", "Ctrl+t, ");
    assert_eq!(
        shell.settings().shell_keybind_draft("new_tab"),
        Some("Ctrl+t, "),
        "Trailing comma+space must be preserved while typing a second chord"
    );
    shell
        .settings_mut()
        .set_shell_keybind("new_tab", "Ctrl+t, Alt+n");
    assert_eq!(
        shell.shell_settings().shell_keybinds.get("new_tab"),
        Some(&vec!["Ctrl+t".to_string(), "Alt+n".to_string()])
    );

    shell.settings_mut().set_shell_keybind("new_tab", "");
    assert_eq!(
        shell.shell_settings().shell_keybinds.get("new_tab"),
        Some(&Vec::<String>::new()),
        "Empty string must unbind action cleanly"
    );

    // 3. Plugin sequence draft preserves trailing space "z " before completing "z z"
    let _ = shell.apply_settings(|ctrl, router| {
        ctrl.set_plugin_keybind(NOTES_PLUGIN_ID, "scroll_top", "z ", router);
        SettingsOutcome::none()
    });
    assert_eq!(
        shell
            .settings()
            .plugin_keybind_draft(NOTES_PLUGIN_ID, "scroll_top"),
        Some("z ")
    );
    let _ = shell.apply_settings(|ctrl, router| {
        ctrl.set_plugin_keybind(NOTES_PLUGIN_ID, "scroll_top", "z z", router);
        SettingsOutcome::none()
    });
    assert_eq!(
        shell
            .shell_settings()
            .plugin_keybinds
            .get(NOTES_PLUGIN_ID)
            .and_then(|m| m.get("scroll_top")),
        Some(&vec!["z z".to_string()])
    );

    // 4. Chord search filter ("z z") renders headlessly
    shell.settings_mut().set_keybind_filter_query("z z");
    assert_settings_window_renders_headlessly(&shell).await;
    shell.settings_mut().set_keybind_filter_query(String::new());

    // 5. Per-section ResetAllShellKeybinds & ResetAllPluginKeybinds, plus top-level
    //    RequestResetAllKeybindings confirmation (Escape cancels first, Confirm resets all)
    shell.settings_mut().reset_all_shell_keybinds();
    assert!(shell.shell_settings().shell_keybinds.is_empty());

    shell
        .settings_mut()
        .set_shell_keybind("focus_url_input", "Alt+d");
    assert!(!shell.shell_settings().shell_keybinds.is_empty());

    shell
        .settings_mut()
        .request_reset(PendingSettingsReset::AllKeybindings);
    assert_eq!(
        shell.pending_settings_reset(),
        Some(&PendingSettingsReset::AllKeybindings)
    );

    // Escape cancels AllKeybindings confirmation without closing SettingsWindow
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(shell.pending_settings_reset().is_none());
    assert!(shell.is_settings_window_open());
    assert!(!shell.shell_settings().shell_keybinds.is_empty());

    // ConfirmPendingReset clears both shell_keybinds and plugin_keybinds
    shell
        .settings_mut()
        .request_reset(PendingSettingsReset::AllKeybindings);
    let _ = shell.apply_settings(|ctrl, router| ctrl.confirm_pending_reset(router));
    assert!(shell.pending_settings_reset().is_none());
    assert!(shell.shell_settings().shell_keybinds.is_empty());
    assert!(shell.shell_settings().plugin_keybinds.is_empty());
}

#[tokio::test]
async fn test_toolbar_per_plugin_reset_space_preserving_fallback_and_profile_folder_actions() {
    let sandbox = TestSandbox::new("settings_per_plugin_reset_and_folders");
    let mut shell = create_multi_plugin_shell(&sandbox);

    // Seed sentinels for cookies.json and archive.db
    let chan_ctx = shell.profile().plugin_context(CHAN_PLUGIN_ID);
    std::fs::create_dir_all(&chan_ctx.plugin_data_dir).expect("chan data dir");
    let cookie_path = chan_ctx.plugin_data_dir.join("cookies.json");
    std::fs::write(&cookie_path, "{\"cf_clearance\":\"keep_me\"}").expect("write cookies");
    let archive_db_path = chan_ctx.plugin_data_dir.join("archive.db");
    std::fs::write(&archive_db_path, b"sqlite_keep_me").expect("write archive sentinel");

    // Customize Global Shell, ChanPlugin, and NotesPlugin
    let _ = shell.apply_settings(|ctrl, _| ctrl.set_global_theme("tomorrow"));
    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.set_plugin_theme_override(CHAN_PLUGIN_ID, Some("photon".to_string()))
    });
    let _ = shell.apply_settings(|ctrl, router| {
        ctrl.set_plugin_keybind(CHAN_PLUGIN_ID, "refresh_view", "F5", router);
        SettingsOutcome::none()
    });
    {
        let chan = shell
            .plugin_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan plugin");
        chan.settings.auto_update_interval_secs = 90;
        chan.settings
            .save_to(&chan_ctx.config_file)
            .expect("save chan settings");
    }
    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.set_plugin_theme_override(NOTES_PLUGIN_ID, Some("yotsuba".to_string()))
    });
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::SetDefaultAuthor("Grace Hopper".to_string()),
    );

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let settings_wid = shell.settings_window_id().expect("settings window");
    shell
        .settings_mut()
        .select_window_section("chan:storage");
    let tab_count_before = shell.focused_tree().expect("tree").nodes.len();

    // 1. Toolbar RequestResetPluginSettings opens inline confirmation banner; Escape cancels first
    shell
        .settings_mut()
        .request_reset(PendingSettingsReset::PluginSettings {
            plugin_id: CHAN_PLUGIN_ID.to_string(),
            plugin_name: "Chan".to_string(),
        });
    assert_eq!(
        shell.pending_settings_reset(),
        Some(&PendingSettingsReset::PluginSettings {
            plugin_id: CHAN_PLUGIN_ID.to_string(),
            plugin_name: "Chan".to_string(),
        })
    );
    assert_settings_window_renders_headlessly(&shell).await;

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(settings_wid),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(shell.pending_settings_reset().is_none());
    assert!(shell.is_settings_window_open());

    // 2. Confirming Reset <Plugin> resets ONLY ChanPlugin (plugins/chan.json + plugin_themes["chan"]
    //    + plugin_keybinds["chan"]) while preserving NotesPlugin, Global Theme, cookies, archives, & tabs!
    shell
        .settings_mut()
        .request_reset(PendingSettingsReset::PluginSettings {
            plugin_id: CHAN_PLUGIN_ID.to_string(),
            plugin_name: "Chan".to_string(),
        });
    let _ = shell.apply_settings(|ctrl, router| ctrl.confirm_pending_reset(router));
    assert!(shell.pending_settings_reset().is_none());
    assert_eq!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .settings
            .auto_update_interval_secs,
        60
    );
    assert!(
        !shell
            .shell_settings()
            .plugin_themes
            .contains_key(CHAN_PLUGIN_ID)
    );
    assert!(
        !shell
            .shell_settings()
            .plugin_keybinds
            .contains_key(CHAN_PLUGIN_ID)
    );

    // NotesPlugin, Global Theme, cookies.json, archive.db, and open tabs remain untouched!
    assert_eq!(shell.shell_settings().theme, "tomorrow");
    assert_eq!(
        shell
            .shell_settings()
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
    assert_eq!(
        shell.focused_tree().expect("tree").nodes.len(),
        tab_count_before
    );

    // 3. Space-preserving Fallback External Browser Command draft while typing multi-flag command
    shell.settings_mut().set_fallback_browser("firefox ");
    assert_eq!(
        shell.fallback_browser_draft(),
        "firefox ",
        "Trailing space must be preserved in fallback_browser_draft while typing flags"
    );
    assert_eq!(
        shell.shell_settings().fallback_browser_command.as_deref(),
        Some("firefox")
    );
    shell
        .settings_mut()
        .set_fallback_browser("firefox --new-tab %u");
    assert_eq!(
        shell.shell_settings().fallback_browser_command.as_deref(),
        Some("firefox --new-tab %u")
    );

    // 4. Sandboxed OpenProfileConfigFolder & OpenProfileDataFolder record paths without spawning OS viewers
    shell
        .settings_mut()
        .open_profile_folder(ProfilePathKind::ConfigDir);
    shell
        .settings_mut()
        .open_profile_folder(ProfilePathKind::DataDir);
    assert_eq!(
        shell.opened_profile_folders(),
        &[
            shell.profile().config_dir.clone(),
            shell.profile().data_dir.clone(),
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

fn find_container_bounds_by_id(
    elem: &mut iced::Element<'_, ShellMessage>,
    tree: &mut Tree,
    renderer: &iced::Renderer,
    viewport_size: Size,
    target_id: &'static str,
) -> Option<iced::Rectangle> {
    struct FindContainerById {
        target: iced::widget::Id,
        found: Option<iced::Rectangle>,
    }

    impl iced::advanced::widget::Operation for FindContainerById {
        fn traverse(
            &mut self,
            operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation),
        ) {
            if self.found.is_none() {
                operate(self);
            }
        }

        fn container(
            &mut self,
            id: Option<&iced::widget::Id>,
            bounds: iced::Rectangle,
            _viewport: &iced::Rectangle,
        ) {
            if self.found.is_none() && id == Some(&self.target) {
                self.found = Some(bounds);
            }
        }
    }

    let mut op = FindContainerById {
        target: iced::widget::Id::new(target_id),
        found: None,
    };
    let viewport = iced::Rectangle::with_size(viewport_size);
    elem.operate(
        tree,
        iced::advanced::Layout::new(tree.size),
        &viewport,
        renderer,
        &mut op,
    );
    op.found
}

#[tokio::test]
async fn test_settings_zero_collisions_shell_close_overlay_editable_profile_paths_and_footer_no_shift()
 {
    let sandbox = TestSandbox::new("settings_zero_collisions_paths_footer");
    let mut shell = create_multi_plugin_shell(&sandbox);

    // 1. Out-of-the-box: zero keybind collisions in both multi-plugin scry and standalone scry-chan,
    //    and ChanPlugin no longer exposes a duplicate `close_overlay` plugin keybind.
    let initial_collisions = shell.router().keybind_collisions(
        shell.compiled_keybinds(),
        shell.shell_settings(),
        shell.profile().is_standalone,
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
            .router()
            .keybind_collisions(
                standalone_shell.compiled_keybinds(),
                standalone_shell.shell_settings(),
                standalone_shell.profile().is_standalone,
            )
            .is_empty(),
        "Standalone scry-chan factory defaults must have 0 keybind collisions"
    );

    // Introduce an intentional collision, then verify Reset All Keybindings restores 0 collisions!
    let _ = shell.apply_settings(|ctrl, router| {
        ctrl.set_plugin_keybind(CHAN_PLUGIN_ID, "refresh_view", "Ctrl+t", router);
        SettingsOutcome::none()
    });
    assert_eq!(
        shell
            .router()
            .keybind_collisions(
                shell.compiled_keybinds(),
                shell.shell_settings(),
                shell.profile().is_standalone,
            )
            .len(),
        1
    );
    shell
        .settings_mut()
        .request_reset(PendingSettingsReset::AllKeybindings);
    let _ = shell.apply_settings(|ctrl, router| ctrl.confirm_pending_reset(router));
    assert!(
        shell
            .router()
            .keybind_collisions(
                shell.compiled_keybinds(),
                shell.shell_settings(),
                shell.profile().is_standalone,
            )
            .is_empty(),
        "Reset All Keybindings must leave 0 collisions"
    );

    // 2. Shell `CloseOverlay` (`Escape` and custom rebound chord) drives `ViewPlugin::on_input(CloseOverlay)`
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/g/thread/77777".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let thread_tab_id = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("thread tab");
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: shell.primary_window_id(),
        input: KeyPressInput::char("a", DomainKeyCode::KeyA),
        is_input_focused: false,
    });
    {
        let tabs = shell
            .plugin_tabs_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan tabs");
        let st = tabs.entry_or_default(thread_tab_id, false);
        st.set_media_expanded_at_path(&[77777], true);
    }
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, thread_tab_id)
            .is_some_and(|p| p.is_open)
    );

    // Pressing Escape even while focused inside Quick Reply closes Quick Reply first, leaving expanded_media
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: shell.primary_window_id(),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: true,
    });
    {
        let tabs = shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan tabs");
        let st = tabs.get(thread_tab_id).expect("state");
        assert!(!st.draft().is_open, "Shell Escape must close Quick Reply");
        assert!(
            !shell
                .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, thread_tab_id)
                .is_some_and(|p| p.is_open),
            "DockablePanel quick_reply must also close on Escape"
        );
        assert!(
            st.is_media_path_expanded(&[77777]),
            "Closing Quick Reply must not clear expanded media simultaneously"
        );
    }

    // Pressing Escape while focused in URL bar (with Quick Reply closed) unfocuses input without clearing expanded_media
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: shell.primary_window_id(),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: true,
    });
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan tabs")
            .get(thread_tab_id)
            .expect("state")
            .is_media_path_expanded(&[77777])
    );

    // Rebind ShellCommand::CloseOverlay to Alt+Escape and trigger it unfocused -> clears expanded_media!
    shell
        .settings_mut()
        .set_shell_keybind("close_overlay", "Alt+Escape");
    let mut alt_esc = KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape);
    alt_esc.alt = true;
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: shell.primary_window_id(),
        input: alt_esc,
        is_input_focused: false,
    });
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan tabs")
            .get(thread_tab_id)
            .expect("state")
            .is_media_expansion_empty(),
        "ShellCommand::CloseOverlay must clear expanded media via ViewPlugin CloseOverlay"
    );

    // 3. Keybindings section header (`Reset All Keybindings`) never overflows at ANY width (380px..1040px),
    //    and status footer notifications never push settings content vertically!
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let settings_wid = shell.settings_window_id().expect("settings wid");
    shell.settings_mut().select_window_section("keybindings");

    for &vp_w in &[
        380.0_f32, 480.0, 540.0, 620.0, 680.0, 740.0, 820.0, 880.0, 1040.0,
    ] {
        let _ = shell.update(ShellMessage::WindowResized {
            window_id: settings_wid,
            width: vp_w,
            height: 640.0,
        });
        let effective_vp = Size::new(
            shell.shell_settings().settings_window_width,
            shell.shell_settings().settings_window_height,
        );
        let mut elem = shell.view_settings_window();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        let limits = layout::Limits::new(Size::ZERO, effective_vp);
        elem.layout(&mut tree, &renderer, &limits);
        assert_all_descendant_bounds_within_width(
            &tree,
            0.0,
            effective_vp.width,
            &format!("settings_window@{vp_w}px"),
        );
        let detail_bounds = find_container_bounds_by_id(
            &mut elem,
            &mut tree,
            &renderer,
            effective_vp,
            SETTINGS_DETAIL_PANE_ID,
        )
        .expect("settings detail pane bounds");
        assert!(
            detail_bounds.x >= -1.0
                && detail_bounds.x + detail_bounds.width <= effective_vp.width + 1.5,
            "SETTINGS_DETAIL_PANE_ID overflowed {effective_vp:?}: {detail_bounds:?}"
        );
    }

    // Measure `chan:storage` layout BEFORE and AFTER `SaveStorageDirectory` -> zero vertical shift!
    let _ = shell.update(ShellMessage::WindowResized {
        window_id: settings_wid,
        width: 880.0,
        height: 640.0,
    });
    shell.settings_mut().select_window_section("chan:storage");
    shell.settings_mut().dismiss_status();
    assert!(shell.settings_status().is_none());

    let (detail_before, footer_before) = {
        let vp = Size::new(880.0, 640.0);
        let mut elem = shell.view_settings_window();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, vp));
        let detail = find_container_bounds_by_id(
            &mut elem,
            &mut tree,
            &renderer,
            vp,
            SETTINGS_DETAIL_PANE_ID,
        )
        .expect("detail pane before");
        let footer = find_container_bounds_by_id(
            &mut elem,
            &mut tree,
            &renderer,
            vp,
            SETTINGS_STATUS_FOOTER_ID,
        )
        .expect("status footer before");
        (detail, footer)
    };

    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Settings(SettingsMessage::SaveStorageDirectory),
    );
    assert!(
        shell
            .settings_status()
            .is_some_and(|s| s.is_success() && s.message().contains("Saved")),
        "Plugin Save Path notification must route to persistent bottom SettingsStatus footer"
    );

    let (detail_after, footer_after) = {
        let vp = Size::new(880.0, 640.0);
        let mut elem = shell.view_settings_window();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, vp));
        let detail = find_container_bounds_by_id(
            &mut elem,
            &mut tree,
            &renderer,
            vp,
            SETTINGS_DETAIL_PANE_ID,
        )
        .expect("detail pane after");
        let footer = find_container_bounds_by_id(
            &mut elem,
            &mut tree,
            &renderer,
            vp,
            SETTINGS_STATUS_FOOTER_ID,
        )
        .expect("status footer after");
        (detail, footer)
    };
    assert_eq!(
        (detail_before, footer_before),
        (detail_after, footer_after),
        "Saving a path must display in the fixed-height footer without shifting settings layout"
    );

    // 4. Editable Active Profile Paths (Config Dir, Data Dir, Session File) + cold restart reload + Reset
    let reloc_cfg = sandbox.path().join("custom_cfg");
    let reloc_data = sandbox.path().join("custom_data");
    let reloc_sess = sandbox.path().join("custom_sessions").join("my_tabs.json");

    shell.settings_mut().set_profile_path_draft(
        ProfilePathKind::ConfigDir,
        reloc_cfg.to_string_lossy().to_string(),
    );
    let _ = shell.apply_settings(|ctrl, _| ctrl.save_profile_path_draft(ProfilePathKind::ConfigDir));
    shell.settings_mut().set_profile_path_draft(
        ProfilePathKind::DataDir,
        reloc_data.to_string_lossy().to_string(),
    );
    let _ = shell.apply_settings(|ctrl, _| ctrl.save_profile_path_draft(ProfilePathKind::DataDir));
    shell.settings_mut().set_profile_path_draft(
        ProfilePathKind::SessionFile,
        reloc_sess.to_string_lossy().to_string(),
    );
    let _ =
        shell.apply_settings(|ctrl, _| ctrl.save_profile_path_draft(ProfilePathKind::SessionFile));

    assert_eq!(shell.profile().config_dir, reloc_cfg);
    assert_eq!(shell.profile().data_dir, reloc_data);
    assert_eq!(shell.profile().session_file_path(), reloc_sess);
    assert!(reloc_cfg.join("shell.json").is_file());
    assert!(shell.profile().bootstrap_shell_settings_path().is_file());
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
    assert_eq!(cold_shell.profile().config_dir, reloc_cfg);
    assert_eq!(cold_shell.profile().data_dir, reloc_data);
    assert_eq!(cold_shell.profile().session_file_path(), reloc_sess);

    // Resetting each profile path restores factory defaults
    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.relocate_profile_path(ProfilePathKind::ConfigDir, None)
    });
    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.relocate_profile_path(ProfilePathKind::DataDir, None)
    });
    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.relocate_profile_path(ProfilePathKind::SessionFile, None)
    });
    assert_eq!(shell.profile().config_dir, shell.profile().default_config_dir);
    assert_eq!(shell.profile().data_dir, shell.profile().default_data_dir);
    assert_eq!(
        shell.profile().session_file_path(),
        shell.profile().default_session_file_path()
    );
}

#[tokio::test]
async fn test_plugin_tab_store_route_replacement_undo_restore_and_private_purge_across_plugins() {
    let sandbox = TestSandbox::new("plugin_tab_store_lifecycle");
    let mut shell = create_multi_plugin_shell(&sandbox);
    let _ = shell.ensure_main_window_opened();

    // 1. NotesPlugin: same-route re-activation preserves draft vs in-place route replacement resets draft
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://welcome".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let notes_tab_id = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("notes tab");

    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::DraftChanged(notes_tab_id, "Unsaved welcome draft".to_string()),
    );
    assert_eq!(
        shell
            .plugin_tabs::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|t| t.get(notes_tab_id))
            .map(|s: &NoteTabState| s.draft.as_str()),
        Some("Unsaved welcome draft")
    );

    // Open a ChanPlugin thread tab and advance focused_idx to 1
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewTab));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "/g/thread/5001".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let chan_tab_id = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("chan tab");
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &repo,
            false,
            chan_tab_id,
            "g",
            5001,
            false,
            Ok(Thread {
                posts: vec![
                    Post {
                        no: 5001,
                        resto: 0,
                        com: Some("OP 5001".to_string()),
                        ..Default::default()
                    },
                    Post {
                        no: 5002,
                        resto: 5001,
                        com: Some("Reply 5002".to_string()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
        ),
    );
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tab_id))
            .map(|s| s.focused_idx()),
        Some(1)
    );

    // Same-route re-activation (switching between notes_tab_id and chan_tab_id) MUST preserve both states!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        notes_tab_id,
    )));
    assert_eq!(
        shell
            .plugin_tabs::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|t| t.get(notes_tab_id))
            .map(|s| s.draft.as_str()),
        Some("Unsaved welcome draft")
    );
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        chan_tab_id,
    )));
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tab_id))
            .map(|s| s.focused_idx()),
        Some(1)
    );

    // In-place route replacement on NotesPlugin (`OpenSlugInPlace` -> `NavAction::ReplaceActive`) resets `NoteTabState`!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        notes_tab_id,
    )));
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::OpenSlugInPlace("architecture".to_string()),
    );
    assert_eq!(
        shell.focused_tree().expect("tree").active_tab_id,
        Some(notes_tab_id)
    );
    let replaced_note_state = shell
        .plugin_tabs::<NotesPlugin>(NOTES_PLUGIN_ID)
        .and_then(|t| t.get(notes_tab_id))
        .expect("replaced note state");
    let replaced_note_route: NotesRoute = shell
        .workspace()
        .get_tab(notes_tab_id)
        .and_then(|n| n.kind.as_view())
        .and_then(|r| r.decode_payload())
        .expect("decoded NotesRoute");
    assert_eq!(replaced_note_route.slug, "architecture");
    assert!(
        replaced_note_state.draft.is_empty(),
        "In-place route replacement must reset NoteTabState draft"
    );

    // In-place route replacement on ChanPlugin (via `RouteUpdated` / board page change) resets `TabSession`!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        chan_tab_id,
    )));
    let new_chan_route = ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 9999,
        title: "/g/ - #9999".to_string(),
        site: "4chan".to_string(),
    };
    let new_meta = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .route_meta(&new_chan_route);
    let _ = shell.modify_focused_tab(scry_core::TabModifyOp::UpdateRouteInPlace {
        tab_id: chan_tab_id,
        title: Some("/g/ - #9999".to_string()),
        kind: ShellTabKind::View(
            PluginRoute::from_typed(CHAN_PLUGIN_ID, new_meta, &new_chan_route).expect("encoded"),
        ),
        record_history: true,
    });
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tab_id))
            .map(|s| s.focused_idx()),
        Some(0),
        "In-place route replacement on ChanPlugin tab must reset TabSession focused_idx to 0"
    );

    // 2. Closed-tab & closed-window undo restore across both plugins
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        notes_tab_id,
    )));
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::DraftChanged(notes_tab_id, "Restorable draft".to_string()),
    );
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::CloseActiveTab));
    assert!(
        shell
            .plugin_tabs::<NotesPlugin>(NOTES_PLUGIN_ID)
            .is_some_and(|t| !t.contains_live(notes_tab_id) && t.contains_stashed(notes_tab_id))
    );
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ReopenClosedTab));
    assert_eq!(
        shell
            .plugin_tabs::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|t| t.get(notes_tab_id))
            .map(|s| s.draft.as_str()),
        Some("Restorable draft"),
        "ReopenClosedTab must restore stashed NoteTabState"
    );

    // Secondary window undo (`NewWindow` -> close window -> `ReopenClosedWindow`) restores tab states
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewWindow));
    assert_eq!(shell.window_ids().len(), 2);
    let sec_wid = shell.focused_window_id().expect("secondary window id");
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://sec-win-note".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let sec_note_tid = shell
        .focused_tree()
        .expect("sec tree")
        .active_tab_id
        .expect("sec note tid");
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::DraftChanged(sec_note_tid, "Window stash draft".to_string()),
    );
    let _ = shell.update(ShellMessage::WindowCloseRequested(sec_wid));
    assert_eq!(shell.window_ids().len(), 1);
    assert!(
        shell
            .plugin_tabs::<NotesPlugin>(NOTES_PLUGIN_ID)
            .is_some_and(|t| t.contains_stashed(sec_note_tid))
    );
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ReopenClosedWindow));
    assert_eq!(shell.window_ids().len(), 2);
    assert_eq!(
        shell
            .plugin_tabs::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|t| t.get(sec_note_tid))
            .map(|s| s.draft.as_str()),
        Some("Window stash draft"),
        "ReopenClosedWindow must restore stashed PluginTabStore entries for all tabs in the window"
    );

    // 3. Private-teardown purge across both ChanPlugin and NotesPlugin
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewPrivateWindow));
    assert!(shell.focused_tree().expect("priv tree").is_private_window);
    let priv_wid = shell.focused_window_id().expect("private window id");

    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://secret-research".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let priv_note_tid = shell
        .focused_tree()
        .expect("priv tree")
        .active_tab_id
        .expect("priv note tid");
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::DraftChanged(priv_note_tid, "Top secret paragraph".to_string()),
    );
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::AppendParagraph(priv_note_tid),
    );
    assert!(
        shell
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .is_some_and(|n| n.private_notes.contains_key("secret-research"))
    );

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewTab));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "/g/thread/8888".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let priv_chan_tid = shell
        .focused_tree()
        .expect("priv tree")
        .active_tab_id
        .expect("priv chan tid");
    // Stash priv_chan_tid while private window is still open -> stays in private stash until last private context closes
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::CloseActiveTab));
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .is_some_and(|t| t.contains_stashed(priv_chan_tid))
    );

    // Close the last private window -> purges ALL live and stashed private PluginTabStore state & private_notes!
    let _ = shell.update(ShellMessage::WindowCloseRequested(priv_wid));
    let chan_store = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan store");
    assert!(
        !chan_store.contains_live(priv_chan_tid) && !chan_store.contains_stashed(priv_chan_tid),
        "All private ChanPlugin tab states must be purged when last private window closes"
    );
    let notes_store = shell
        .plugin_tabs::<NotesPlugin>(NOTES_PLUGIN_ID)
        .expect("notes store");
    assert!(
        !notes_store.contains_live(priv_note_tid) && !notes_store.contains_stashed(priv_note_tid),
        "All private NotesPlugin tab states must be purged when last private window closes"
    );
    assert!(
        shell
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .is_some_and(|n| n.private_notes.is_empty()),
        "NotesPlugin::private_notes must be wiped on AllPrivateClosed"
    );
}

#[tokio::test]
async fn test_dockable_panels_pin_collapse_escape_detach_and_prefs_persistence() {
    let sandbox = TestSandbox::new("dockable_panels_lifecycle");
    let mut shell = create_multi_plugin_shell(&sandbox);
    let _ = shell.ensure_main_window_opened();

    // Open a ChanPlugin thread tab (tab_a) and a NotesPlugin tab (tab_b)
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "/g/thread/4242".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let chan_tab = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("chan tab");

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewTab));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://welcome".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let notes_tab = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("notes tab");

    // 1. ChanPlugin `"quick_reply"`: tab-scoped open ('a'), hide on tab switch & reappear intact, collapse, Escape dismiss
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(chan_tab)));
    let qr_id = DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, chan_tab);

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("a", DomainKeyCode::KeyA),
        is_input_focused: false,
    });
    let qr_state = shell
        .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, chan_tab)
        .expect("quick_reply state");
    assert!(qr_state.is_open && !qr_state.is_detached && !qr_state.is_collapsed);
    assert!(shell.is_panel_open(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY));
    assert_shell_renders_headlessly(&shell).await;

    // Switching to notes_tab hides chan_tab's docked panel without closing its tab-scoped state
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(notes_tab)));
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, chan_tab)
            .is_some_and(|p| p.is_open),
        "Tab-scoped quick_reply panel state stays preserved on chan_tab while viewing notes_tab"
    );
    assert_shell_renders_headlessly(&shell).await;

    // Switch back to chan_tab: collapse (`ToggleCollapse`) reduces effective_height to DOCKABLE_COLLAPSED_HEIGHT and renders cleanly
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(chan_tab)));
    let _ = shell.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: qr_id.clone(),
        action: DockablePanelAction::ToggleCollapse,
    });
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, chan_tab)
            .is_some_and(|p| {
                p.is_collapsed && (p.effective_height() - DOCKABLE_COLLAPSED_HEIGHT).abs() < 0.1
            })
    );
    assert_shell_renders_headlessly(&shell).await;
    let _ = shell.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: qr_id.clone(),
        action: DockablePanelAction::ToggleCollapse,
    });

    // Dismiss docked quick_reply on chan_tab via Escape (`CloseOverlay`)
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(
        !shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, chan_tab)
            .is_some_and(|p| p.is_open)
    );
    assert!(
        !shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tab))
            .is_some_and(|s| s.draft().is_open),
        "Closing docked quick_reply via Escape must notify ChanPlugin::PanelClosed"
    );

    // 2. NotesPlugin `"quick_note"`: toggle open ('q'), collapse, detach into OS window, resize, always-on-top, dock, and persist prefs
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(notes_tab)));
    let qn_id = DockablePanelId::new(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY);

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("q", DomainKeyCode::KeyQ),
        is_input_focused: false,
    });
    assert!(shell.is_panel_open(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY));
    assert!(
        shell
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .is_some_and(|n| {
                n.sidebar_header_actions(shell.plugin_header_context(NOTES_PLUGIN_ID))[0].is_active
            })
    );
    assert!(
        shell
            .dockable_panel(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY)
            .is_some_and(|p| p.is_open && !p.is_detached)
    );
    assert_shell_renders_headlessly(&shell).await;

    // Detach (`ToggleDetach`) opens a standalone panel window and renders via `view_window`
    let _ = shell.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: qn_id.clone(),
        action: DockablePanelAction::ToggleDetach,
    });
    let det_wid = shell
        .dockable_panel(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY)
        .and_then(|p| p.detached_window_id)
        .expect("detached quick_note window id");
    assert_window_renders_headlessly(&shell, det_wid).await;

    // ToggleAlwaysOnTop + WindowResized on detached window persist into `shell.json` `dockable_panels`
    let _ = shell.update(ShellMessage::DockablePanel {
        window_id: Some(det_wid),
        panel_id: qn_id.clone(),
        action: DockablePanelAction::ToggleAlwaysOnTop,
    });
    let _ = shell.update(ShellMessage::WindowResized {
        window_id: det_wid,
        width: 510.0,
        height: 430.0,
    });
    let _ = shell.update(ShellMessage::WindowPositionUpdated {
        window_id: det_wid,
        position: Some(iced::Point::new(320.0, 140.0)),
    });
    assert_eq!(
        shell
            .shell_settings()
            .dockable_panels
            .get("notes:quick_note"),
        Some(&DockablePanelPrefs {
            width: 510.0,
            height: 430.0,
            detached: true,
            always_on_top: true,
            x: None,
            y: None,
            detached_x: Some(320.0),
            detached_y: Some(140.0),
        })
    );

    // Reloading shell from disk restores `DockablePanelPrefs` from `shell.json`
    let saved_shell_json =
        std::fs::read_to_string(shell.profile().shell_settings_path()).expect("read shell.json");
    let reloaded_settings: ShellSettings =
        serde_json::from_str(&saved_shell_json).expect("parse shell.json");
    assert_eq!(
        reloaded_settings.dockable_panels.get("notes:quick_note"),
        Some(&DockablePanelPrefs {
            width: 510.0,
            height: 430.0,
            detached: true,
            always_on_top: true,
            x: None,
            y: None,
            detached_x: Some(320.0),
            detached_y: Some(140.0),
        })
    );

    // Docking back (`ToggleDetach` again) closes detached window and renders inline in main window
    let _ = shell.update(ShellMessage::DockablePanel {
        window_id: Some(det_wid),
        panel_id: qn_id.clone(),
        action: DockablePanelAction::ToggleDetach,
    });
    let docked_again = shell
        .dockable_panel(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY)
        .expect("quick_note state");
    assert!(docked_again.is_open && !docked_again.is_detached);
    assert!(docked_again.detached_window_id.is_none());
    assert_shell_renders_headlessly(&shell).await;

    // Escape dismisses docked quick_note and resets `NotesPlugin::is_scratchpad_open`
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(
        !shell
            .dockable_panel(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY)
            .is_some_and(|p| p.is_open)
    );
    assert!(!shell.is_panel_open(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY));
    assert!(
        shell
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .is_some_and(|n| {
                !n.sidebar_header_actions(shell.plugin_header_context(NOTES_PLUGIN_ID))[0].is_active
            })
    );
}

#[test]
fn test_dynamic_cli_help_and_effective_theme_screenshot_rendering() {
    let sandbox = TestSandbox::new("dynamic_help_and_theme_screenshot");

    // 1. Dynamic `--help`: standalone `scry-chan` mounts subcommands at top level vs multi-plugin `scry <plugin_id> <subcommand>`
    let standalone_shell = create_standalone_chan_shell(&sandbox);
    let standalone_help = standalone_shell
        .router()
        .format_help(standalone_shell.profile());
    assert!(standalone_help.contains("scry-chan [OPTIONS] [URL...]"));
    assert!(standalone_help.contains("scry-chan <SUBCOMMAND> [ARGS...]"));
    assert!(standalone_help.contains("\nSUBCOMMANDS:\n"));
    assert!(!standalone_help.contains("PLUGIN SUBCOMMANDS:"));
    assert!(standalone_help.contains("scry-chan download "));
    assert!(standalone_help.contains("scry-chan screenshot "));
    assert!(standalone_help.contains("scry-chan rescan"));
    assert!(standalone_help.contains("scry-chan rebuild-db"));

    let multi_sandbox = TestSandbox::new("multi_dynamic_help");
    let multi_shell = create_multi_plugin_shell(&multi_sandbox);
    let multi_help = multi_shell.router().format_help(multi_shell.profile());
    assert!(multi_help.contains("scry [OPTIONS] [URL...]"));
    assert!(multi_help.contains("scry <PLUGIN_ID> <SUBCOMMAND> [ARGS...]"));
    assert!(multi_help.contains("\nPLUGIN SUBCOMMANDS:\n"));
    assert!(multi_help.contains("scry chan download "));
    assert!(multi_help.contains("scry chan screenshot "));
    assert!(multi_help.contains("scry chan rescan"));
    assert!(multi_help.contains("scry chan rebuild-db"));

    // 2. Theme-aware `PluginContext::effective_theme` CLI `screenshot` rendering (Dark vs Light pixel comparison)
    let profile = multi_shell.profile().clone();
    let storage_dir = profile
        .plugin_context(CHAN_PLUGIN_ID)
        .default_data_subdir("storage");
    std::fs::create_dir_all(&storage_dir).expect("create storage dir");

    let store = scry_plugin_chan::model::archive_store::ArchiveStore::new(&storage_dir);
    let seeded_thread = Thread {
        posts: vec![
            Post {
                no: 314159,
                resto: 0,
                time: 1_710_100_000,
                now: Some("03/10/24(Sun)15:46:40".to_string()),
                name: "Anonymous".to_string(),
                sub: Some("Theme-Aware Screenshot Test".to_string()),
                com: Some(
                    "Rendering identical archived posts under Dark vs Light ThemePreset.".to_string(),
                ),
                ..Default::default()
            },
            Post {
                no: 314160,
                resto: 314159,
                time: 1_710_100_060,
                now: Some("03/10/24(Sun)15:47:40".to_string()),
                name: "Anonymous".to_string(),
                com: Some(
                    "<a href=\"#p314159\" class=\"quotelink\">&gt;&gt;314159</a><br><span class=\"quote\">&gt;greentext line</span>"
                        .to_string(),
                ),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    store.save_thread("g", 314159, &seeded_thread);

    let dark_settings = ShellSettings {
        theme: "dark".to_string(),
        ..ShellSettings::default()
    };
    let mut light_settings = ShellSettings {
        theme: "dark".to_string(),
        ..ShellSettings::default()
    };
    light_settings.plugin_themes.insert(
        CHAN_PLUGIN_ID.to_string(),
        PluginThemeOverride::preset(ThemePreset::Light),
    );

    let dark_ctx = profile.plugin_context_for(CHAN_PLUGIN_ID, &dark_settings);
    let light_ctx = profile.plugin_context_for(CHAN_PLUGIN_ID, &light_settings);
    assert_eq!(dark_ctx.effective_theme, ThemePreset::Dark.colors());
    assert_eq!(light_ctx.effective_theme, ThemePreset::Light.colors());

    let dark_png = multi_sandbox.path().join("shot_dark.png");
    let light_png = multi_sandbox.path().join("shot_light.png");

    execute_cli_with_context(
        &dark_ctx,
        "screenshot",
        &[
            "/g/314159".to_string(),
            "--width".to_string(),
            "640".to_string(),
            "-o".to_string(),
            dark_png.to_string_lossy().to_string(),
        ],
    )
    .expect("render dark CLI screenshot");

    execute_cli_with_context(
        &light_ctx,
        "screenshot",
        &[
            "/g/314159".to_string(),
            "--width".to_string(),
            "640".to_string(),
            "-o".to_string(),
            light_png.to_string_lossy().to_string(),
        ],
    )
    .expect("render light CLI screenshot");

    let dark_img = image::open(&dark_png)
        .expect("decode dark_png")
        .into_rgba8();
    let light_img = image::open(&light_png)
        .expect("decode light_png")
        .into_rgba8();
    assert_eq!(dark_img.dimensions(), light_img.dimensions());
    assert_eq!(dark_img.width(), 640);
    assert!(dark_img.height() > 0);
    assert_ne!(
        dark_img.as_raw(),
        light_img.as_raw(),
        "Dark vs Light PluginContext::effective_theme must produce distinct rendered pixels"
    );

    // Corner background pixel of Light screenshot must be brighter than Dark screenshot
    let dark_px = dark_img.get_pixel(4, 4);
    let light_px = light_img.get_pixel(4, 4);
    let dark_luma = u16::from(dark_px[0]) + u16::from(dark_px[1]) + u16::from(dark_px[2]);
    let light_luma = u16::from(light_px[0]) + u16::from(light_px[1]) + u16::from(light_px[2]);
    assert!(
        light_luma > dark_luma,
        "Light theme background pixel ({light_px:?}) must have higher luminance than Dark ({dark_px:?})"
    );
}

#[tokio::test]
async fn test_universal_settings_path_row_text_inputs_picked_paths_and_headless_layout() {
    let sandbox = TestSandbox::new("universal_settings_path_rows");
    let mut shell = create_multi_plugin_shell(&sandbox);
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let settings_wid = shell.settings_window_id().expect("settings window id");

    // 1. Editable text_input drafts + picked-path updates for Backup & Restore
    let typed_backup = sandbox.path().join("typed-backup.json");
    shell
        .settings_mut()
        .set_backup_path_draft(typed_backup.to_string_lossy().to_string());
    assert_eq!(
        shell.settings().backup_path_draft(),
        typed_backup.to_string_lossy()
    );

    let picked_backup = sandbox.path().join("picked-backup.json");
    shell
        .settings_mut()
        .set_backup_path_draft(picked_backup.to_string_lossy().to_string());
    assert_eq!(
        shell.settings().backup_path_draft(),
        picked_backup.to_string_lossy()
    );

    let exported_via_picker = sandbox.path().join("picker-exported.json");
    shell
        .settings_mut()
        .set_backup_path_draft(exported_via_picker.to_string_lossy().to_string());
    let _ = shell.export_all_settings_to_path(&exported_via_picker);
    assert!(exported_via_picker.is_file());
    assert_eq!(
        shell.settings().backup_path_draft(),
        exported_via_picker.to_string_lossy()
    );

    // 2. Editable text_input drafts + picked-path updates for Profile Config, Data, and Session paths
    shell
        .settings_mut()
        .set_profile_path_draft(ProfilePathKind::ConfigDir, "/tmp/draft_cfg");
    assert_eq!(
        shell
            .settings()
            .profile_path_draft(ProfilePathKind::ConfigDir),
        "/tmp/draft_cfg"
    );

    let picked_cfg = sandbox.path().join("picked_cfg_dir");
    let picked_data = sandbox.path().join("picked_data_dir");
    let picked_sess = sandbox.path().join("picked_sessions").join("picked.json");

    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.relocate_profile_path(ProfilePathKind::ConfigDir, Some(picked_cfg.clone()))
    });
    assert_eq!(shell.profile().config_dir, picked_cfg);
    assert_eq!(
        shell
            .settings()
            .profile_path_draft(ProfilePathKind::ConfigDir),
        picked_cfg.to_string_lossy()
    );

    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.relocate_profile_path(ProfilePathKind::DataDir, Some(picked_data.clone()))
    });
    assert_eq!(shell.profile().data_dir, picked_data);
    assert_eq!(
        shell
            .settings()
            .profile_path_draft(ProfilePathKind::DataDir),
        picked_data.to_string_lossy()
    );

    let _ = shell.apply_settings(|ctrl, _| {
        ctrl.relocate_profile_path(ProfilePathKind::SessionFile, Some(picked_sess.clone()))
    });
    assert_eq!(shell.profile().session_file_path(), picked_sess);
    assert_eq!(
        shell
            .settings()
            .profile_path_draft(ProfilePathKind::SessionFile),
        picked_sess.to_string_lossy()
    );

    // 3. Editable text_input drafts + picked-path updates for ChanPlugin Storage & Screenshots directories
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Settings(SettingsMessage::StorageInputChanged(
            "/tmp/draft_chan_storage".to_string(),
        )),
    );
    assert_eq!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .settings_state
            .storage_input,
        "/tmp/draft_chan_storage"
    );

    let picked_chan_storage = sandbox.path().join("picked_chan_storage");
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Settings(SettingsMessage::StorageDirectoryPicked(Some(
            picked_chan_storage.clone(),
        ))),
    );
    assert_eq!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .settings
            .storage_directory,
        picked_chan_storage
    );
    assert!(
        shell
            .settings_status()
            .is_some_and(|s| s.is_success() && s.message().contains("Saved storage directory"))
    );

    let _ = shell.update(ShellMessage::Settings(scry_iced::SettingsEvent::ui(
        scry_runtime::ShellSettingsMessage::ScreenshotsDirChanged(
            "/tmp/draft_chan_shots".to_string(),
        ),
        false,
    )));
    let picked_chan_shots = sandbox.path().join("picked_chan_shots");
    let _ = shell.update(ShellMessage::Settings(
        scry_iced::SettingsEvent::screenshots_dir_picked(Some(picked_chan_shots.clone())),
    ));
    assert_eq!(
        shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .screenshot_prefs
            .screenshots_directory,
        picked_chan_shots
    );
    assert!(
        shell
            .settings_status()
            .is_some_and(|s| s.is_success() && s.message().contains("Saved Screenshots Directory"))
    );

    // 4. Headless layout rendering of ALL path sections at narrow and wide viewports
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");

    for &(vp_w, vp_h) in &[(560.0_f32, 420.0_f32), (960.0_f32, 680.0_f32)] {
        let _ = shell.update(ShellMessage::WindowResized {
            window_id: settings_wid,
            width: vp_w,
            height: vp_h,
        });
        for sec in ["privacy", "screenshots", "backup", "chan:storage"] {
            shell.settings_mut().select_window_section(sec);
            let mut elem = shell.view_settings_window();
            let mut tree = Tree::empty();
            tree.diff(&mut elem);
            let limits = layout::Limits::new(Size::ZERO, Size::new(vp_w, vp_h));
            elem.layout(&mut tree, &renderer, &limits);
            assert!(
                tree.size.width > 0.0
                    && tree.size.height > 0.0
                    && tree.size.width <= vp_w + 0.5
                    && tree.size.height <= vp_h + 0.5,
                "Path section '{sec}' overflowed {vp_w}x{vp_h}: {:?}",
                tree.size
            );
        }
    }
}

#[tokio::test]
async fn test_settings_detail_pane_single_subtraction_and_inherit_global_label() {
    let sandbox = TestSandbox::new("settings_single_sub");
    let mut shell = create_multi_plugin_shell(&sandbox);

    // 1. At 900x660, settings_detail_pane_size subtracts 210px ONCE (690px >= 520px 2-column threshold, NOT 480px)
    let pane_size = scry_iced::settings_detail_pane_size(Size::new(900.0, 660.0));
    assert_eq!(pane_size.width, 690.0);
    assert!(
        pane_size.width >= 520.0,
        "900px SettingsWindow must give plugins 690px (>= 520px horizontal layout threshold)"
    );

    // 2. Compare direct ChanPlugin::view_settings_section layout at 690px vs double-subtracted 480px
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");

    {
        let mut elem_wide = shell
            .router()
            .view_plugin_settings_section(
                "chan:storage",
                pane_size,
                DARK_PALETTE,
                shell.shell_settings(),
                false,
            )
            .expect("chan:storage settings section");
        let mut tree_wide = Tree::empty();
        tree_wide.diff(&mut elem_wide);
        elem_wide.layout(
            &mut tree_wide,
            &renderer,
            &layout::Limits::new(Size::ZERO, pane_size),
        );

        let narrow_size = Size::new(480.0, 660.0);
        let mut elem_narrow = shell
            .router()
            .view_plugin_settings_section(
                "chan:storage",
                narrow_size,
                DARK_PALETTE,
                shell.shell_settings(),
                false,
            )
            .expect("chan:storage settings section");
        let mut tree_narrow = Tree::empty();
        tree_narrow.diff(&mut elem_narrow);
        elem_narrow.layout(
            &mut tree_narrow,
            &renderer,
            &layout::Limits::new(Size::ZERO, narrow_size),
        );

        // Wide horizontal layout has shorter vertical height than stacked narrow layout
        assert!(
            tree_wide.size.height < tree_narrow.size.height,
            "690px horizontal layout ({}) must be shorter than 480px vertical stacked layout ({})",
            tree_wide.size.height,
            tree_narrow.size.height
        );
    }

    // 3. Render SettingsWindow at 900x660 on appearance & chan:storage cleanly
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let settings_wid = shell.settings_window_id().expect("settings window");
    let _ = shell.update(ShellMessage::WindowResized {
        window_id: settings_wid,
        width: 900.0,
        height: 660.0,
    });
    for sec in ["appearance", "chan:storage"] {
        shell.settings_mut().select_window_section(sec);
        let mut elem = shell.view_settings_window();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        elem.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(900.0, 660.0)),
        );
        assert!(tree.size.width > 0.0 && tree.size.height > 0.0);
    }
}

#[tokio::test]
async fn test_rebound_quick_reply_shortcuts_alt_d_detach_and_detached_panel_keybinds() {
    let sandbox = TestSandbox::new("rebound_qr_and_detach");
    let mut shell = create_multi_plugin_shell(&sandbox);
    let _ = shell.ensure_main_window_opened();

    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "/g/thread/4242".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let chan_tab = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("chan tab");

    // 1. Rebind `toggle_post_preview` on `chan` to `Ctrl+Shift+p`
    let _ = shell.apply_settings(|ctrl, router| {
        ctrl.set_plugin_keybind(CHAN_PLUGIN_ID, "toggle_post_preview", "Ctrl+Shift+p", router);
        SettingsOutcome::none()
    });

    // Open Quick Reply via `a`
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("a", DomainKeyCode::KeyA),
        is_input_focused: false,
    });
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, chan_tab)
            .is_some_and(|p| p.is_open && !p.is_detached)
    );
    assert!(
        !shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tab))
            .expect("chan tab session")
            .draft()
            .preview_mode
    );

    // 2. Press rebound `Ctrl+Shift+p` while Quick Reply comment input is focused -> toggles preview_mode ON
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("P", DomainKeyCode::KeyP)
            .with_ctrl()
            .with_shift(),
        is_input_focused: true,
    });
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tab))
            .expect("chan tab session")
            .draft()
            .preview_mode,
        "Rebound toggle_post_preview (Ctrl+Shift+p) must fire via ChanPlugin::compiled_keybinds even while input is focused"
    );

    // 3. Press `Alt+d` (`QrToggleDetach`) -> detaches Quick Reply into a standalone OS window
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("d", DomainKeyCode::KeyD).with_alt(),
        is_input_focused: true,
    });
    let qr_det_wid = shell
        .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, chan_tab)
        .filter(|p| p.is_open && p.is_detached)
        .and_then(|p| p.detached_window_id)
        .expect("Alt+d must detach Quick Reply into a standalone OS window");

    // 4. Press rebound `Ctrl+Shift+p` directly inside the detached Quick Reply OS window -> toggles preview_mode OFF
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(qr_det_wid),
        input: KeyPressInput::char("P", DomainKeyCode::KeyP)
            .with_ctrl()
            .with_shift(),
        is_input_focused: true,
    });
    assert!(
        !shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tab))
            .expect("chan tab session")
            .draft()
            .preview_mode,
        "Rebound shortcut inside detached Quick Reply window must toggle preview_mode back off"
    );

    // 5. Rebind `toggle_scratchpad` on `notes` to `Ctrl+Shift+n` and verify detached `quick_note` window handles PluginEvent::KeybindAction
    let _ = shell.apply_settings(|ctrl, router| {
        ctrl.set_plugin_keybind(NOTES_PLUGIN_ID, "toggle_scratchpad", "Ctrl+Shift+n", router);
        SettingsOutcome::none()
    });
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://welcome".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::HeaderAction(
        RouterHeaderAction::PluginAction {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            action_id: "quick_note".to_string(),
        },
    )));
    let qn_id = DockablePanelId::new(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY);
    let _ = shell.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: qn_id,
        action: DockablePanelAction::ToggleDetach,
    });
    let qn_det_wid = shell
        .dockable_panel(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY)
        .and_then(|p| p.detached_window_id)
        .expect("detached quick_note window");

    // Send rebound `Ctrl+Shift+n` to the detached `quick_note` window -> closes scratchpad via PluginEvent::KeybindAction
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(qn_det_wid),
        input: KeyPressInput::char("N", DomainKeyCode::KeyN)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert!(
        !shell
            .dockable_panel(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY)
            .is_some_and(|p| p.is_open),
        "Detached DockablePanel window must match compiled plugin keybinds and dispatch PluginEvent::KeybindAction"
    );
}

#[test]
fn test_portable_chan_json_and_cli_gui_directory_parity() {
    let sandbox = TestSandbox::new("portable_chan_cli_parity");
    let mut shell = create_standalone_chan_shell(&sandbox);

    // 1. Trigger a ChanPlugin settings save with default (uncustomized) paths
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Settings(SettingsMessage::StepNumeric {
            field: SettingsNumericField::AutoUpdateIntervalSecs,
            steps: 1,
        }),
    );

    let ctx = shell.profile().plugin_context(CHAN_PLUGIN_ID);
    let raw_chan_json = std::fs::read_to_string(&ctx.config_file).expect("plugins/chan.json saved");
    assert!(
        !raw_chan_json.contains("\"storage_directory\""),
        "Default uncustomized storage_directory must be omitted from plugins/chan.json for portability, got:\n{raw_chan_json}"
    );
    assert!(
        !raw_chan_json.contains("\"screenshots_directory\""),
        "Default uncustomized screenshots_directory must be omitted from plugins/chan.json for portability, got:\n{raw_chan_json}"
    );

    // 2. Write a minimal archived thread via ArchiveStore, delete archive.db, and let CLI `rescan` rebuild it
    let gui_storage_dir = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .settings
        .storage_directory
        .clone();
    assert_eq!(gui_storage_dir, ctx.default_data_subdir("storage"));

    let store = scry_plugin_chan::model::archive_store::ArchiveStore::new(&gui_storage_dir);
    let thread = Thread {
        posts: vec![Post {
            no: 77777,
            resto: 0,
            sub: Some("CLI Parity Subject".to_string()),
            com: Some("CLI Parity Comment".to_string()),
            time: 1_700_000_000,
            ..Default::default()
        }],
        ..Default::default()
    };
    store
        .save_thread("g", 77777, &thread)
        .expect("save thread JSON into archive folder");
    let _ = std::fs::remove_file(gui_storage_dir.join("archive.db"));
    assert!(!gui_storage_dir.join("archive.db").exists());

    // 3. Execute CLI `rescan` with `plugins/chan.json` present on disk -> must index into `ctx.default_data_subdir("storage")/archive.db`
    execute_cli_with_context(&ctx, "rescan", &[]).expect("CLI rescan succeeds");
    assert!(
        gui_storage_dir.join("archive.db").exists(),
        "CLI rescan must resolve uncustomized storage_directory to ctx.default_data_subdir(\"storage\") matching GUI"
    );
    let (indexed, _) = store
        .list_indexed_threads(Some("g"), None, None)
        .expect("list indexed threads");
    assert_eq!(
        indexed.len(),
        1,
        "ArchiveStore SQLite DB at GUI storage_directory must contain CLI-rescan-indexed thread"
    );
    assert_eq!(indexed[0].thread_no, 77777);
}

#[test]
fn test_notes_sidebar_header_action_and_real_utc_scratchpad_timestamp() {
    let sandbox = TestSandbox::new("notes_header_and_utc");
    let mut shell = create_multi_plugin_shell(&sandbox);
    let _ = shell.ensure_main_window_opened();

    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://welcome".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let notes_tab = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("notes tab");

    // 1. NotesPlugin::sidebar_header_actions exposes `📝` Quick Note action
    let actions = shell
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .expect("notes")
        .sidebar_header_actions(shell.plugin_header_context(NOTES_PLUGIN_ID));
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].action_id, "quick_note");
    assert_eq!(actions[0].icon, "");
    assert_eq!(actions[0].label, "Quick Note");
    assert!(!actions[0].is_active);

    // 2. Clicking the sidebar header action opens the Quick Note DockablePanel
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::HeaderAction(
        RouterHeaderAction::PluginAction {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            action_id: "quick_note".to_string(),
        },
    )));
    assert!(
        shell
            .dockable_panel(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY)
            .is_some_and(|p| p.is_open)
    );
    assert!(
        shell
            .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
            .expect("notes")
            .sidebar_header_actions(shell.plugin_header_context(NOTES_PLUGIN_ID))[0]
            .is_active
    );

    // 3. Committing scratchpad appends a real current UTC timestamp (not hardcoded 1970-01-01)
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::ScratchpadChanged("Real UTC timestamp check".to_string()),
    );
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::CommitScratchpadToActiveNote(Some(notes_tab)),
    );

    let notes = shell.plugin::<NotesPlugin>(NOTES_PLUGIN_ID).expect("notes");
    let welcome = notes.notes.get("welcome").expect("welcome note");
    let last_para = welcome.paragraphs.last().expect("appended paragraph");
    assert!(
        last_para.contains("Real UTC timestamp check")
            && last_para.contains(" UTC] Real UTC timestamp check")
            && !last_para.contains("[1970-01-01"),
        "Expected real UTC timestamp in welcome note paragraph, got:\n{}",
        last_para
    );
    assert!(
        welcome.updated_unix > 1_700_000_000,
        "Expected real updated_unix timestamp, got {}",
        welcome.updated_unix
    );
}

#[test]
fn test_browser_shell_keybind_override_conflict_stripping_and_multi_chord_sequences() {
    let sandbox = TestSandbox::new("shell_keybind_conflict_and_sequences");
    let config_dir = sandbox.path().join("config");
    std::fs::create_dir_all(&config_dir).expect("create config dir");
    // Persist ONLY user overrides (`open_settings` claiming `Ctrl+w`, `new_tab` using multi-chord `g t`)
    // without `close_active_tab` in `shell.json`, verifying BrowserShell does not pre-merge factory defaults.
    std::fs::write(
        config_dir.join("shell.json"),
        r#"{
            "shell_keybinds": {
                "open_settings": ["Ctrl+w"],
                "new_tab": ["g t"]
            }
        }"#,
    )
    .expect("write shell.json");

    let mut shell = create_multi_plugin_shell(&sandbox);
    let initial_tab_count = shell.focused_tree().expect("tree").nodes.len();

    // 1. Multi-chord `"g t"` opens a new tab only after both strokes complete
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(
        shell.focused_tree().expect("tree").nodes.len(),
        initial_tab_count,
        "Leading prefix 'g' must wait for second chord"
    );
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("t", DomainKeyCode::KeyT),
        is_input_focused: false,
    });
    assert_eq!(
        shell.focused_tree().expect("tree").nodes.len(),
        initial_tab_count + 1,
        "Completing 'g t' sequence must execute ShellCommand::NewTab"
    );

    // 2. `Ctrl+w` opens SettingsWindow without closing the active tab, while secondary default `'x'` still closes tabs!
    assert!(!shell.is_settings_window_open());
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("w", DomainKeyCode::KeyW).with_ctrl(),
        is_input_focused: false,
    });
    assert!(
        shell.is_settings_window_open(),
        "Rebound Ctrl+w must execute OpenSettings"
    );
    assert_eq!(
        shell.focused_tree().expect("tree").nodes.len(),
        initial_tab_count + 1,
        "Ctrl+w must be stripped from CloseActiveTab when claimed by OpenSettings"
    );

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("x", DomainKeyCode::KeyX),
        is_input_focused: false,
    });
    assert_eq!(
        shell.focused_tree().expect("tree").nodes.len(),
        initial_tab_count,
        "CloseActiveTab secondary default 'x' must remain intact"
    );

    // 3. Pending `'g'` prefix is cancelled by `Escape` before `CloseOverlay` closes an open DockablePanel
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://welcome".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::HeaderAction(
        RouterHeaderAction::PluginAction {
            plugin_id: NOTES_PLUGIN_ID.to_string(),
            action_id: "quick_note".to_string(),
        },
    )));
    assert!(shell.is_panel_open(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY));

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(
        shell.is_panel_open(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY),
        "First Escape must cancel pending 'g' shell sequence without closing Quick Note panel"
    );

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(
        !shell.is_panel_open(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY),
        "Second Escape with no pending sequence must close Quick Note panel"
    );
}

#[test]
fn test_panel_visibility_escape_skips_view_panel_and_targeted_raw_keypress_dispatch() {
    use iced::Widget as _;
    use scry_core::{NavAction, TabId};
    use scry_iced::{
        AppPalette, CorePluginOutcome, CorePluginSnapshot, CorePluginStateRef, CoreUpdateContext,
        DockablePanelContent, PluginHeaderAction, PluginHeaderContext, PluginInputEvent,
        PluginPanelAction, PluginRouteMeta, PluginSnapshot, PluginTask, PluginView,
        PluginViewContext, ViewEvent,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const SPY_PLUGIN_ID: &str = "spy";
    const SPY_PANEL_KEY: &str = "spy_panel";

    #[derive(Debug, Clone)]
    enum SpyMsg {
        OpenPinned(TabId),
    }

    struct SpyPanelPlugin {
        view_panel_calls: Arc<AtomicUsize>,
        raw_keypress_calls: Arc<AtomicUsize>,
    }

    struct SpyPanelView;

    impl PluginCore for SpyPanelPlugin {
        type Route = String;
        type Settings = ();
        type Message = SpyMsg;
        type TabState = ();

        fn id(&self) -> &'static str {
            SPY_PLUGIN_ID
        }

        fn name(&self) -> &'static str {
            "Spy Plugin"
        }

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("spy://{route}")),
                default_title: format!("Spy {route}"),
                icon: "🕵".to_string(),
                display_type: "Spy".to_string(),
            }
        }

        fn parse_url(
            &mut self,
            input: &str,
            _active_route: Option<&Self::Route>,
            _is_private: bool,
        ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
            let slug = input.strip_prefix("spy://")?;
            Some((
                NavAction::ReplaceActive {
                    route: slug.to_string(),
                    title: format!("Spy {slug}"),
                },
                PluginTask::none(),
            ))
        }

        fn sidebar_header_actions(&self, ctx: PluginHeaderContext<'_>) -> Vec<PluginHeaderAction> {
            vec![PluginHeaderAction {
                action_id: "toggle_spy".to_string(),
                icon: "🕵".to_string(),
                label: "Spy Panel".to_string(),
                is_active: ctx.is_panel_open(SPY_PANEL_KEY),
            }]
        }

        fn update(
            &mut self,
            _ctx: CoreUpdateContext,
            _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
            msg: Self::Message,
        ) -> CorePluginOutcome<Self::Route, Self::Message> {
            match msg {
                SpyMsg::OpenPinned(tab_id) => {
                    let mut out = CorePluginOutcome::none();
                    out.panel_actions.push(PluginPanelAction::Open {
                        panel_key: SPY_PANEL_KEY.to_string(),
                        pin_to_tab: Some(tab_id),
                    });
                    out
                }
            }
        }

        fn on_input(
            &mut self,
            _ctx: CoreUpdateContext,
            _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
            input: PluginInputEvent,
        ) -> Option<CorePluginOutcome<Self::Route, Self::Message>> {
            if matches!(input, PluginInputEvent::RawKeyPress { .. }) {
                self.raw_keypress_calls.fetch_add(1, Ordering::SeqCst);
            }
            None
        }

        fn is_panel_active(
            &self,
            panel_key: &str,
            target_tab: Option<TabId>,
            snap: CorePluginSnapshot<'_, Self::Route, Self::TabState>,
        ) -> bool {
            panel_key == SPY_PANEL_KEY
                && snap.is_panel_open(SPY_PANEL_KEY)
                && target_tab.is_some_and(|tid| snap.tabs.get(tid).is_some())
        }
    }

    impl PluginView<SpyPanelPlugin> for SpyPanelView {
        type ViewMessage = ();

        fn view<'a>(
            &'a self,
            _core: &'a SpyPanelPlugin,
            _tab_id: TabId,
            _route: &String,
            _snap: PluginSnapshot<'a, String, ()>,
            _ctx: PluginViewContext<'a>,
        ) -> iced::Element<'a, ViewEvent<SpyMsg>> {
            iced::widget::Space::new().boxed()
        }

        fn view_panel<'a>(
            &'a self,
            core: &'a SpyPanelPlugin,
            panel_key: &str,
            target_tab: Option<TabId>,
            snap: PluginSnapshot<'a, String, ()>,
            _window_size: Size,
            _is_detached: bool,
            _palette: AppPalette,
        ) -> Option<DockablePanelContent<'a, ViewEvent<SpyMsg>>> {
            core.view_panel_calls.fetch_add(1, Ordering::SeqCst);
            let active = panel_key == SPY_PANEL_KEY
                && snap.is_panel_open(SPY_PANEL_KEY)
                && target_tab.is_some_and(|tid| snap.tabs.get(tid).is_some());
            if !active {
                return None;
            }
            Some(DockablePanelContent::new(
                "Spy Panel",
                iced::widget::Space::new().boxed(),
            ))
        }
    }

    let sandbox = TestSandbox::new("panel_visibility_and_targeted_raw_keypress");
    let view_panel_calls = Arc::new(AtomicUsize::new(0));
    let raw_keypress_calls = Arc::new(AtomicUsize::new(0));

    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(NotesPlugin::new());
    router.register_plugin(ViewPlugin::new(
        SpyPanelPlugin {
            view_panel_calls: Arc::clone(&view_panel_calls),
            raw_keypress_calls: Arc::clone(&raw_keypress_calls),
        },
        SpyPanelView,
    ));
    let (mut shell, _) = BrowserShell::new(profile, router);

    // 1. Open a Spy tab and pin its DockablePanel to `spy_tab`
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "spy://alpha".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let spy_tab = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("spy tab");
    let _ = shell.send_plugin_message::<SpyPanelPlugin>(SPY_PLUGIN_ID, SpyMsg::OpenPinned(spy_tab));
    assert!(shell.is_panel_open(SPY_PLUGIN_ID, SPY_PANEL_KEY));
    assert_eq!(
        shell.panel_pinned_tab(SPY_PLUGIN_ID, SPY_PANEL_KEY),
        Some(spy_tab)
    );
    assert!(
        shell
            .plugin::<SpyPanelPlugin>(SPY_PLUGIN_ID)
            .expect("spy")
            .sidebar_header_actions(shell.plugin_header_context(SPY_PLUGIN_ID))[0]
            .is_active
    );

    // 2. Open a Chan thread tab + Quick Reply, then switch active tab to `notes://welcome`
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewTab));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "/g/thread/110203754".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let chan_tab = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("chan tab");
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("a", DomainKeyCode::KeyA),
        is_input_focused: false,
    });
    assert!(shell.is_panel_open(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY));

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewTab));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://welcome".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));

    // Close Quick Reply so ONLY `notes` (active tab) and `spy` (open pinned panel) should receive RawKeyPress
    let _ = shell.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, chan_tab),
        action: DockablePanelAction::Close,
    });
    assert!(!shell.is_panel_open(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY));

    raw_keypress_calls.store(0, Ordering::SeqCst);
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("z", DomainKeyCode::KeyZ),
        is_input_focused: false,
    });
    assert_eq!(
        raw_keypress_calls.load(Ordering::SeqCst),
        1,
        "Background plugin WITH an open active DockablePanel must receive RawKeyPress"
    );

    // 3. Pressing Escape closes `spy_panel` WITHOUT calling `SpyPanelPlugin::view_panel`!
    view_panel_calls.store(0, Ordering::SeqCst);
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(
        !shell.is_panel_open(SPY_PLUGIN_ID, SPY_PANEL_KEY),
        "Escape must close open Spy DockablePanel"
    );
    assert_eq!(
        view_panel_calls.load(Ordering::SeqCst),
        0,
        "Escape / CloseOverlay must NOT construct iced::Element widget trees via view_panel"
    );
    assert!(
        !shell
            .plugin::<SpyPanelPlugin>(SPY_PLUGIN_ID)
            .expect("spy")
            .sidebar_header_actions(shell.plugin_header_context(SPY_PLUGIN_ID))[0]
            .is_active
    );

    // 4. With `spy_panel` closed and `notes://welcome` active, `spy` is a background plugin with no open panel -> 0 RawKeyPress!
    raw_keypress_calls.store(0, Ordering::SeqCst);
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("z", DomainKeyCode::KeyZ),
        is_input_focused: false,
    });
    assert_eq!(
        raw_keypress_calls.load(Ordering::SeqCst),
        0,
        "Background plugin WITHOUT an open DockablePanel must NOT receive RawKeyPress"
    );
}

#[tokio::test]
async fn test_focus_keyboard_capturer_alt_chords_let_through_when_input_focused() {
    use iced::Widget as _;
    use iced::advanced::shell::{Bus, Waker};
    use iced::advanced::{Layout, Shell, mouse};
    use iced::keyboard::key::Named;
    use iced::keyboard::{self, Key, Location, Modifiers};
    use iced::{Event, Length, Point, Rectangle};
    use scry_iced::capture_focused_keyboard;

    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");

    let mut elem: iced::Element<'_, String> = capture_focused_keyboard(
        iced::widget::text_input("Comment...", "")
            .on_input(|s| s)
            .width(Length::Fixed(300.0))
            .boxed(),
    );
    let mut tree = Tree::empty();
    tree.diff(&mut elem);
    let limits = layout::Limits::new(Size::ZERO, Size::new(300.0, 40.0));
    elem.layout(&mut tree, &renderer, &limits);
    let root_size = tree.size;
    let viewport = Rectangle::with_size(Size::new(300.0, 40.0));

    // Click inside the text_input so it acquires widget focus
    let mut click_bus = Bus::new();
    let mut click_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut click_bus);
    elem.update(
        &mut tree,
        &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Layout::new(root_size),
        mouse::Cursor::Available(Point::new(20.0, 15.0)),
        &renderer,
        &mut click_shell,
        &viewport,
    );

    // 1. Unhandled navigation keys (ArrowDown) ARE captured by FocusKeyboardCapturer while focused
    let mut nav_bus = Bus::new();
    let mut nav_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut nav_bus);
    elem.update(
        &mut tree,
        &Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(Named::ArrowDown),
            modified_key: Key::Named(Named::ArrowDown),
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::ArrowDown),
            location: Location::Standard,
            modifiers: Modifiers::empty(),
            text: None,
            repeat: false,
        }),
        Layout::new(root_size),
        mouse::Cursor::Unavailable,
        &renderer,
        &mut nav_shell,
        &viewport,
    );
    assert!(
        nav_shell.is_event_captured(),
        "ArrowDown must be captured when composer text_input is focused"
    );

    // 2. Alt+d, Alt+s, Alt+f, Alt+p chords ARE let through (`!is_event_captured()`) while input stays focused!
    for (ch, code) in [
        ("d", keyboard::key::Code::KeyD),
        ("s", keyboard::key::Code::KeyS),
        ("f", keyboard::key::Code::KeyF),
        ("p", keyboard::key::Code::KeyP),
    ] {
        let mut alt_bus = Bus::new();
        let mut alt_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut alt_bus);
        elem.update(
            &mut tree,
            &Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Character(ch.into()),
                modified_key: Key::Character(ch.into()),
                physical_key: keyboard::key::Physical::Code(code),
                location: Location::Standard,
                modifiers: Modifiers::ALT,
                text: None,
                repeat: false,
            }),
            Layout::new(root_size),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut alt_shell,
            &viewport,
        );
        assert!(
            !alt_shell.is_event_captured(),
            "Alt+{ch} chord must be let through FocusKeyboardCapturer when composer input is focused"
        );
    }

    // 3. Verify the text_input is STILL focused afterwards (ArrowDown is still captured)
    let mut verify_bus = Bus::new();
    let mut verify_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut verify_bus);
    elem.update(
        &mut tree,
        &Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(Named::ArrowDown),
            modified_key: Key::Named(Named::ArrowDown),
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::ArrowDown),
            location: Location::Standard,
            modifiers: Modifiers::empty(),
            text: None,
            repeat: false,
        }),
        Layout::new(root_size),
        mouse::Cursor::Unavailable,
        &renderer,
        &mut verify_shell,
        &viewport,
    );
    assert!(
        verify_shell.is_event_captured(),
        "Composer text_input must remain focused after Alt+* chords pass through"
    );
}

#[test]
fn test_workspace_multi_window_dedup_blank_hierarchy_and_private_window_isolation() {
    let sandbox = TestSandbox::new("workspace_multi_win_dedup_blank_private");
    let mut shell = create_multi_plugin_shell(&sandbox);
    let _ = shell.ensure_main_window_opened();

    // 1. Child Blank tab replacement preserves `parent_id` hierarchy in place
    let win1 = shell.focused_window_id().expect("initial window");
    let parent_tab_id = shell
        .focused_tree()
        .expect("tree")
        .active_tab_id
        .expect("initial tab");
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/g/".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.nodes.get(&parent_tab_id))
            .and_then(|n| n.kind.canonical_uri()),
        Some("https://boards.4chan.org/g/".to_string())
    );

    // Create a Blank tab and indent it under `parent_tab_id`, then navigate via URL bar
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewTab));
    let child_blank_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("child blank id");
    assert_ne!(child_blank_id, parent_tab_id);
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::IncreaseIndent));
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.nodes.get(&child_blank_id))
            .and_then(|n| n.parent_id),
        Some(parent_tab_id)
    );
    assert!(matches!(
        shell
            .focused_tree()
            .and_then(|t| t.nodes.get(&child_blank_id))
            .map(|n| &n.kind),
        Some(ShellTabKind::Blank)
    ));

    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/g/thread/110203754".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let active_after_replace = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active after replace");
    assert_eq!(
        active_after_replace, child_blank_id,
        "Blank child tab must be replaced in place rather than allocating a new TabId"
    );
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.nodes.get(&child_blank_id))
            .and_then(|n| n.parent_id),
        Some(parent_tab_id),
        "Replacing a Blank child tab must preserve its parent_id hierarchy"
    );

    // 2. Multi-window CLI/IPC `ExternalOpen` deduplicates across regular windows,
    //    whereas in-window URL bar navigation scopes to the active window.
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewWindow));
    assert_eq!(shell.workspace().len(), 2);
    let win2 = shell.focused_window_id().expect("second window");
    assert_ne!(win1, win2);

    // External IPC/CLI request for `https://boards.4chan.org/g/thread/110203754` deduplicates to `win1`'s `child_blank_id`!
    let _ = shell.update(ShellMessage::ExternalOpen(ExternalOpenRequest {
        urls: vec!["https://boards.4chan.org/g/thread/110203754".to_string()],
        ..ExternalOpenRequest::default()
    }));
    assert_eq!(
        shell.focused_window_id(),
        Some(win1),
        "Workspace-wide ExternalOpen must focus win1 containing the existing thread tab"
    );
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(child_blank_id)
    );
    assert_eq!(
        shell.window(win2).map(|w| w.tab_tree().nodes.len()),
        Some(1),
        "win2 must still only have its single initial Blank tab"
    );

    // Refocus `win2` and navigate via `win2`'s in-window URL bar to `https://boards.4chan.org/g/thread/110203754`:
    // in-window navigation replaces `win2`'s Blank tab locally without jumping back to `win1`.
    let _ = shell.update(ShellMessage::WindowFocused(win2));
    assert_eq!(shell.focused_window_id(), Some(win2));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/g/thread/110203754".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(shell.focused_window_id(), Some(win2));
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.get_active_tab())
            .and_then(|n| n.kind.canonical_uri()),
        Some("https://boards.4chan.org/g/thread/110203754".to_string())
    );

    // 3. PrivateWindow isolation: `is_tab_private` is true via live `PluginTopology` and nothing is archived
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewPrivateWindow));
    assert_eq!(shell.workspace().len(), 3);
    let priv_win = shell.focused_window_id().expect("private window");
    assert!(
        shell
            .window(priv_win)
            .is_some_and(|w| w.is_private_window())
    );

    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/g/thread/999888777".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let priv_tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("private thread tab");
    assert!(shell.workspace().all_private_live_tab_ids().contains(&priv_tab_id));

    let storage_dir = shell
        .profile()
        .plugin_context(CHAN_PLUGIN_ID)
        .default_data_subdir("storage");
    let store = scry_plugin_chan::model::archive_store::ArchiveStore::new(&storage_dir);
    assert!(
        store.load_thread("g", 999888777).is_none(),
        "PrivateWindow thread navigation must never persist thread data into ArchiveStore"
    );

    let session_snap = shell.workspace().to_session_snapshot().expect("session");
    assert_eq!(
        session_snap.windows.len(),
        2,
        "WorkspaceSession snapshot must exclude PrivateWindows"
    );
}

#[tokio::test]
async fn test_dockable_panel_docked_drag_persistence_private_close_cross_plugin_purge_and_cli_context()
{
    let tmp = TestSandbox::new("scry-review-regressions");
    let profile = ShellProfile::sandboxed("scry", "scry", false, tmp.path());
    let mut shell = create_multi_plugin_shell(&tmp);
    let main_wid = shell.focused_window_id().expect("main window");

    // 1. Docked panel drag release persists `(x, y)` into `shell.json` and restores on fresh BrowserShell
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://welcome".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let qn_id = DockablePanelId::new(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY);
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(main_wid),
        input: KeyPressInput::char("q", DomainKeyCode::KeyQ),
        is_input_focused: false,
    });
    assert!(shell.is_panel_open(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY));

    let _ = shell.update(ShellMessage::DockablePanel {
        window_id: Some(main_wid),
        panel_id: qn_id.clone(),
        action: DockablePanelAction::StartDrag,
    });
    let _ = shell.update(ShellMessage::DockablePanelCursorMoved {
        window_id: main_wid,
        position: iced::Point::new(900.0, 620.0),
    });
    let _ = shell.update(ShellMessage::DockablePanelCursorMoved {
        window_id: main_wid,
        position: iced::Point::new(760.0, 480.0),
    });
    let _ = shell.update(ShellMessage::DockablePanelPointerReleased);

    let dragged_pos = shell
        .dockable_panel(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY)
        .and_then(|st| st.position)
        .expect("docked position after drag");
    let saved_prefs = shell
        .shell_settings()
        .dockable_panels
        .get("notes:quick_note")
        .expect("saved prefs");
    assert_eq!(saved_prefs.x, Some(dragged_pos.x));
    assert_eq!(saved_prefs.y, Some(dragged_pos.y));

    let mut reloaded_shell = create_multi_plugin_shell(&tmp);
    let _ = reloaded_shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "notes://welcome".to_string(),
    )));
    let _ = reloaded_shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let _ = reloaded_shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("q", DomainKeyCode::KeyQ),
        is_input_focused: false,
    });
    assert_eq!(
        reloaded_shell
            .dockable_panel(NOTES_PLUGIN_ID, QUICK_NOTE_PANEL_KEY)
            .and_then(|st| st.position),
        Some(dragged_pos),
        "Reloaded BrowserShell must restore persisted docked (x, y) position"
    );
    drop(reloaded_shell);

    // Close docked quick_note panel before testing cross-plugin purge
    let _ = shell.update(ShellMessage::DockablePanel {
        window_id: Some(main_wid),
        panel_id: qn_id.clone(),
        action: DockablePanelAction::Close,
    });

    // 2. Cross-plugin in-place transition purges outgoing plugin's PluginTabStore and last_routes!
    let shared_tab = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("shared tab");
    let _ = shell.send_plugin_message::<NotesPlugin>(
        NOTES_PLUGIN_ID,
        NotesMessage::DraftChanged(shared_tab, "Draft before cross-plugin switch".to_string()),
    );
    assert!(
        shell
            .plugin_tabs::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|t| t.get(shared_tab))
            .is_some()
    );

    // Replace `shared_tab` in-place with a ChanPlugin route via `UpdateRouteInPlace`
    let chan_board = ChanRoute::Board {
        board_code: "g".to_string(),
        page: 1,
        site: "4chan".to_string(),
    };
    let chan_meta = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .route_meta(&chan_board);
    let _ = shell.modify_focused_tab(scry_core::TabModifyOp::UpdateRouteInPlace {
        tab_id: shared_tab,
        title: Some("/g/ - Board".to_string()),
        kind: ShellTabKind::View(
            PluginRoute::from_typed(CHAN_PLUGIN_ID, chan_meta, &chan_board).expect("encoded"),
        ),
        record_history: true,
    });
    assert!(
        shell
            .plugin_tabs::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|t| t.get(shared_tab))
            .is_none(),
        "Cross-plugin in-place navigation must purge outgoing NotesPlugin TabState"
    );

    // Navigating back to `notes://welcome` on `shared_tab` starts with a fresh NoteTabState (not stale draft)
    let notes_welcome = NotesRoute {
        slug: "welcome".to_string(),
    };
    let notes_meta = shell
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .expect("notes")
        .route_meta(&notes_welcome);
    let _ = shell.modify_focused_tab(scry_core::TabModifyOp::UpdateRouteInPlace {
        tab_id: shared_tab,
        title: Some("Welcome".to_string()),
        kind: ShellTabKind::View(
            PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta, &notes_welcome).expect("encoded"),
        ),
        record_history: true,
    });
    assert_eq!(
        shell
            .plugin_tabs::<NotesPlugin>(NOTES_PLUGIN_ID)
            .and_then(|t| t.get(shared_tab))
            .map(|s| s.draft.as_str()),
        Some(""),
        "Returning to NotesPlugin after cross-plugin navigation must have fresh empty draft"
    );
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(shared_tab))
            .is_none(),
        "Outgoing ChanPlugin TabSession must also be purged on cross-plugin transition"
    );

    // 3. Detached QuickReply opened in a PrivateWindow closes cleanly on `AllPrivateClosed`
    //    (never stranding a blank detached OS window)
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewPrivateWindow));
    let priv_win = shell.focused_window_id().expect("private window");
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/g/thread/110203754".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let priv_tab = shell
        .window(priv_win)
        .and_then(|w| w.tab_tree().active_tab_id)
        .expect("private tab");
    let qr_id = DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, priv_tab);
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(priv_win),
        input: KeyPressInput::char("a", DomainKeyCode::KeyA),
        is_input_focused: false,
    });
    let _ = shell.update(ShellMessage::DockablePanel {
        window_id: Some(priv_win),
        panel_id: qr_id,
        action: DockablePanelAction::ToggleDetach,
    });
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, priv_tab)
            .is_some_and(|p| p.is_open && p.is_detached && p.detached_window_id.is_some()),
        "Detached QuickReply window should be open in private session"
    );

    // Closing the last private window triggers `AllPrivateClosed` and closes the detached QuickReply window!
    let _ = shell.update(ShellMessage::WindowClosed(priv_win));
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, priv_tab)
            .is_none_or(|p| !p.is_open && p.detached_window_id.is_none()),
        "AllPrivateClosed must close private detached QuickReply panel and its OS window"
    );

    // 4. `ShellProfile::load_resolved_plugin_context` resolves `shell.json` theme/overrides,
    //    and `cli::format_help_for` dynamically formats `scry chan` vs `scry-chan`.
    let _ = shell.apply_settings(|ctrl, _| ctrl.set_global_theme("photon"));
    let resolved_ctx = profile.load_resolved_plugin_context(CHAN_PLUGIN_ID);
    assert_eq!(
        resolved_ctx.effective_theme,
        ThemePreset::Photon.colors(),
        "load_resolved_plugin_context must resolve shell.json ThemePreset for headless CLI"
    );

    let multi_help = scry_plugin_chan::cli::format_help_for("scry chan", false);
    assert!(multi_help.contains("scry chan download <TARGET> [OPTIONS]"));
    assert!(multi_help.contains("scry chan screenshot <TARGET> [OPTIONS]"));
    assert!(!multi_help.contains("scry-chan download"));

    let standalone_help = scry_plugin_chan::cli::format_help_for("scry-chan", true);
    assert!(standalone_help.contains("scry-chan download <TARGET> [OPTIONS]"));
    assert!(standalone_help.contains("--profile-dir <DIR>"));
}

#[tokio::test]
async fn test_per_tab_quick_reply_concurrent_detached_cascade_tab_close_stash_and_route_reset() {
    use scry_core::TabModifyOp;
    use scry_plugin_chan::Message as ChanMsg;
    use scry_plugin_chan::core::QuickReplyMessage;

    let tmp = TestSandbox::new("per_tab_qr_concurrent_cascade");
    let mut shell = create_multi_plugin_shell(&tmp);
    let main_wid = shell.focused_window_id().expect("main window");

    // 1. Open Thread Tab A (`/g/110203754`) and Thread Tab B (`/vt/99001122`)
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/g/thread/110203754".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let tab_a = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("tab_a");

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewTab));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/vt/thread/99001122".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let tab_b = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("tab_b");
    assert_ne!(tab_a, tab_b);
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::DecreaseIndent(tab_b)));

    let qr_a = DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tab_a);
    let qr_b = DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tab_b);

    // 2. Open docked Quick Reply on Tab A and write draft text, then switch to Tab B:
    //    Tab A's docked panel stays `is_open == true` for Tab A while Tab B has NO open panel,
    //    and Tab B can open its own independent docked Quick Reply without touching Tab A's draft!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(tab_a)));
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(main_wid),
        input: KeyPressInput::char("a", DomainKeyCode::KeyA),
        is_input_focused: false,
    });
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        ChanMsg::QuickReply(QuickReplyMessage::CommentChanged("Draft for Tab A".to_string())),
    );
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tab_a)
            .is_some_and(|p| p.is_open && !p.is_detached)
    );
    assert_shell_renders_headlessly(&shell).await;

    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(tab_b)));
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tab_b)
            .is_none_or(|p| !p.is_open),
        "Switching to Tab B must not leak Tab A's docked Quick Reply panel onto Tab B"
    );
    assert_shell_renders_headlessly(&shell).await;

    // Open Tab B's own Quick Reply and set distinct draft text
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(main_wid),
        input: KeyPressInput::char("a", DomainKeyCode::KeyA),
        is_input_focused: false,
    });
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        ChanMsg::QuickReply(QuickReplyMessage::CommentChanged("Draft for Tab B".to_string())),
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_a))
            .map(|s| s.draft().comment.as_str()),
        Some("Draft for Tab A")
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_b))
            .map(|s| s.draft().comment.as_str()),
        Some("Draft for Tab B")
    );

    // 3. Detach BOTH Tab A and Tab B into concurrent native AuxiliaryWindows:
    //    - Fix explicit initial position on Tab A's detached window so Tab B cascades by (+28, +28)
    //    - Both detached windows render headlessly even while the other tab is active
    //    - Pressing `Alt+i` (`ToggleKeepOpen`) and `Ctrl+p` (`TogglePreview`) inside `win_a`
    //      routes strictly to `tab_a` even while `tab_b` is active in `main_wid`!
    let _ = shell.update(ShellMessage::DockablePanel {
        window_id: Some(main_wid),
        panel_id: qr_a.clone(),
        action: DockablePanelAction::ToggleDetach,
    });
    let win_a = shell
        .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tab_a)
        .and_then(|p| p.detached_window_id)
        .expect("detached win_a");
    let _ = shell.update(ShellMessage::WindowPositionUpdated {
        window_id: win_a,
        position: Some(iced::Point::new(320.0, 240.0)),
    });

    // Close and re-open Tab B so it initializes from shared `"chan:quick_reply"` prefs and cascades!
    let _ = shell.update(ShellMessage::DockablePanel {
        window_id: Some(main_wid),
        panel_id: qr_b.clone(),
        action: DockablePanelAction::Close,
    });
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(main_wid),
        input: KeyPressInput::char("a", DomainKeyCode::KeyA),
        is_input_focused: false,
    });
    let panel_b = shell
        .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tab_b)
        .expect("reopened panel_b");
    assert!(
        panel_b.is_detached && panel_b.detached_window_id.is_some(),
        "Newly opened tab-scoped panel should inherit detached default from shell.json"
    );
    let win_b = panel_b.detached_window_id.expect("detached win_b");
    assert_ne!(win_a, win_b);
    assert_eq!(
        panel_b.detached_position,
        Some(iced::Point::new(348.0, 268.0)),
        "Concurrent detached panel must cascade by (+28.0, +28.0) from overlapping open window"
    );

    // Both detached windows render headlessly without blank fallback regardless of active tab
    assert_window_renders_headlessly(&shell, win_a).await;
    assert_window_renders_headlessly(&shell, win_b).await;

    // While `tab_b` is active in `main_wid`, send `Alt+i` (`ToggleKeepOpen`) and `Ctrl+p`
    // (`TogglePostPreview`) scoped to `win_a` -> mutates ONLY `tab_a`, leaving `tab_b` untouched!
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(tab_b)
    );
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(win_a),
        input: KeyPressInput::char("i", DomainKeyCode::KeyI).with_alt(),
        is_input_focused: true,
    });
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(win_a),
        input: KeyPressInput::char("p", DomainKeyCode::KeyP).with_ctrl(),
        is_input_focused: true,
    });
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_a))
            .is_some_and(|s| s.draft().keep_open && s.draft().preview_mode),
        "Detached window keyboard events in win_a must target tab_a"
    );
    assert!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_b))
            .is_some_and(|s| !s.draft().keep_open && !s.draft().preview_mode),
        "Detached window keyboard events in win_a must NOT leak onto tab_b"
    );

    // 4. Closing Tab A immediately closes `win_a` and stashes `tab_a`'s session with
    //    `draft.is_open == false` while preserving `draft.comment == "Draft for Tab A"`,
    //    so `ReopenClosedTab` restores the draft text closed until `a` is pressed!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::CloseTab(tab_a)));
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tab_a)
            .is_none_or(|p| !p.is_open && p.detached_window_id.is_none()),
        "Closing Tab A must immediately close its detached Quick Reply OS window"
    );
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tab_b)
            .is_some_and(|p| p.is_open && p.detached_window_id == Some(win_b)),
        "Closing Tab A must leave Tab B's detached Quick Reply untouched"
    );

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ReopenClosedTab));
    let reopened_tab_a = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("reopened_tab_a");
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, reopened_tab_a)
            .is_none_or(|p| !p.is_open),
        "Reopened tab must NOT auto-pop Quick Reply window open"
    );
    let reopened_draft = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(reopened_tab_a))
        .expect("restored TabSession");
    assert!(!reopened_draft.draft().is_open);
    assert_eq!(reopened_draft.draft().comment, "Draft for Tab A");

    // 5. Non-matching `UpdateRouteInPlace` on Tab B (e.g. navigating to NotesPlugin in-place)
    //    closes Tab B's stale detached Quick Reply OS window automatically!
    let notes_route = NotesRoute {
        slug: "switched".to_string(),
    };
    let notes_meta = shell
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .expect("notes")
        .route_meta(&notes_route);
    let _ = shell.modify_focused_tab(TabModifyOp::UpdateRouteInPlace {
        tab_id: tab_b,
        title: Some("switched".to_string()),
        kind: ShellTabKind::View(
            PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta, &notes_route).expect("encoded"),
        ),
        record_history: true,
    });
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tab_b)
            .is_none_or(|p| !p.is_open && p.detached_window_id.is_none()),
        "Cross-plugin UpdateRouteInPlace on Tab B must close its stale detached Quick Reply window"
    );
}

#[tokio::test]
async fn test_keybind_focus_selects_all_text_across_url_filter_search_rename_and_isolates_windows() {
    use scry_iced::{
        FocusSelectAllRecorder, bottom_search_input_id, filter_posts_input_id,
        focus_and_select_all_operation, sidebar_url_input_id, tab_rename_input_id,
    };

    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");

    let sandbox = TestSandbox::new("keybind_focus_select_all_and_window_isolation");
    let mut shell = create_multi_plugin_shell(&sandbox);
    let _ = shell.ensure_main_window_opened();
    let recorder = FocusSelectAllRecorder::new();

    let win1_id = shell.focused_window_id().expect("win1_id");
    let chan_tab_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("chan_tab_id");
    let board_route = ChanRoute::Board {
        board_code: "g".to_string(),
        page: 1,
        site: "4chan".to_string(),
    };
    let board_meta = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .route_meta(&board_route);
    let _ = shell.modify_focused_tab(scry_core::TabModifyOp::UpdateRouteInPlace {
        tab_id: chan_tab_id,
        title: Some("/g/ - Technology".to_string()),
        kind: ShellTabKind::View(
            PluginRoute::from_typed(CHAN_PLUGIN_ID, board_meta, &board_route).expect("encoded"),
        ),
        record_history: false,
    });

    let limits = layout::Limits::new(Size::ZERO, Size::new(1280.0, 840.0));
    let viewport = iced::Rectangle::with_size(Size::new(1280.0, 840.0));

    let make_char_event = |ch: &str, code: iced::keyboard::key::Code| {
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Character(ch.into()),
            modified_key: iced::keyboard::Key::Character(ch.into()),
            physical_key: iced::keyboard::key::Physical::Code(code),
            location: iced::keyboard::Location::Standard,
            modifiers: iced::keyboard::Modifiers::empty(),
            text: Some(ch.into()),
            repeat: false,
        })
    };

    let mut tree_win1 = Tree::empty();
    let run_op_and_type_in_window = |shell: &mut BrowserShell,
                                     wid: iced::window::Id,
                                     tree: &mut Tree,
                                     target_id: iced::widget::Id,
                                     ch: &str,
                                     code: iced::keyboard::key::Code| {
        let msgs = {
            let mut elem = shell.view_window(wid);
            tree.diff(&mut elem);
            elem.layout(tree, &renderer, &limits);
            let tree_size = tree.size;

            let mut op = focus_and_select_all_operation::<()>(target_id);
            elem.operate(
                tree,
                iced::advanced::Layout::new(tree_size),
                &viewport,
                &renderer,
                &mut op,
            );

            let mut bus = iced::advanced::shell::Bus::new();
            let mut ui_shell = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus,
            );
            elem.update(
                tree,
                &make_char_event(ch, code),
                iced::advanced::Layout::new(tree_size),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut ui_shell,
                &viewport,
            );
            drop(ui_shell);
            bus.into_iter().collect::<Vec<_>>()
        };
        for m in msgs {
            let _ = shell.update(m);
        }
    };

    // 1. Hide sidebar (`Ctrl+b`), populate URL input, then press `Ctrl+l`:
    //    unhides sidebar, targets `sidebar_url_input_id(Some(win1_id))`, and selects all text
    //    so typing "v" replaces the entire URL rather than appending at the end.
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/g/".to_string(),
    )));
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ToggleSidebar));
    assert!(!shell.is_sidebar_visible());
    let _ = recorder.take();

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(win1_id),
        input: KeyPressInput::char("l", DomainKeyCode::KeyL).with_ctrl(),
        is_input_focused: false,
    });
    assert!(shell.is_sidebar_visible());
    let recorded = recorder.take();
    assert_eq!(recorded, vec![sidebar_url_input_id(Some(win1_id))]);

    run_op_and_type_in_window(
        &mut shell,
        win1_id,
        &mut tree_win1,
        recorded[0].clone(),
        "v",
        iced::keyboard::key::Code::KeyV,
    );
    assert_eq!(
        shell.active_url_input(),
        "v",
        "Typing after Ctrl+l must replace selected URL text instead of appending"
    );

    // 2. Re-pressing `Ctrl+l` while already focused in the URL bar preserves unsaved edits
    //    and selects all current text so typing "a" replaces it cleanly.
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/sci/".to_string(),
    )));
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(win1_id),
        input: KeyPressInput::char("l", DomainKeyCode::KeyL).with_ctrl(),
        is_input_focused: true,
    });
    assert_eq!(shell.active_url_input(), "https://boards.4chan.org/sci/");
    let recorded = recorder.take();
    assert_eq!(recorded, vec![sidebar_url_input_id(Some(win1_id))]);
    run_op_and_type_in_window(
        &mut shell,
        win1_id,
        &mut tree_win1,
        recorded[0].clone(),
        "a",
        iced::keyboard::key::Code::KeyA,
    );
    assert_eq!(shell.active_url_input(), "a");

    // Blank-tab `DefaultViewMessage::FocusUrlBar` also focuses + selects all in the URL bar:
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/lit/".to_string(),
    )));
    let _ = shell.update(ShellMessage::DefaultView(DefaultViewMessage::FocusUrlBar));
    let recorded = recorder.take();
    assert_eq!(recorded, vec![sidebar_url_input_id(Some(win1_id))]);
    run_op_and_type_in_window(
        &mut shell,
        win1_id,
        &mut tree_win1,
        recorded[0].clone(),
        "m",
        iced::keyboard::key::Code::KeyM,
    );
    assert_eq!(shell.active_url_input(), "m");

    // 3. Toolbar Filter input (`f` when unfocused and `Ctrl+f` even when URL bar is focused):
    //    targets `filter_posts_input_id(Some(chan_tab_id))` and selects all existing filter text.
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Board(scry_plugin_chan::core::BoardMessage::FilterChanged(
            "thinkpad".to_string(),
        )),
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tab_id))
            .map(|s| s.search_filter()),
        Some("thinkpad")
    );

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(win1_id),
        input: KeyPressInput::char("f", DomainKeyCode::KeyF).with_ctrl(),
        is_input_focused: true,
    });
    let recorded = recorder.take();
    assert_eq!(recorded, vec![filter_posts_input_id(Some(chan_tab_id))]);
    run_op_and_type_in_window(
        &mut shell,
        win1_id,
        &mut tree_win1,
        recorded[0].clone(),
        "x",
        iced::keyboard::key::Code::KeyX,
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tab_id))
            .map(|s| s.search_filter()),
        Some("x"),
        "Typing after Ctrl+f must replace selected filter text AND leave unfocused URL bar intact"
    );
    assert_eq!(shell.active_url_input(), "m");

    // `Ctrl+f` while unfocused also selects all filter text across Thread/Catalog/Archive/Board:
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Board(scry_plugin_chan::core::BoardMessage::FilterChanged(
            "gentoo".to_string(),
        )),
    );
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(win1_id),
        input: KeyPressInput::char("f", DomainKeyCode::KeyF).with_ctrl(),
        is_input_focused: false,
    });
    let recorded = recorder.take();
    assert_eq!(recorded, vec![filter_posts_input_id(Some(chan_tab_id))]);
    run_op_and_type_in_window(
        &mut shell,
        win1_id,
        &mut tree_win1,
        recorded[0].clone(),
        "z",
        iced::keyboard::key::Code::KeyZ,
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tab_id))
            .map(|s| s.search_filter()),
        Some("z")
    );

    // Also verify `Catalog`, `Thread`, and `Archive` views mount `filter_posts_input_id(Some(chan_tab_id))`
    // and select all filter text when focused via `f`:
    for (title, route, seed_msg) in [
        (
            "/g/ - Catalog",
            ChanRoute::Catalog {
                board_code: "g".to_string(),
                site: "4chan".to_string(),
            },
            scry_plugin_chan::Message::Catalog(scry_plugin_chan::core::CatalogMessage::FilterChanged(
                "openbsd".to_string(),
            )),
        ),
        (
            "/g/ - No.100",
            ChanRoute::Thread {
                board_code: "g".to_string(),
                thread_no: 100,
                title: String::new(),
                site: "4chan".to_string(),
            },
            scry_plugin_chan::Message::PostStream(scry_plugin_chan::core::PostStreamMessage::FilterChanged(
                "plan9".to_string(),
            )),
        ),
    ] {
        let meta = shell
            .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
            .expect("chan")
            .route_meta(&route);
        let _ = shell.modify_focused_tab(scry_core::TabModifyOp::UpdateRouteInPlace {
            tab_id: chan_tab_id,
            title: Some(title.to_string()),
            kind: ShellTabKind::View(
                PluginRoute::from_typed(CHAN_PLUGIN_ID, meta, &route).expect("encoded"),
            ),
            record_history: false,
        });
        let _ = shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, seed_msg);
        let _ = recorder.take();
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: Some(win1_id),
            input: KeyPressInput::char("f", DomainKeyCode::KeyF).with_ctrl(),
            is_input_focused: false,
        });
        let rec = recorder.take();
        assert_eq!(rec, vec![filter_posts_input_id(Some(chan_tab_id))]);
        run_op_and_type_in_window(
            &mut shell,
            win1_id,
            &mut tree_win1,
            rec[0].clone(),
            "q",
            iced::keyboard::key::Code::KeyQ,
        );
        assert_eq!(
            shell
                .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
                .and_then(|t| t.get(chan_tab_id))
                .map(|s| s.search_filter()),
            Some("q"),
            "Filter input in {title} must select all text so typing replaces it"
        );
    }

    // 4. Bottom In-Page Search (`/` when unfocused, `Ctrl+Shift+f` even when another input is focused):
    //    even when closed and re-opened with a saved per-tab query, selects all query text!
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSearch));
    let _ = recorder.take();
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::QueryChanged(
        "libreboot".to_string(),
    )));
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::Close));
    assert!(!shell.is_search_open());

    // Pressing `/` while unfocused opens search bar and selects "libreboot":
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(win1_id),
        input: KeyPressInput::char("/", DomainKeyCode::Slash),
        is_input_focused: false,
    });
    assert!(shell.is_search_open());
    let recorded = recorder.take();
    assert_eq!(recorded, vec![bottom_search_input_id(Some(win1_id))]);
    run_op_and_type_in_window(
        &mut shell,
        win1_id,
        &mut tree_win1,
        recorded[0].clone(),
        "r",
        iced::keyboard::key::Code::KeyR,
    );

    // Seed multi-char query "rustacean", close search, focus URL bar, verify `/` is ignored while
    // `is_input_focused == true`, and verify `Ctrl+Shift+f` opens + focuses + selects all in Search!
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::QueryChanged(
        "rustacean".to_string(),
    )));
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::Close));
    assert!(!shell.is_search_open());
    let _ = recorder.take();

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(win1_id),
        input: KeyPressInput::char("/", DomainKeyCode::Slash),
        is_input_focused: true,
    });
    assert!(
        !shell.is_search_open() && recorder.take().is_empty(),
        "Unmodified '/' must type into focused input rather than opening search"
    );

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(win1_id),
        input: KeyPressInput::char("F", DomainKeyCode::KeyF)
            .with_ctrl()
            .with_shift(),
        is_input_focused: true,
    });
    assert!(shell.is_search_open());
    let recorded = recorder.take();
    assert_eq!(recorded, vec![bottom_search_input_id(Some(win1_id))]);
    run_op_and_type_in_window(
        &mut shell,
        win1_id,
        &mut tree_win1,
        recorded[0].clone(),
        "k",
        iced::keyboard::key::Code::KeyK,
    );
    // Re-running query check via SearchBar state: typing 'k' replaced "rustacean" with "k"
    {
        let mut elem = shell.view_window(win1_id);
        tree_win1.diff(&mut elem);
        elem.layout(&mut tree_win1, &renderer, &limits);
        let size1 = tree_win1.size;
        let mut bus = iced::advanced::shell::Bus::new();
        let mut ui_shell = iced::advanced::Shell::new(
            &iced::window::Headless,
            iced::advanced::shell::Waker::noop(),
            &mut bus,
        );
        elem.update(
            &mut tree_win1,
            &make_char_event("2", iced::keyboard::key::Code::Digit2),
            iced::advanced::Layout::new(size1),
            iced::mouse::Cursor::Unavailable,
            &renderer,
            &mut ui_shell,
            &viewport,
        );
        drop(ui_shell);
        drop(elem);
        for m in bus {
            let _ = shell.update(m);
        }
    }
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::Close));

    // 5. Inline Tab Rename (`F2` `RenameActiveTab`, `Alt+t` `NewContainer`, and `StartRename`):
    let _ = recorder.take();
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(win1_id),
        input: KeyPressInput::named(DomainNamedKey::F2, DomainKeyCode::F2),
        is_input_focused: false,
    });
    let recorded = recorder.take();
    assert_eq!(recorded, vec![tab_rename_input_id(Some(win1_id))]);
    run_op_and_type_in_window(
        &mut shell,
        win1_id,
        &mut tree_win1,
        recorded[0].clone(),
        "T",
        iced::keyboard::key::Code::KeyT,
    );
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::RenameSubmitted));
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.nodes.get(&chan_tab_id))
            .map(|n| n.title.as_str()),
        Some("T"),
        "F2 inline tab rename must select the old title so typing replaces it"
    );

    // `Alt+t` (`NewContainer`) opens inline rename with "Container" selected:
    let _ = recorder.take();
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(win1_id),
        input: KeyPressInput::char("t", DomainKeyCode::KeyT).with_alt(),
        is_input_focused: false,
    });
    let container_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container_id");
    let recorded = recorder.take();
    assert_eq!(recorded, vec![tab_rename_input_id(Some(win1_id))]);
    run_op_and_type_in_window(
        &mut shell,
        win1_id,
        &mut tree_win1,
        recorded[0].clone(),
        "W",
        iced::keyboard::key::Code::KeyW,
    );
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::RenameSubmitted));
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.nodes.get(&container_id))
            .map(|n| n.title.as_str()),
        Some("W"),
        "NewContainer must select prefilled 'Container' title so typing replaces it"
    );

    // `SidebarMessage::StartRename` also selects all text on `tab_rename_input_id(Some(win1_id))`:
    let _ = shell.modify_focused_tab(scry_core::TabModifyOp::Rename {
        tab_id: container_id,
        title: "WorkThreads".to_string(),
    });
    let _ = recorder.take();
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::StartRename(
        container_id,
    )));
    let recorded = recorder.take();
    assert_eq!(recorded, vec![tab_rename_input_id(Some(win1_id))]);
    run_op_and_type_in_window(
        &mut shell,
        win1_id,
        &mut tree_win1,
        recorded[0].clone(),
        "C",
        iced::keyboard::key::Code::KeyC,
    );
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::RenameSubmitted));
    assert_eq!(
        shell
            .focused_tree()
            .and_then(|t| t.nodes.get(&container_id))
            .map(|n| n.title.as_str()),
        Some("C"),
        "StartRename must select existing tab title so typing replaces it"
    );

    // Add a child `ChanRoute::Thread` under `container_id` so `container_id` renders `ContainerMergedView`,
    // and verify `f` focuses + selects all on `filter_posts_input_id(Some(container_id))`:
    let child_thread_route = ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 200,
        title: String::new(),
        site: "4chan".to_string(),
    };
    let child_meta = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .route_meta(&child_thread_route);
    let _ = shell.modify_focused_tab(scry_core::TabModifyOp::AddTab {
        parent_id: Some(container_id),
        title: "/g/ - No.200".to_string(),
        kind: ShellTabKind::View(
            PluginRoute::from_typed(CHAN_PLUGIN_ID, child_meta, &child_thread_route)
                .expect("encoded"),
        ),
        force_private: false,
        select: false,
    });
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::PostStream(scry_plugin_chan::core::PostStreamMessage::FilterChanged(
            "freebsd".to_string(),
        )),
    );
    let _ = recorder.take();
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(win1_id),
        input: KeyPressInput::char("f", DomainKeyCode::KeyF).with_ctrl(),
        is_input_focused: false,
    });
    let recorded = recorder.take();
    assert_eq!(recorded, vec![filter_posts_input_id(Some(container_id))]);
    run_op_and_type_in_window(
        &mut shell,
        win1_id,
        &mut tree_win1,
        recorded[0].clone(),
        "p",
        iced::keyboard::key::Code::KeyP,
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(container_id))
            .map(|s| s.search_filter()),
        Some("p"),
        "Container merged view filter input must select all text so typing replaces it"
    );

    // 6. Multi-Window Isolation (`win1_id` vs `win2_id`):
    //    Focus `win1_id`'s URL bar ("https://boards.4chan.org/a/"), spawn `win2_id`, set `win2_id`'s
    //    URL bar to "https://boards.4chan.org/b/", press `Ctrl+l` in `win2_id`, and broadcast the
    //    widget operation across BOTH `tree_win1` and `tree_win2`:
    //    `win2_id` replaces its URL on typing while `win1_id`'s URL input stays focused and un-selected!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/a/".to_string(),
    )));
    {
        let mut elem1 = shell.view_window(win1_id);
        tree_win1.diff(&mut elem1);
        elem1.layout(&mut tree_win1, &renderer, &limits);
        let size1 = tree_win1.size;
        let mut op1 = focus_and_select_all_operation::<()>(sidebar_url_input_id(Some(win1_id)));
        elem1.operate(
            &mut tree_win1,
            iced::advanced::Layout::new(size1),
            &viewport,
            &renderer,
            &mut op1,
        );
        // Move win1's cursor to end by typing '1' so win1 has "https://boards.4chan.org/a/" -> "1",
        // then set to "win1_draft" and move cursor to end via End key so win1 is focused WITHOUT selection!
        let end_ev = iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::End),
            modified_key: iced::keyboard::Key::Named(iced::keyboard::key::Named::End),
            physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::End),
            location: iced::keyboard::Location::Standard,
            modifiers: iced::keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        });
        let mut bus1 = iced::advanced::shell::Bus::new();
        let mut ui_shell1 = iced::advanced::Shell::new(
            &iced::window::Headless,
            iced::advanced::shell::Waker::noop(),
            &mut bus1,
        );
        elem1.update(
            &mut tree_win1,
            &end_ev,
            iced::advanced::Layout::new(size1),
            iced::mouse::Cursor::Unavailable,
            &renderer,
            &mut ui_shell1,
            &viewport,
        );
        drop(ui_shell1);
    }

    let _ = recorder.take();
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewWindow));
    let win2_id = shell.focused_window_id().expect("win2_id");
    assert_ne!(win1_id, win2_id);
    assert_eq!(recorder.take(), vec![sidebar_url_input_id(Some(win2_id))]);

    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/b/".to_string(),
    )));
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(win2_id),
        input: KeyPressInput::char("l", DomainKeyCode::KeyL).with_ctrl(),
        is_input_focused: false,
    });
    let win2_target = recorder.take().pop().expect("win2_target");
    assert_eq!(win2_target, sidebar_url_input_id(Some(win2_id)));

    let mut tree_win2 = Tree::empty();
    {
        let msgs2 = {
            let mut elem1 = shell.view_window(win1_id);
            tree_win1.diff(&mut elem1);
            elem1.layout(&mut tree_win1, &renderer, &limits);
            let size1 = tree_win1.size;

            let mut elem2 = shell.view_window(win2_id);
            tree_win2.diff(&mut elem2);
            elem2.layout(&mut tree_win2, &renderer, &limits);
            let size2 = tree_win2.size;

            // Broadcast the single operation across BOTH windows (matching iced winit's loop):
            let mut op = focus_and_select_all_operation::<()>(win2_target);
            elem1.operate(
                &mut tree_win1,
                iced::advanced::Layout::new(size1),
                &viewport,
                &renderer,
                &mut op,
            );
            elem2.operate(
                &mut tree_win2,
                iced::advanced::Layout::new(size2),
                &viewport,
                &renderer,
                &mut op,
            );

            // Window 2 selected all -> typing 'g' replaces "https://boards.4chan.org/b/" with "g":
            let mut bus2 = iced::advanced::shell::Bus::new();
            let mut ui_shell2 = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus2,
            );
            elem2.update(
                &mut tree_win2,
                &make_char_event("g", iced::keyboard::key::Code::KeyG),
                iced::advanced::Layout::new(size2),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut ui_shell2,
                &viewport,
            );
            drop(ui_shell2);
            bus2.into_iter().collect::<Vec<_>>()
        };
        for m in msgs2 {
            let _ = shell.update(m);
        }
        assert_eq!(shell.active_url_input(), "g");

        // Window 1 was neither unfocused nor selected -> typing 'q' in Window 1 appends 'q' to
        // "https://boards.4chan.org/a/" ("https://boards.4chan.org/a/q")!
        let msgs1 = {
            let mut elem1 = shell.view_window(win1_id);
            tree_win1.diff(&mut elem1);
            elem1.layout(&mut tree_win1, &renderer, &limits);
            let size1 = tree_win1.size;
            let mut bus1 = iced::advanced::shell::Bus::new();
            let mut ui_shell1 = iced::advanced::Shell::new(
                &iced::window::Headless,
                iced::advanced::shell::Waker::noop(),
                &mut bus1,
            );
            elem1.update(
                &mut tree_win1,
                &make_char_event("q", iced::keyboard::key::Code::KeyQ),
                iced::advanced::Layout::new(size1),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut ui_shell1,
                &viewport,
            );
            drop(ui_shell1);
            bus1.into_iter().collect::<Vec<_>>()
        };
        for m in msgs1 {
            let _ = shell.update(m);
        }
    }

    let _ = shell.update(ShellMessage::WindowFocused(win1_id));
    assert_eq!(
        shell.active_url_input(),
        "https://boards.4chan.org/a/q",
        "Background Window 1's URL input must neither lose focus nor have its text selected by Window 2's Ctrl+l"
    );
}

#[test]
fn test_all_plugin_default_keybinds_and_open_settings_ctrl_comma_validate_cleanly() {
    let sandbox = TestSandbox::new("ctrl_comma_keybind");
    let mut shell = create_multi_plugin_shell(&sandbox);

    for pid in [CHAN_PLUGIN_ID, NOTES_PLUGIN_ID] {
        let specs = match pid {
            CHAN_PLUGIN_ID => shell
                .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
                .expect("chan")
                .keybind_specs(),
            _ => shell
                .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
                .expect("notes")
                .keybind_specs(),
        };
        for spec in specs {
            let csv = spec.default_sequences.join(", ");
            assert_eq!(
                scry_core::parse_keybind_sequence_csv(&csv),
                Ok(spec.default_sequences.clone()),
                "Plugin '{pid}' action '{}' default CSV '{csv}' must validate cleanly",
                spec.action_id
            );
        }
    }

    // Typing `Ctrl+,` into a shell keybind input in Settings must parse & save cleanly rather than
    // splitting on the comma key as an incomplete CSV list:
    shell
        .settings_mut()
        .set_shell_keybind("open_settings", "Ctrl+,, F1");
    assert_eq!(
        shell.shell_settings().shell_keybinds.get("open_settings"),
        Some(&vec!["Ctrl+,".to_string(), "F1".to_string()])
    );

    shell.settings_mut().reset_shell_keybind("open_settings");
    assert!(
        !shell
            .shell_settings()
            .shell_keybinds
            .contains_key("open_settings")
    );
    assert_eq!(shell.settings().shell_keybind_draft("open_settings"), None);
}

#[tokio::test]
async fn test_unified_feed_virtual_stream_320_items_and_card_mouse_interactions() {
    use iced::advanced::shell::{Bus, Waker};
    use iced::advanced::widget::Operation;
    use iced::advanced::{Layout, Shell};
    use iced::{Element, Point, Rectangle, Widget};
    use scry_core::{FeedItem, MediaKey, NavAction, TabId};
    use scry_iced::{
        CorePluginOutcome, CorePluginSnapshot, CorePluginStateRef, CoreUpdateContext,
        PluginRouteMeta, PluginSnapshot, PluginTask, PluginView, PluginViewContext, ViewEvent,
        WidgetPlacement, find_bounds, unified_feed_card_id, unified_feed_open_btn_id,
        unified_feed_scroller_id,
    };

    #[derive(Debug, Default)]
    struct TestTimelinePlugin;

    #[derive(Default)]
    struct TestTimelineView;

    impl PluginCore for TestTimelinePlugin {
        type Route = String;
        type Settings = ();
        type Message = ();
        type TabState = Vec<FeedItem>;

        fn id(&self) -> &'static str {
            "timeline"
        }

        fn name(&self) -> &'static str {
            "Timeline"
        }

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("timeline://{route}")),
                default_title: format!("Timeline: {route}"),
                icon: "📰".to_string(),
                display_type: "Timeline".to_string(),
            }
        }

        fn parse_url(
            &mut self,
            input: &str,
            _active_route: Option<&Self::Route>,
            _is_private: bool,
        ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
            let slug = input.strip_prefix("timeline://")?;
            Some((
                NavAction::FocusOrOpen {
                    title: format!("Timeline: {slug}"),
                    route: slug.to_string(),
                    focus: true,
                },
                PluginTask::none(),
            ))
        }

        fn update(
            &mut self,
            _ctx: CoreUpdateContext,
            _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
            _msg: Self::Message,
        ) -> CorePluginOutcome<Self::Route, Self::Message> {
            CorePluginOutcome::none()
        }

        fn feed_items(
            &self,
            tab_id: TabId,
            _route: &Self::Route,
            snap: CorePluginSnapshot<'_, Self::Route, Self::TabState>,
        ) -> Vec<FeedItem> {
            snap.tab(tab_id).cloned().unwrap_or_default()
        }
    }

    impl PluginView<TestTimelinePlugin> for TestTimelineView {
        type ViewMessage = ();

        fn view<'a>(
            &'a self,
            _core: &'a TestTimelinePlugin,
            _tab_id: TabId,
            route: &String,
            _snap: PluginSnapshot<'a, String, Vec<FeedItem>>,
            ctx: PluginViewContext<'a>,
        ) -> Element<'a, ViewEvent<()>> {
            iced::widget::text(format!("Timeline {route}"))
                .color(ctx.palette.text_primary)
                .boxed()
        }
    }

    let sandbox = TestSandbox::new("unified_feed_320_tracer");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let mut router = ViewRouter::new();
    router.register_plugin(ViewPlugin::new(TestTimelinePlugin, TestTimelineView));
    router.register_plugin(NotesPlugin::new());
    let (mut shell, _) = BrowserShell::new(profile, router);

    // Create a Container folder with a Timeline child tab + a Notes child tab -> resolves to UnifiedFeed
    let container_id = shell
        .modify_focused_tab(scry_core::TabModifyOp::AddContainer {
            parent_id: None,
            title: "Cross-Plugin Feed".to_string(),
            select: true,
        })
        .0
        .expect("container_id");

    let tl_route = "stream".to_string();
    let tl_meta = shell
        .plugin::<TestTimelinePlugin>("timeline")
        .expect("timeline plugin")
        .route_meta(&tl_route);
    let tl_tab_id = shell
        .modify_focused_tab(scry_core::TabModifyOp::AddTab {
            parent_id: Some(container_id),
            title: "Main Stream".to_string(),
            kind: ShellTabKind::View(
                PluginRoute::from_typed("timeline", tl_meta, &tl_route).expect("tl route"),
            ),
            force_private: false,
            select: false,
        })
        .0
        .expect("tl_tab_id");

    let notes_route = NotesRoute {
        slug: "welcome".to_string(),
    };
    let notes_meta = shell
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .expect("notes plugin")
        .route_meta(&notes_route);
    let _notes_tab_id = shell
        .modify_focused_tab(scry_core::TabModifyOp::AddTab {
            parent_id: Some(container_id),
            title: "Welcome Note".to_string(),
            kind: ShellTabKind::View(
                PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta, &notes_route)
                    .expect("notes route"),
            ),
            force_private: false,
            select: false,
        })
        .0
        .expect("notes_tab_id");

    // Populate 320 FeedItems on tl_tab_id (newest_first = true => item 0 has highest timestamp)
    let thumb_key = MediaKey::ephemeral("feed_thumb_0.png");
    let mut img_buf = Vec::new();
    {
        let mut cursor = std::io::Cursor::new(&mut img_buf);
        let rgba = image::RgbaImage::from_pixel(32, 32, image::Rgba([40, 140, 240, 255]));
        rgba.write_to(&mut cursor, image::ImageFormat::Png)
            .expect("encode png");
    }
    shell
        .media_cache_mut()
        .store_private_bytes(&thumb_key, img_buf);

    let generated_items: Vec<FeedItem> = (0..320)
        .map(|i| FeedItem {
            id: format!("item_{i}"),
            plugin_id: "timeline".to_string(),
            plugin_badge: "📰".to_string(),
            source_tab_id: tl_tab_id,
            source_label: "Main Stream".to_string(),
            author: Some(format!("Author {i}")),
            title: Some(format!("Headline #{i}")),
            body_summary: format!("Summary body for cross-plugin feed item #{i}."),
            timestamp_unix: 2_000_000_000 - (i as i64),
            timestamp_display: format!("12:{:02}", i % 60),
            thumbnail_path: (i % 4 == 0).then(|| thumb_key.clone()),
            is_unread: i % 2 == 0,
            is_highlighted: i % 5 == 0,
            target_url: if i == 1 {
                String::new()
            } else {
                format!("timeline://article-{i}")
            },
            ..Default::default()
        })
        .collect();
    shell
        .plugin_tabs_mut::<TestTimelinePlugin>("timeline")
        .expect("timeline tabs")
        .insert(tl_tab_id, generated_items, false);

    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        container_id,
    )));
    assert_eq!(
        shell.resolved_container_view_mode(shell.focused_tree().expect("tree"), container_id),
        Some(ContainerViewMode::UnifiedFeed)
    );
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(0));

    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");
    let win_size = Size::new(1280.0, 840.0);
    let limits = layout::Limits::new(Size::ZERO, win_size);
    let viewport = Rectangle::with_size(win_size);

    let locate = |shell: &BrowserShell,
                  tree: &mut Tree,
                  target_id: iced::widget::Id|
     -> Option<WidgetPlacement> {
        let mut root = shell.view();
        tree.diff(&mut root);
        root.layout(tree, &renderer, &limits);
        let mut op = find_bounds(target_id);
        root.operate(
            tree,
            Layout::new(tree.size),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        match op.finish() {
            iced::advanced::widget::operation::Outcome::Some(p) => p,
            _ => None,
        }
    };

    let send_mouse = |shell: &mut BrowserShell,
                      tree: &mut Tree,
                      pos: Point,
                      button: iced::mouse::Button| {
        let msgs = {
            let mut root = shell.view();
            tree.diff(&mut root);
            root.layout(tree, &renderer, &limits);
            let sz = tree.size;
            let mut bus = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            let cursor = iced::mouse::Cursor::Available(pos);
            root.update(
                tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(button)),
                Layout::new(sz),
                cursor,
                &renderer,
                &mut ui_shell,
                &viewport,
            );
            root.update(
                tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(button)),
                Layout::new(sz),
                cursor,
                &renderer,
                &mut ui_shell,
                &viewport,
            );
            drop(ui_shell);
            bus.into_iter().collect::<Vec<_>>()
        };
        for m in msgs {
            let _ = shell.update(m);
        }
    };

    let mut ui_tree = Tree::empty();
    let card0_bounds = locate(&shell, &mut ui_tree, unified_feed_card_id(container_id, 0))
        .expect("card 0 mounted");
    assert!(card0_bounds.card_screen_bounds.height > 40.0);
    assert!(
        locate(&shell, &mut ui_tree, unified_feed_card_id(container_id, 180)).is_none(),
        "Offscreen item #180 in 321-item UnifiedFeed must be unmounted into virtualization spacers"
    );

    // Measure 8 focus-step layout passes once warm (confirming keyed tree reuse + cached geometry)
    let t_steps = std::time::Instant::now();
    for step_idx in 1..=8 {
        let _ = shell.update(ShellMessage::DefaultView(
            DefaultViewMessage::UnifiedFeedStream {
                container_id,
                message: scry_iced::VirtualStreamMessage::FocusItem {
                    index: step_idx,
                    sub_key: None,
                },
            },
        ));
        assert!(locate(&shell, &mut ui_tree, unified_feed_card_id(container_id, step_idx)).is_some());
    }
    let avg_step_ms = (t_steps.elapsed().as_secs_f64() * 1000.0) / 8.0;
    let step_budget_ms = if std::env::var_os("CI").is_some() {
        200.0
    } else {
        50.0
    };
    assert!(
        avg_step_ms < step_budget_ms,
        "Virtualized 321-item UnifiedFeed focus step layout must stay fast (<{step_budget_ms:.0}ms/step), got {avg_step_ms:.2}ms/step"
    );

    // 1. Left-clicking card #2's body focuses item #2 without navigating away from container_id
    let card2 = locate(&shell, &mut ui_tree, unified_feed_card_id(container_id, 2))
        .expect("card 2 mounted");
    let card2_body_pt = Point::new(
        card2.card_screen_bounds.x + 80.0,
        card2.card_screen_bounds.y + card2.card_screen_bounds.height - 14.0,
    );
    send_mouse(&mut shell, &mut ui_tree, card2_body_pt, iced::mouse::Button::Left);
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(2));
    assert_eq!(
        shell.focused_tree().expect("tree").active_tab_id,
        Some(container_id)
    );

    // 2. Middle-clicking card #3's body opens timeline://article-3 in a BACKGROUND child tab
    let card3 = locate(&shell, &mut ui_tree, unified_feed_card_id(container_id, 3))
        .expect("card 3 mounted");
    let card3_pt = Point::new(
        card3.card_screen_bounds.x + 120.0,
        card3.card_screen_bounds.y + 30.0,
    );
    let nodes_before_mid = shell.focused_tree().expect("tree").nodes.len();
    send_mouse(&mut shell, &mut ui_tree, card3_pt, iced::mouse::Button::Middle);
    assert_eq!(
        shell.focused_tree().expect("tree").nodes.len(),
        nodes_before_mid + 1,
        "Middle-click must open target URL as a new background child tab"
    );
    assert_eq!(
        shell.focused_tree().expect("tree").active_tab_id,
        Some(container_id),
        "Middle-click background open must keep UnifiedFeed container active"
    );
    assert!(
        shell
            .focused_tree()
            .expect("tree")
            .nodes
            .values()
            .any(|n| n.parent_id == Some(tl_tab_id)
                && n.kind.canonical_uri().as_deref() == Some("timeline://article-3"))
    );

    // 3. Clicking "Open →" on card #1 (which has empty target_url) focuses source_tab_id (tl_tab_id)
    let open1 = locate(&shell, &mut ui_tree, unified_feed_open_btn_id(container_id, 1))
        .expect("open button 1 mounted");
    let open1_pt = Point::new(
        open1.card_screen_bounds.x + open1.card_screen_bounds.width * 0.5,
        open1.card_screen_bounds.y + open1.card_screen_bounds.height * 0.5,
    );
    send_mouse(&mut shell, &mut ui_tree, open1_pt, iced::mouse::Button::Left);
    assert_eq!(
        shell.focused_tree().expect("tree").active_tab_id,
        Some(tl_tab_id),
        "Clicking Open -> when target_url is empty must focus source_tab_id"
    );

    // Switch back to container_id and click "Open →" on card #2 -> opens timeline://article-2 as focused child tab!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        container_id,
    )));
    let open2 = locate(&shell, &mut ui_tree, unified_feed_open_btn_id(container_id, 2))
        .expect("open button 2 mounted");
    let open2_pt = Point::new(
        open2.card_screen_bounds.x + open2.card_screen_bounds.width * 0.5,
        open2.card_screen_bounds.y + open2.card_screen_bounds.height * 0.5,
    );
    send_mouse(&mut shell, &mut ui_tree, open2_pt, iced::mouse::Button::Left);
    let active_after_open = shell
        .focused_tree()
        .expect("tree")
        .get_active_tab()
        .expect("active child tab");
    assert_eq!(active_after_open.parent_id, Some(tl_tab_id));
    assert_eq!(
        active_after_open.kind.canonical_uri().as_deref(),
        Some("timeline://article-2")
    );

    // 4. Scrolling UnifiedFeed viewport via Scrollable clamps focused_idx symmetrically into viewport
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        container_id,
    )));
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(2));
    {
        struct ScrollDown {
            target: iced::widget::Id,
        }
        impl Operation<()> for ScrollDown {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
                operate(self);
            }
            fn scrollable(
                &mut self,
                id: Option<&iced::widget::Id>,
                bounds: Rectangle,
                content: Size,
                _translation: iced::Vector,
                state: &mut dyn iced::advanced::widget::operation::Scrollable,
            ) {
                if id == Some(&self.target) {
                    state.scroll_by(
                        iced::widget::operation::scrollable::AbsoluteOffset { x: 0.0, y: 1800.0 },
                        iced::widget::operation::Animation::Instant,
                        bounds,
                        content,
                    );
                }
            }
        }
        let msgs = {
            let mut root = shell.view();
            ui_tree.diff(&mut root);
            root.layout(&mut ui_tree, &renderer, &limits);
            let sz = ui_tree.size;
            let mut op = ScrollDown {
                target: unified_feed_scroller_id(container_id),
            };
            root.operate(
                &mut ui_tree,
                Layout::new(sz),
                &viewport,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            let mut bus = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            root.update(
                &mut ui_tree,
                &iced::Event::Window(iced::window::Event::RedrawRequested(
                    std::time::Instant::now(),
                )),
                Layout::new(sz),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut ui_shell,
                &viewport,
            );
            drop(ui_shell);
            bus.into_iter().collect::<Vec<_>>()
        };
        for m in msgs {
            let _ = shell.update(m);
        }
    }
    let clamped_focus = shell.unified_feed_focused_idx(container_id).unwrap_or(0);
    assert!(
        clamped_focus > 5,
        "Scrolling UnifiedFeed down by 1800px must clamp focused_idx into visible viewport, got {clamped_focus}"
    );
}

#[test]
fn test_unified_feed_history_eviction_and_private_tab_and_window_immediate_purge() {
    use scry_core::{MAX_CLOSED_TABS, TabModifyOp};
    use scry_iced::VirtualStreamMessage;

    let sandbox = TestSandbox::new("unified_feed_privacy_and_eviction");
    let mut shell = create_multi_plugin_shell(&sandbox);
    let main_wid = iced::window::Id::unique();
    let _ = shell.update(ShellMessage::MainWindowOpened(main_wid));

    // 1. Normal Container UnifiedFeed: stash on close, restore on reopen, prune on eviction
    let pub_cid = shell
        .modify_focused_tab(TabModifyOp::AddContainer {
            parent_id: None,
            title: "Public Feed".to_string(),
            select: true,
        })
        .0
        .expect("pub_cid");
    let notes_route = NotesRoute {
        slug: "welcome".to_string(),
    };
    let notes_meta = shell
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .expect("notes")
        .route_meta(&notes_route);
    for idx in 0..5 {
        let _ = shell.modify_focused_tab(TabModifyOp::AddTab {
            parent_id: Some(pub_cid),
            title: format!("Welcome {idx}"),
            kind: ShellTabKind::View(
                PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta.clone(), &notes_route)
                    .expect("notes route"),
            ),
            force_private: false,
            select: false,
        });
    }

    let _ = shell.update(ShellMessage::DefaultView(
        DefaultViewMessage::SetContainerMode(pub_cid, ContainerViewMode::UnifiedFeed),
    ));
    let _ = shell.update(ShellMessage::DefaultView(
        DefaultViewMessage::UnifiedFeedStream {
            container_id: pub_cid,
            message: VirtualStreamMessage::FocusItem {
                index: 3,
                sub_key: None,
            },
        },
    ));
    assert_eq!(shell.unified_feed_focused_idx(pub_cid), Some(3));

    // Close normal container -> remains stashed for ClosedTabEntry undo
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::CloseTab(pub_cid)));
    assert!(shell.has_unified_feed_state(pub_cid));
    assert_eq!(shell.unified_feed_focused_idx(pub_cid), None);

    // Reopen closed container -> restores focused_idx == 3!
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::ReopenClosedTab));
    assert_eq!(shell.unified_feed_focused_idx(pub_cid), Some(3));

    // Close again and evict via MAX_CLOSED_TABS overflow -> state is pruned from memory!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::CloseTab(pub_cid)));
    assert!(shell.has_unified_feed_state(pub_cid));
    for i in 0..=MAX_CLOSED_TABS {
        let tid = shell
            .modify_focused_tab(TabModifyOp::AddTab {
                parent_id: None,
                title: format!("Evict {i}"),
                kind: ShellTabKind::View(
                    PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta.clone(), &notes_route)
                        .expect("route"),
                ),
                force_private: false,
                select: false,
            })
            .0
            .expect("tid");
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::CloseTab(tid)));
    }
    assert!(
        !shell.has_unified_feed_state(pub_cid),
        "Evicting a closed container from history must prune its UnifiedFeed VirtualStream state"
    );

    // Also verify explicit SidebarMessage::ClearClosedTabs prunes stashed container state
    let pub_cid2 = shell
        .modify_focused_tab(TabModifyOp::AddContainer {
            parent_id: None,
            title: "Public Feed 2".to_string(),
            select: true,
        })
        .0
        .expect("pub_cid2");
    let _ = shell.modify_focused_tab(TabModifyOp::AddTab {
        parent_id: Some(pub_cid2),
        title: "Welcome 2".to_string(),
        kind: ShellTabKind::View(
            PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta.clone(), &notes_route)
                .expect("notes route"),
        ),
        force_private: false,
        select: false,
    });
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::CloseTab(pub_cid2)));
    assert!(shell.has_unified_feed_state(pub_cid2));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::ClearClosedTabs));
    assert!(!shell.has_unified_feed_state(pub_cid2));

    // 2. PrivateTab Container in normal window + two PrivateWindows:
    // Open two PrivateWindows first so `all_private_closed` stays false when closing a single PrivateTab container!
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewPrivateWindow));
    let pw1_id = shell.focused_window_id().expect("pw1");
    let pw1_cid = shell
        .modify_focused_tab(TabModifyOp::AddContainer {
            parent_id: None,
            title: "PW1 Feed".to_string(),
            select: true,
        })
        .0
        .expect("pw1_cid");
    let _ = shell.modify_focused_tab(TabModifyOp::AddTab {
        parent_id: Some(pw1_cid),
        title: "Secret Note 1".to_string(),
        kind: ShellTabKind::View(
            PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta.clone(), &notes_route)
                .expect("notes route"),
        ),
        force_private: true,
        select: false,
    });
    assert!(shell.has_unified_feed_state(pw1_cid));

    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::NewPrivateWindow));
    let pw2_id = shell.focused_window_id().expect("pw2");
    let pw2_cid = shell
        .modify_focused_tab(TabModifyOp::AddContainer {
            parent_id: None,
            title: "PW2 Feed".to_string(),
            select: true,
        })
        .0
        .expect("pw2_cid");
    let _ = shell.modify_focused_tab(TabModifyOp::AddTab {
        parent_id: Some(pw2_cid),
        title: "Secret Note 2".to_string(),
        kind: ShellTabKind::View(
            PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta.clone(), &notes_route)
                .expect("notes route"),
        ),
        force_private: true,
        select: false,
    });
    assert!(shell.has_unified_feed_state(pw2_cid));

    // Focus normal window and create TWO PrivateTab containers (`priv_cid_closed` and `priv_cid_live`)
    let _ = shell.update(ShellMessage::WindowFocused(main_wid));
    let priv_cid_closed = shell
        .modify_focused_tab(TabModifyOp::AddTab {
            parent_id: None,
            title: "Private Container To Close".to_string(),
            kind: ShellTabKind::Container,
            force_private: true,
            select: true,
        })
        .0
        .expect("priv_cid_closed");
    let _ = shell.modify_focused_tab(TabModifyOp::AddTab {
        parent_id: Some(priv_cid_closed),
        title: "Private Child".to_string(),
        kind: ShellTabKind::View(
            PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta.clone(), &notes_route)
                .expect("notes route"),
        ),
        force_private: true,
        select: false,
    });
    let priv_cid_live = shell
        .modify_focused_tab(TabModifyOp::AddTab {
            parent_id: None,
            title: "Private Container Staying Open".to_string(),
            kind: ShellTabKind::Container,
            force_private: true,
            select: false,
        })
        .0
        .expect("priv_cid_live");
    assert!(shell.has_unified_feed_state(priv_cid_closed));
    assert!(shell.has_unified_feed_state(priv_cid_live));

    // Close `priv_cid_closed` -> MUST be purged immediately from memory even while pw1, pw2, and priv_cid_live remain open!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::CloseTab(
        priv_cid_closed,
    )));
    assert!(
        !shell.has_unified_feed_state(priv_cid_closed),
        "Closing a PrivateTab container must purge its UnifiedFeed state immediately from memory"
    );
    assert!(shell.has_unified_feed_state(priv_cid_live));

    // Close pw1, then close pw2 (the LAST PrivateWindow, while priv_cid_live is still open in normal window!)
    let _ = shell.update(ShellMessage::WindowClosed(pw1_id));
    let _ = shell.update(ShellMessage::WindowClosed(pw2_id));
    assert!(
        !shell.has_unified_feed_state(pw1_cid) && !shell.has_unified_feed_state(pw2_cid),
        "Closing the last PrivateWindow must immediately purge all PrivateWindow UnifiedFeed states"
    );
    assert!(
        shell.has_unified_feed_state(priv_cid_live),
        "Live PrivateTab container in normal window must remain intact until closed"
    );

    // Finally close priv_cid_live -> purged immediately!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::CloseTab(
        priv_cid_live,
    )));
    assert!(!shell.has_unified_feed_state(priv_cid_live));
}

#[tokio::test]
async fn test_unified_feed_scoped_keyboard_navigation_and_plugin_non_interference() {
    use iced::advanced::Widget as _;
    use iced::advanced::layout::{self, Layout};
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::shell::{Bus, Waker};
    use iced::advanced::widget::{Operation, Tree};
    use iced::advanced::{Shell, widget};
    use iced::{Element, Rectangle, Size, Widget};
    use scry_core::{
        DomainKeyCode, DomainNamedKey, FeedItem, KeyPressInput, NavAction, TabId, TabModifyOp,
    };
    use scry_iced::{
        CorePluginOutcome, CorePluginSnapshot, CorePluginStateRef, CoreUpdateContext,
        PluginRouteMeta, PluginSnapshot, PluginTask, PluginView, PluginViewContext,
        ScrollAlignmentMode, ViewEvent, ViewPlugin, VirtualStreamMessage, WidgetPlacement,
        find_bounds, unified_feed_card_id, unified_feed_scroller_id,
    };

    #[derive(Debug, Default)]
    struct ScopedTimelinePlugin;

    #[derive(Default)]
    struct ScopedTimelineView;

    impl PluginCore for ScopedTimelinePlugin {
        type Route = String;
        type Settings = ();
        type Message = ();
        type TabState = Vec<FeedItem>;

        fn id(&self) -> &'static str {
            "timeline"
        }

        fn name(&self) -> &'static str {
            "Timeline"
        }

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("timeline://{route}")),
                default_title: format!("Timeline: {route}"),
                icon: "📰".to_string(),
                display_type: "Timeline".to_string(),
            }
        }

        fn parse_url(
            &mut self,
            input: &str,
            _active_route: Option<&Self::Route>,
            _is_private: bool,
        ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
            let slug = input.strip_prefix("timeline://")?;
            Some((
                NavAction::FocusOrOpen {
                    title: format!("Timeline: {slug}"),
                    route: slug.to_string(),
                    focus: true,
                },
                PluginTask::none(),
            ))
        }

        fn update(
            &mut self,
            _ctx: CoreUpdateContext,
            _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
            _msg: Self::Message,
        ) -> CorePluginOutcome<Self::Route, Self::Message> {
            CorePluginOutcome::none()
        }

        fn feed_items(
            &self,
            tab_id: TabId,
            _route: &Self::Route,
            snap: CorePluginSnapshot<'_, Self::Route, Self::TabState>,
        ) -> Vec<FeedItem> {
            snap.tab(tab_id).cloned().unwrap_or_default()
        }
    }

    impl PluginView<ScopedTimelinePlugin> for ScopedTimelineView {
        type ViewMessage = ();

        fn view<'a>(
            &'a self,
            _core: &'a ScopedTimelinePlugin,
            _tab_id: TabId,
            route: &String,
            _snap: PluginSnapshot<'a, String, Vec<FeedItem>>,
            ctx: PluginViewContext<'a>,
        ) -> Element<'a, ViewEvent<()>> {
            iced::widget::text(format!("Timeline {route}"))
                .color(ctx.palette.text_primary)
                .boxed()
        }
    }

    let sandbox = TestSandbox::new("unified_feed_scoped_keybinds");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let mut router = ViewRouter::new();
    router.register_plugin(ViewPlugin::new(ScopedTimelinePlugin, ScopedTimelineView));
    router.register_plugin(NotesPlugin::new());
    router.register_plugin(ChanPlugin::new_plugin());
    let (mut shell, _) = BrowserShell::new(profile, router);

    // 1. Mixed Container in UnifiedFeed mode with 320 timeline items + 1 note item (321 total)
    let container_id = shell
        .modify_focused_tab(TabModifyOp::AddContainer {
            parent_id: None,
            title: "Triage Feed".to_string(),
            select: true,
        })
        .0
        .expect("container_id");

    let tl_route = "inbox".to_string();
    let tl_meta = shell
        .plugin::<ScopedTimelinePlugin>("timeline")
        .expect("timeline")
        .route_meta(&tl_route);
    let tl_tab_id = shell
        .modify_focused_tab(TabModifyOp::AddTab {
            parent_id: Some(container_id),
            title: "Inbox".to_string(),
            kind: ShellTabKind::View(
                PluginRoute::from_typed("timeline", tl_meta, &tl_route).expect("tl route"),
            ),
            force_private: false,
            select: false,
        })
        .0
        .expect("tl_tab_id");

    let notes_route = NotesRoute {
        slug: "welcome".to_string(),
    };
    let notes_meta = shell
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .expect("notes")
        .route_meta(&notes_route);
    let notes_tab_id = shell
        .modify_focused_tab(TabModifyOp::AddTab {
            parent_id: Some(container_id),
            title: "Welcome Note".to_string(),
            kind: ShellTabKind::View(
                PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta, &notes_route)
                    .expect("notes route"),
            ),
            force_private: false,
            select: false,
        })
        .0
        .expect("notes_tab_id");

    let items: Vec<FeedItem> = (0..320)
        .map(|i| FeedItem {
            id: format!("item_{i}"),
            plugin_id: "timeline".to_string(),
            plugin_badge: "📰".to_string(),
            source_tab_id: tl_tab_id,
            source_label: "Inbox".to_string(),
            author: Some(format!("Author {i}")),
            title: Some(format!("Story #{i}")),
            body_summary: format!("Body summary line for virtualized triage item #{i}."),
            timestamp_unix: 2_000_000_000 - (i as i64),
            timestamp_display: format!("10:{:02}", i % 60),
            thumbnail_path: None,
            is_unread: false,
            is_highlighted: false,
            target_url: format!("timeline://story-{i}"),
            ..Default::default()
        })
        .collect();
    shell
        .plugin_tabs_mut::<ScopedTimelinePlugin>("timeline")
        .expect("timeline tabs")
        .insert(tl_tab_id, items, false);

    // Also add a standalone ChanPlugin Thread tab + a homogeneous ChanPlugin Container tab
    let chan_route = scry_plugin_chan::model::tab::ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 500100,
        title: "Rust Thread".to_string(),
        site: "4chan".to_string(),
    };
    let chan_meta = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .route_meta(&chan_route);
    let chan_tab_id = shell
        .modify_focused_tab(TabModifyOp::AddTab {
            parent_id: None,
            title: "/g/ - Rust Thread".to_string(),
            kind: ShellTabKind::View(
                PluginRoute::from_typed(CHAN_PLUGIN_ID, chan_meta.clone(), &chan_route)
                    .expect("chan route"),
            ),
            force_private: false,
            select: false,
        })
        .0
        .expect("chan_tab_id");

    let sample_thread = Thread {
        posts: vec![
            Post {
                no: 500100,
                resto: 0,
                time: 1_710_000_100,
                name: "Anonymous".to_string(),
                com: Some("First post".to_string()),
                ..Default::default()
            },
            Post {
                no: 500101,
                resto: 500100,
                time: 1_710_000_200,
                name: "Anonymous".to_string(),
                com: Some("Second post".to_string()),
                ..Default::default()
            },
            Post {
                no: 500102,
                resto: 500100,
                time: 1_710_000_300,
                name: "Anonymous".to_string(),
                com: Some("Third post".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &repo,
            false,
            chan_tab_id,
            "g",
            500100,
            false,
            Ok(sample_thread.clone()),
        ),
    );

    let hom_cid = shell
        .modify_focused_tab(TabModifyOp::AddContainer {
            parent_id: None,
            title: "Chan Homogeneous".to_string(),
            select: false,
        })
        .0
        .expect("hom_cid");
    let hom_child_id = shell
        .modify_focused_tab(TabModifyOp::AddTab {
            parent_id: Some(hom_cid),
            title: "/g/ - Hom Child".to_string(),
            kind: ShellTabKind::View(
                PluginRoute::from_typed(CHAN_PLUGIN_ID, chan_meta, &chan_route)
                    .expect("chan route"),
            ),
            force_private: false,
            select: false,
        })
        .0
        .expect("hom_child_id");
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &repo,
            false,
            hom_child_id,
            "g",
            500100,
            false,
            Ok(sample_thread),
        ),
    );

    // Select the UnifiedFeed container
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        container_id,
    )));
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(0));

    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");
    let win_size = Size::new(1280.0, 720.0);
    let limits = layout::Limits::new(Size::ZERO, win_size);
    let viewport = Rectangle::with_size(win_size);

    let locate = |shell: &BrowserShell,
                  tree: &mut Tree,
                  target_id: iced::widget::Id|
     -> Option<WidgetPlacement> {
        let mut root = shell.view();
        tree.diff(&mut root);
        root.layout(tree, &renderer, &limits);
        let mut op = find_bounds(target_id);
        root.operate(
            tree,
            Layout::new(tree.size),
            &viewport,
            &renderer,
            &mut widget::operation::black_box(&mut op),
        );
        match op.finish() {
            widget::operation::Outcome::Some(p) => p,
            _ => None,
        }
    };

    let pump_redraw = |shell: &mut BrowserShell, tree: &mut Tree| {
        let msgs = {
            let mut root = shell.view();
            tree.diff(&mut root);
            root.layout(tree, &renderer, &limits);
            let sz = tree.size;
            let mut bus = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            root.update(
                tree,
                &iced::Event::Window(iced::window::Event::RedrawRequested(
                    std::time::Instant::now(),
                )),
                Layout::new(sz),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut ui_shell,
                &viewport,
            );
            drop(ui_shell);
            bus.into_iter().collect::<Vec<_>>()
        };
        for m in msgs {
            let _ = shell.update(m);
        }
    };

    let settle_step = |shell: &mut BrowserShell,
                       tree: &mut Tree,
                       cid: TabId,
                       mode: ScrollAlignmentMode| {
        let scroller = unified_feed_scroller_id(cid);
        for clear_realign in [false, true] {
            let Some(f_idx) = shell.unified_feed_focused_idx(cid) else {
                return;
            };
            let placement = locate(shell, tree, unified_feed_card_id(cid, f_idx));
            let prev_y = shell.unified_feed_scroll_y(cid).unwrap_or(0.0);
            let _ = shell.update(ShellMessage::DefaultView(
                DefaultViewMessage::UnifiedFeedStream {
                    container_id: cid,
                    message: VirtualStreamMessage::BoundsResolved {
                        placement,
                        mode,
                        clear_realign,
                    },
                },
            ));
            let new_y = shell.unified_feed_scroll_y(cid).unwrap_or(0.0);
            let dy = new_y - prev_y;
            if dy.abs() > 0.1 {
                struct ScrollByY {
                    target: iced::widget::Id,
                    dy: f32,
                }
                impl Operation<()> for ScrollByY {
                    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
                        operate(self);
                    }
                    fn scrollable(
                        &mut self,
                        id: Option<&iced::widget::Id>,
                        bounds: Rectangle,
                        content: Size,
                        _translation: iced::Vector,
                        state: &mut dyn widget::operation::Scrollable,
                    ) {
                        if id == Some(&self.target) {
                            state.scroll_by(
                                iced::widget::operation::scrollable::AbsoluteOffset {
                                    x: 0.0,
                                    y: self.dy,
                                },
                                iced::widget::operation::Animation::Instant,
                                bounds,
                                content,
                            );
                        }
                    }
                }
                {
                    let mut root = shell.view();
                    tree.diff(&mut root);
                    root.layout(tree, &renderer, &limits);
                    let mut op = ScrollByY {
                        target: scroller.clone(),
                        dy,
                    };
                    root.operate(
                        tree,
                        Layout::new(tree.size),
                        &viewport,
                        &renderer,
                        &mut widget::operation::black_box(&mut op),
                    );
                }
                pump_redraw(shell, tree);
            }
        }
    };

    let snap_scroller = |shell: &mut BrowserShell, tree: &mut Tree, cid: TabId, to_end: bool| {
        struct SnapRel {
            target: iced::widget::Id,
            to_end: bool,
        }
        impl Operation<()> for SnapRel {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
                operate(self);
            }
            fn scrollable(
                &mut self,
                id: Option<&iced::widget::Id>,
                bounds: Rectangle,
                content: Size,
                _translation: iced::Vector,
                state: &mut dyn widget::operation::Scrollable,
            ) {
                if id == Some(&self.target) {
                    let rel = if self.to_end {
                        iced::widget::operation::scrollable::RelativeOffset::END
                    } else {
                        iced::widget::operation::scrollable::RelativeOffset::START
                    };
                    state.snap_to(
                        rel.into(),
                        iced::widget::operation::Animation::Instant,
                        bounds,
                        content,
                    );
                }
            }
        }
        {
            let mut root = shell.view();
            tree.diff(&mut root);
            root.layout(tree, &renderer, &limits);
            let mut op = SnapRel {
                target: unified_feed_scroller_id(cid),
                to_end,
            };
            root.operate(
                tree,
                Layout::new(tree.size),
                &viewport,
                &renderer,
                &mut widget::operation::black_box(&mut op),
            );
        }
        pump_redraw(shell, tree);
    };

    let mut ui_tree = Tree::empty();
    pump_redraw(&mut shell, &mut ui_tree);

    // 2. Step down 14 times with 'j' -> focused_idx == 14, scrolled into view
    for _ in 0..14 {
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: None,
            input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
            is_input_focused: false,
        });
        settle_step(
            &mut shell,
            &mut ui_tree,
            container_id,
            ScrollAlignmentMode::FocusStep { is_down: true },
        );
    }
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(14));
    assert!(
        shell.unified_feed_scroll_y(container_id).unwrap_or(0.0) > 100.0,
        "Stepping to card #14 must scroll UnifiedFeed downward"
    );
    let card14 = locate(&shell, &mut ui_tree, unified_feed_card_id(container_id, 14))
        .expect("card 14 mounted");
    assert!(
        card14.card_screen_bounds.y >= card14.viewport_screen_bounds.y - 1.0
            && card14.card_screen_bounds.y + card14.card_screen_bounds.height
                <= card14.viewport_screen_bounds.y + card14.viewport_screen_bounds.height + 1.0,
        "Card #14 must be scrolled cleanly inside viewport: {:?}",
        card14
    );

    // Step backward twice with 'k' -> focused_idx == 12, and ArrowDown/ArrowUp scroll viewport +/-80px
    for _ in 0..2 {
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: None,
            input: KeyPressInput::char("k", DomainKeyCode::KeyK),
            is_input_focused: false,
        });
    }
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(12));
    let scroll_before_arrow = shell
        .shell_core()
        .unified_feed_stream(container_id)
        .map_or(0.0, |s| s.scroll_y);
    let arrow_down_task = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::ArrowDown, DomainKeyCode::ArrowDown),
        is_input_focused: false,
    });
    assert!(
        arrow_down_task.units() > 0,
        "ArrowDown on UnifiedFeed must emit a scrollable::scroll_by Task"
    );
    assert!(
        shell
            .shell_core()
            .unified_feed_stream(container_id)
            .map_or(0.0, |s| s.scroll_y)
            > scroll_before_arrow,
        "ArrowDown must scroll UnifiedFeed viewport downward"
    );
    let arrow_up_task = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::ArrowUp, DomainKeyCode::ArrowUp),
        is_input_focused: false,
    });
    assert!(arrow_up_task.units() > 0);

    // Jump to bottom with 'G' -> focused_idx == 320 (last of 321 items) and tail card mounted in view
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("G", DomainKeyCode::KeyG).with_shift(),
        is_input_focused: false,
    });
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(320));
    snap_scroller(&mut shell, &mut ui_tree, container_id, true);
    let card320 = locate(&shell, &mut ui_tree, unified_feed_card_id(container_id, 320))
        .expect("tail card 320 mounted after G");
    assert!(
        card320.card_screen_bounds.y + card320.card_screen_bounds.height
            <= card320.viewport_screen_bounds.y + card320.viewport_screen_bounds.height + 2.0
    );

    // Jump to top with single-stroke 'g' -> focused_idx == 0
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(0));
    assert_eq!(shell.unified_feed_scroll_y(container_id), Some(0.0));
    snap_scroller(&mut shell, &mut ui_tree, container_id, false);

    // 'End' and 'Home' also jump to bottom and top
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::End, DomainKeyCode::End),
        is_input_focused: false,
    });
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(320));
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::Home, DomainKeyCode::Home),
        is_input_focused: false,
    });
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(0));

    // 3. Input-focused & modal-overlay guard on UnifiedFeed
    for blocked in [
        KeyPressInput::char("j", DomainKeyCode::KeyJ),
        KeyPressInput::char("G", DomainKeyCode::KeyG).with_shift(),
        KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
        KeyPressInput::char("o", DomainKeyCode::KeyO),
    ] {
        let _ = shell.update(ShellMessage::KeyPressed {
            window_id: None,
            input: blocked,
            is_input_focused: true,
        });
    }
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(0));
    assert_eq!(
        shell.focused_tree().expect("tree").active_tab_id,
        Some(container_id)
    );

    // Open closed-history chrome overlay -> stream keys are suppressed while modal overlay is open
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::ToggleHistory));
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(
        shell.unified_feed_focused_idx(container_id),
        Some(0),
        "Modal history overlay must suppress UnifiedFeed stream keybinds"
    );
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::CloseOverlay));

    // 4. 'Enter' and 'o' open the focused FeedItem as a focused child tab
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(2));
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::named(DomainNamedKey::Enter, DomainKeyCode::Enter),
        is_input_focused: false,
    });
    let opened_enter = shell
        .focused_tree()
        .expect("tree")
        .get_active_tab()
        .expect("active tab");
    assert_eq!(opened_enter.parent_id, Some(tl_tab_id));
    assert_eq!(
        opened_enter.kind.canonical_uri().as_deref(),
        Some("timeline://story-2")
    );

    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        container_id,
    )));
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(3));
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("o", DomainKeyCode::KeyO),
        is_input_focused: false,
    });
    let opened_o = shell
        .focused_tree()
        .expect("tree")
        .get_active_tab()
        .expect("active tab");
    assert_eq!(opened_o.parent_id, Some(tl_tab_id));
    assert_eq!(
        opened_o.kind.canonical_uri().as_deref(),
        Some("timeline://story-3")
    );

    // 5. Non-interference on ViewPlugin tabs & homogeneous containers
    // 5a. ChanPlugin Thread tab: 'j' moves ChanPlugin focus 0 -> 1, single 'g' jumps ChanPlugin 1 -> 0,
    //     while UnifiedFeed container focus stays untouched at 3!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        chan_tab_id,
    )));
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tab_id))
            .map(|s| s.focused_idx()),
        Some(1)
    );
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(3));

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("g", DomainKeyCode::KeyG),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(chan_tab_id))
            .map(|s| s.focused_idx()),
        Some(0),
        "Single 'g' on ChanPlugin tab must execute ChanPlugin NavigateTop without UnifiedFeed 'g g' interference"
    );

    // 5b. NotesPlugin tab: 'j' and 'o' do not touch UnifiedFeed, and 'a' triggers NotesPlugin new_note
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        notes_tab_id,
    )));
    let tab_count_before = shell.focused_tree().expect("tree").nodes.len();
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("o", DomainKeyCode::KeyO),
        is_input_focused: false,
    });
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(3));
    assert_eq!(
        shell.focused_tree().expect("tree").nodes.len(),
        tab_count_before
    );
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("a", DomainKeyCode::KeyA),
        is_input_focused: false,
    });
    assert_eq!(
        shell.focused_tree().expect("tree").nodes.len(),
        tab_count_before + 1,
        "NotesPlugin 'a' (new_note) must remain unaffected"
    );

    // 5c. Homogeneous ChanPlugin container: in PluginMerged mode 'j' drives ChanPlugin;
    //     when explicitly switched to UnifiedFeed mode, 'j' drives UnifiedFeed instead!
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(hom_cid)));
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(hom_cid))
            .map(|s| s.focused_idx()),
        Some(1)
    );
    let _ = shell.update(ShellMessage::DefaultView(
        DefaultViewMessage::SetContainerMode(hom_cid, ContainerViewMode::UnifiedFeed),
    ));
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("j", DomainKeyCode::KeyJ),
        is_input_focused: false,
    });
    assert_eq!(
        shell.unified_feed_focused_idx(hom_cid),
        Some(1),
        "Homogeneous container switched to UnifiedFeed mode must route 'j' to UnifiedFeed"
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(hom_cid))
            .map(|s| s.focused_idx()),
        Some(1),
        "ChanPlugin merged container focus must not advance while container is in UnifiedFeed mode"
    );
}

#[tokio::test]
async fn test_unified_feed_search_bar_match_counts_badges_and_offscreen_jump() {
    use iced::advanced::Widget as _;
    use iced::advanced::layout::{self, Layout};
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::shell::{Bus, Waker};
    use iced::advanced::widget::{Operation, Tree};
    use iced::advanced::{Shell, widget};
    use iced::{Element, Rectangle, Size, Widget};
    use scry_core::{
        DomainKeyCode, FeedItem, KeyPressInput, NavAction, TabId, TabModifyOp,
    };
    use scry_iced::{
        CorePluginOutcome, CorePluginSnapshot, CorePluginStateRef, CoreUpdateContext,
        FocusSelectAllRecorder, PluginRouteMeta, PluginSnapshot, PluginTask, PluginView,
        PluginViewContext, ScrollAlignmentMode, SearchStatus, ViewEvent, ViewPlugin,
        VirtualStreamMessage, WidgetPlacement, bottom_search_input_id, find_bounds,
        unified_feed_card_id, unified_feed_scroller_id,
    };

    #[derive(Debug, Default)]
    struct SearchTimelinePlugin;

    #[derive(Default)]
    struct SearchTimelineView;

    impl PluginCore for SearchTimelinePlugin {
        type Route = String;
        type Settings = ();
        type Message = ();
        type TabState = Vec<FeedItem>;

        fn id(&self) -> &'static str {
            "timeline"
        }

        fn name(&self) -> &'static str {
            "Timeline"
        }

        fn route_meta(&self, route: &Self::Route) -> PluginRouteMeta {
            PluginRouteMeta {
                canonical_uri: Some(format!("timeline://{route}")),
                default_title: format!("Timeline: {route}"),
                icon: "📰".to_string(),
                display_type: "Timeline".to_string(),
            }
        }

        fn parse_url(
            &mut self,
            input: &str,
            _active_route: Option<&Self::Route>,
            _is_private: bool,
        ) -> Option<(NavAction<Self::Route>, PluginTask<Self::Message>)> {
            let slug = input.strip_prefix("timeline://")?;
            Some((
                NavAction::FocusOrOpen {
                    title: format!("Timeline: {slug}"),
                    route: slug.to_string(),
                    focus: true,
                },
                PluginTask::none(),
            ))
        }

        fn update(
            &mut self,
            _ctx: CoreUpdateContext,
            _state: CorePluginStateRef<'_, Self::Route, Self::TabState>,
            _msg: Self::Message,
        ) -> CorePluginOutcome<Self::Route, Self::Message> {
            CorePluginOutcome::none()
        }

        fn feed_items(
            &self,
            tab_id: TabId,
            _route: &Self::Route,
            snap: CorePluginSnapshot<'_, Self::Route, Self::TabState>,
        ) -> Vec<FeedItem> {
            snap.tab(tab_id).cloned().unwrap_or_default()
        }
    }

    impl PluginView<SearchTimelinePlugin> for SearchTimelineView {
        type ViewMessage = ();

        fn view<'a>(
            &'a self,
            _core: &'a SearchTimelinePlugin,
            _tab_id: TabId,
            route: &String,
            _snap: PluginSnapshot<'a, String, Vec<FeedItem>>,
            ctx: PluginViewContext<'a>,
        ) -> Element<'a, ViewEvent<()>> {
            iced::widget::text(format!("Timeline {route}"))
                .color(ctx.palette.text_primary)
                .boxed()
        }
    }

    let sandbox = TestSandbox::new("unified_feed_search_bar");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let mut router = ViewRouter::new();
    router.register_plugin(ViewPlugin::new(SearchTimelinePlugin, SearchTimelineView));
    router.register_plugin(NotesPlugin::new());
    let (mut shell, _) = BrowserShell::new(profile, router);
    let main_wid = shell.primary_window_id().expect("primary window id");

    let container_id = shell
        .modify_focused_tab(TabModifyOp::AddContainer {
            parent_id: None,
            title: "Searchable Feed".to_string(),
            select: true,
        })
        .0
        .expect("container_id");

    let tl_route = "all".to_string();
    let tl_meta = shell
        .plugin::<SearchTimelinePlugin>("timeline")
        .expect("timeline")
        .route_meta(&tl_route);
    let tl_tab_id = shell
        .modify_focused_tab(TabModifyOp::AddTab {
            parent_id: Some(container_id),
            title: "All Stream".to_string(),
            kind: ShellTabKind::View(
                PluginRoute::from_typed("timeline", tl_meta, &tl_route).expect("tl route"),
            ),
            force_private: false,
            select: false,
        })
        .0
        .expect("tl_tab_id");

    let notes_route = NotesRoute {
        slug: "welcome".to_string(),
    };
    let notes_meta = shell
        .plugin::<NotesPlugin>(NOTES_PLUGIN_ID)
        .expect("notes")
        .route_meta(&notes_route);
    let _notes_tab_id = shell
        .modify_focused_tab(TabModifyOp::AddTab {
            parent_id: Some(container_id),
            title: "Welcome Note".to_string(),
            kind: ShellTabKind::View(
                PluginRoute::from_typed(NOTES_PLUGIN_ID, notes_meta, &notes_route)
                    .expect("notes route"),
            ),
            force_private: false,
            select: false,
        })
        .0
        .expect("notes_tab_id");

    // 320 timeline items with highest timestamps (indices 0..320; welcome note lands at 320):
    // Seed "zephyr" (case-varied) at exactly 4 indices across all 4 searchable fields:
    //   - index 5:   title ("Zephyr Kernel Release") + unique token "title_only_token"
    //   - index 140: author ("Dr. ZEPHYR") + unique token "author_only_token"
    //   - index 210: body_summary ("...zephyr telemetry...") + unique token "body_only_token"
    //   - index 295: source_label ("Zephyr-Alerts") + unique token "source_only_token"
    let generated_items: Vec<FeedItem> = (0..320)
        .map(|i| FeedItem {
            id: format!("s_item_{i}"),
            plugin_id: "timeline".to_string(),
            plugin_badge: "📰".to_string(),
            source_tab_id: tl_tab_id,
            source_label: if i == 295 {
                "Zephyr-Alerts source_only_token".to_string()
            } else {
                "General Feed".to_string()
            },
            author: Some(if i == 140 {
                "Dr. ZEPHYR author_only_token".to_string()
            } else {
                format!("Reporter {i}")
            }),
            title: Some(if i == 5 {
                "Zephyr Kernel Release title_only_token".to_string()
            } else {
                format!("Dispatch #{i}")
            }),
            body_summary: if i == 210 {
                "Deep dive into zephyr telemetry body_only_token across nodes.".to_string()
            } else {
                format!("Standard dispatch summary line for item #{i}.")
            },
            timestamp_unix: 2_000_000_000 - (i as i64),
            timestamp_display: format!("11:{:02}", i % 60),
            thumbnail_path: None,
            is_unread: false,
            is_highlighted: false,
            target_url: format!("timeline://dispatch-{i}"),
            ..Default::default()
        })
        .collect();
    shell
        .plugin_tabs_mut::<SearchTimelinePlugin>("timeline")
        .expect("timeline tabs")
        .insert(tl_tab_id, generated_items, false);

    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        container_id,
    )));

    let mut renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");
    let win_size = Size::new(1280.0, 720.0);
    let limits = layout::Limits::new(Size::ZERO, win_size);
    let viewport = Rectangle::with_size(win_size);
    let palette = shell.global_palette();
    let hl_r = (palette.match_highlight.r * 255.0).round() as i32;
    let hl_g = (palette.match_highlight.g * 255.0).round() as i32;
    let hl_b = (palette.match_highlight.b * 255.0).round() as i32;

    let locate = |shell: &BrowserShell,
                  tree: &mut Tree,
                  renderer: &iced::Renderer,
                  target_id: iced::widget::Id|
     -> Option<WidgetPlacement> {
        let mut root = shell.view_window(main_wid);
        tree.diff(&mut root);
        root.layout(tree, renderer, &limits);
        let mut op = find_bounds(target_id);
        root.operate(
            tree,
            Layout::new(tree.size),
            &viewport,
            renderer,
            &mut widget::operation::black_box(&mut op),
        );
        match op.finish() {
            widget::operation::Outcome::Some(p) => p,
            _ => None,
        }
    };

    let count_highlight_pixels_in = |shell: &BrowserShell,
                                     tree: &mut Tree,
                                     renderer: &mut iced::Renderer,
                                     regions: &[Rectangle]|
     -> Vec<usize> {
        let mut union_rect = regions.first().copied().unwrap_or(viewport);
        for r in regions.iter().skip(1) {
            let x0 = union_rect.x.min(r.x);
            let y0 = union_rect.y.min(r.y);
            let x1 = (union_rect.x + union_rect.width).max(r.x + r.width);
            let y1 = (union_rect.y + union_rect.height).max(r.y + r.height);
            union_rect = Rectangle::new(iced::Point::new(x0, y0), Size::new(x1 - x0, y1 - y0));
        }
        let mut root = shell.view_window(main_wid);
        tree.diff(&mut root);
        root.layout(tree, renderer, &limits);
        <iced::Renderer as iced::advanced::Renderer>::reset(renderer, union_rect);
        root.draw(
            tree,
            renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style {
                text_color: palette.text_primary,
            },
            Layout::new(tree.size),
            iced::advanced::mouse::Cursor::Unavailable,
            &union_rect,
        );
        let rgba = <iced::Renderer as Headless>::screenshot(
            renderer,
            Size::new(1280, 720),
            1.0,
            palette.bg_base,
        );
        regions
            .iter()
            .map(|region| {
                let x0 = (region.x.floor() as isize).clamp(0, 1280) as usize;
                let y0 = (region.y.floor() as isize).clamp(0, 720) as usize;
                let x1 = ((region.x + region.width).ceil() as isize).clamp(0, 1280) as usize;
                let y1 = ((region.y + region.height).ceil() as isize).clamp(0, 720) as usize;
                let mut hits = 0usize;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let off = (y * 1280 + x) * 4;
                        if let Some(px) = rgba.get(off..off + 4)
                            && (px[0] as i32 - hl_r).abs() <= 8
                            && (px[1] as i32 - hl_g).abs() <= 8
                            && (px[2] as i32 - hl_b).abs() <= 8
                        {
                            hits += 1;
                        }
                    }
                }
                hits
            })
            .collect()
    };

    let settle_align_top = |shell: &mut BrowserShell,
                            tree: &mut Tree,
                            renderer: &iced::Renderer,
                            cid: TabId| {
        let scroller = unified_feed_scroller_id(cid);
        let mode = ScrollAlignmentMode::AlignEdge { align_top: true };
        for clear_realign in [false, true] {
            let Some(f_idx) = shell.unified_feed_focused_idx(cid) else {
                return;
            };
            let placement = locate(shell, tree, renderer, unified_feed_card_id(cid, f_idx));
            let prev_y = shell.unified_feed_scroll_y(cid).unwrap_or(0.0);
            let _ = shell.update(ShellMessage::DefaultView(
                DefaultViewMessage::UnifiedFeedStream {
                    container_id: cid,
                    message: VirtualStreamMessage::BoundsResolved {
                        placement,
                        mode,
                        clear_realign,
                    },
                },
            ));
            let new_y = shell.unified_feed_scroll_y(cid).unwrap_or(0.0);
            let dy = new_y - prev_y;
            if dy.abs() > 0.1 {
                struct ScrollByY {
                    target: iced::widget::Id,
                    dy: f32,
                }
                impl Operation<()> for ScrollByY {
                    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
                        operate(self);
                    }
                    fn scrollable(
                        &mut self,
                        id: Option<&iced::widget::Id>,
                        bounds: Rectangle,
                        content: Size,
                        _translation: iced::Vector,
                        state: &mut dyn widget::operation::Scrollable,
                    ) {
                        if id == Some(&self.target) {
                            state.scroll_by(
                                iced::widget::operation::scrollable::AbsoluteOffset {
                                    x: 0.0,
                                    y: self.dy,
                                },
                                iced::widget::operation::Animation::Instant,
                                bounds,
                                content,
                            );
                        }
                    }
                }
                {
                    let mut root = shell.view_window(main_wid);
                    tree.diff(&mut root);
                    root.layout(tree, renderer, &limits);
                    let mut op = ScrollByY {
                        target: scroller.clone(),
                        dy,
                    };
                    root.operate(
                        tree,
                        Layout::new(tree.size),
                        &viewport,
                        renderer,
                        &mut widget::operation::black_box(&mut op),
                    );
                }
                let msgs = {
                    let mut root = shell.view_window(main_wid);
                    tree.diff(&mut root);
                    root.layout(tree, renderer, &limits);
                    let sz = tree.size;
                    let mut bus = Bus::new();
                    let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
                    root.update(
                        tree,
                        &iced::Event::Window(iced::window::Event::RedrawRequested(
                            std::time::Instant::now(),
                        )),
                        Layout::new(sz),
                        iced::mouse::Cursor::Unavailable,
                        renderer,
                        &mut ui_shell,
                        &viewport,
                    );
                    drop(ui_shell);
                    bus.into_iter().collect::<Vec<_>>()
                };
                for m in msgs {
                    let _ = shell.update(m);
                }
            }
        }
    };

    let mut ui_tree = Tree::empty();
    let recorder = FocusSelectAllRecorder::new();

    // 1. Opening bottom SearchBar is governed by `ShellSettings::shell_keybinds` (`Ctrl+Shift+f` and `/`),
    //    NOT a hardcoded `Ctrl+f` override!
    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(main_wid),
        input: KeyPressInput::char("f", DomainKeyCode::KeyF).with_ctrl(),
        is_input_focused: true,
    });
    assert!(
        !shell.is_search_open(),
        "Ctrl+f must not trigger a hardcoded OpenSearch override when unbound in shell_keybinds"
    );
    // Ctrl+f on UnifiedFeed focuses the inline `Filter posts...` input instead of opening SearchBar.
    let ctrl_f_focused = recorder.take();
    assert_eq!(
        ctrl_f_focused.len(),
        1,
        "Ctrl+f on UnifiedFeed must focus the inline filter input, got {ctrl_f_focused:?}"
    );
    assert_ne!(
        ctrl_f_focused[0],
        bottom_search_input_id(Some(main_wid)),
        "Ctrl+f must not focus the bottom SearchBar"
    );

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(main_wid),
        input: KeyPressInput::char("f", DomainKeyCode::KeyF)
            .with_ctrl()
            .with_shift(),
        is_input_focused: true,
    });
    assert!(
        shell.is_search_open(),
        "Ctrl+Shift+f (default OpenSearch shell keybind) must open the bottom SearchBar even when input is focused"
    );
    assert_eq!(recorder.take(), vec![bottom_search_input_id(Some(main_wid))]);

    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::Close));
    assert!(!shell.is_search_open());

    let _ = shell.update(ShellMessage::KeyPressed {
        window_id: Some(main_wid),
        input: KeyPressInput::char("/", DomainKeyCode::Slash),
        is_input_focused: false,
    });
    assert!(shell.is_search_open());
    assert_eq!(recorder.take(), vec![bottom_search_input_id(Some(main_wid))]);

    // 2. Verify individual field matching (title, author, body_summary, source_label) & combined count
    for field_token in [
        "title_only_token",
        "author_only_token",
        "body_only_token",
        "source_only_token",
    ] {
        let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::QueryChanged(
            field_token.to_string(),
        )));
        assert_eq!(
            shell.unified_feed_search_status(container_id).match_count,
            1,
            "UnifiedFeed search must match {field_token}"
        );
    }

    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::QueryChanged(
        "zephyr".to_string(),
    )));
    assert_eq!(
        shell.unified_feed_search_status(container_id),
        SearchStatus {
            match_count: 4,
            current_match_idx: None,
        }
    );
    let card5_initial = locate(
        &shell,
        &mut ui_tree,
        &renderer,
        unified_feed_card_id(container_id, 5),
    )
    .expect("card 5 mounted")
    .card_screen_bounds;
    assert_eq!(
        count_highlight_pixels_in(&shell, &mut ui_tree, &mut renderer, &[card5_initial])[0],
        0,
        "MATCH highlight must not render on card #5 while Highlight is OFF"
    );

    // 3. ToggleHighlight renders "MATCH" pills + match_highlight border strictly on matching UniversalCards
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::ToggleHighlight));
    let card0_bounds = locate(
        &shell,
        &mut ui_tree,
        &renderer,
        unified_feed_card_id(container_id, 0),
    )
    .expect("card 0 mounted")
    .card_screen_bounds;
    let card5_bounds = locate(
        &shell,
        &mut ui_tree,
        &renderer,
        unified_feed_card_id(container_id, 5),
    )
    .expect("card 5 mounted")
    .card_screen_bounds;
    let hl_counts = count_highlight_pixels_in(
        &shell,
        &mut ui_tree,
        &mut renderer,
        &[card0_bounds, card5_bounds],
    );
    assert_eq!(
        hl_counts[0],
        0,
        "Non-matching card #0 must have zero match_highlight pixels"
    );
    assert!(
        hl_counts[1] > 50,
        "Matching card #5 must render visible MATCH pill + match_highlight pixels when Highlight is ON"
    );

    // 4. Submit steps focus to match #5 (0/4 -> 1/4) and keeps SearchBar open;
    //    Next / FindNext steps across offscreen virtualized matches #140, #210, #295 and wraps to #5!
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::Submit));
    assert!(shell.is_search_open());
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(5));
    assert_eq!(
        shell.unified_feed_search_status(container_id),
        SearchStatus {
            match_count: 4,
            current_match_idx: Some(0),
        }
    );
    settle_align_top(&mut shell, &mut ui_tree, &renderer, container_id);

    // Step Next -> offscreen match #140 (2/4)
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::Next));
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(140));
    assert_eq!(
        shell.unified_feed_search_status(container_id).current_match_idx,
        Some(1)
    );
    settle_align_top(&mut shell, &mut ui_tree, &renderer, container_id);
    let card140 = locate(
        &shell,
        &mut ui_tree,
        &renderer,
        unified_feed_card_id(container_id, 140),
    )
    .expect("offscreen match #140 mounted");
    assert!(
        shell.unified_feed_scroll_y(container_id).unwrap_or(0.0) > 5_000.0
            && card140.card_screen_bounds.intersects(&card140.viewport_screen_bounds),
        "Stepping Next to offscreen match #140 must scroll it into the viewport"
    );

    // Step FindNext ('n') -> offscreen match #210 (3/4), then Next -> #295 (4/4)
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::FindNext));
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(210));
    assert_eq!(
        shell.unified_feed_search_status(container_id).current_match_idx,
        Some(2)
    );
    settle_align_top(&mut shell, &mut ui_tree, &renderer, container_id);

    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::Next));
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(295));
    assert_eq!(
        shell.unified_feed_search_status(container_id).current_match_idx,
        Some(3)
    );
    settle_align_top(&mut shell, &mut ui_tree, &renderer, container_id);
    let card295 = locate(
        &shell,
        &mut ui_tree,
        &renderer,
        unified_feed_card_id(container_id, 295),
    )
    .expect("offscreen match #295 mounted");
    assert!(card295.card_screen_bounds.intersects(&card295.viewport_screen_bounds));
    assert!(
        count_highlight_pixels_in(
            &shell,
            &mut ui_tree,
            &mut renderer,
            &[card295.card_screen_bounds],
        )[0] > 50,
        "Offscreen match #295 must render its MATCH pill once scrolled into view"
    );

    // Wrap-around forward (#295 -> #5) and wrap-around backward via Prev (#5 -> #295)
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::Next));
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(5));
    assert_eq!(
        shell.unified_feed_search_status(container_id).current_match_idx,
        Some(0)
    );
    settle_align_top(&mut shell, &mut ui_tree, &renderer, container_id);

    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::Prev));
    assert_eq!(shell.unified_feed_focused_idx(container_id), Some(295));
    assert_eq!(
        shell.unified_feed_search_status(container_id).current_match_idx,
        Some(3)
    );
    settle_align_top(&mut shell, &mut ui_tree, &renderer, container_id);

    // 5. Close hides SearchBar and removes MATCH pills without resetting scroll_y
    let scroll_before_close = shell.unified_feed_scroll_y(container_id).unwrap_or(0.0);
    let _ = shell.update(ShellMessage::SearchBar(SearchBarMessage::Close));
    assert!(!shell.is_search_open());
    assert!(
        (shell.unified_feed_scroll_y(container_id).unwrap_or(0.0) - scroll_before_close).abs()
            < 1.0
    );
    let card295_after_close = locate(
        &shell,
        &mut ui_tree,
        &renderer,
        unified_feed_card_id(container_id, 295),
    )
    .expect("card 295 still in view")
    .card_screen_bounds;
    assert_eq!(
        count_highlight_pixels_in(&shell, &mut ui_tree, &mut renderer, &[card295_after_close])[0],
        0,
        "Closing SearchBar must clear MATCH highlighting on UnifiedFeed cards"
    );
}

#[test]
fn test_detached_reply_window_never_steals_focus_on_periodic_ticks_or_unrelated_updates() {
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;

    let sandbox = TestSandbox::new("detached_qr_no_periodic_focus_steal");
    let mut shell = create_multi_plugin_shell(&sandbox);
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/g/thread/888000".to_string(),
    )));
    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    let tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active thread tab");

    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let sample_thread = Thread {
        posts: vec![Post {
            no: 888_000,
            resto: 0,
            time: 1_725_000_000,
            sub: Some("Detached QR Focus Test".to_string()),
            com: Some("OP body".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &repo,
            false,
            tid,
            "g",
            888_000,
            false,
            Ok(sample_thread),
        ),
    );

    // Open QuickReply (`q` / `QuickReplyMessage::Open`) and detach it into its own OS window
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::QuickReply(scry_plugin_chan::core::QuickReplyMessage::Open),
    );
    let qr_panel_id = DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tid);
    let open_detach_task = shell.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: qr_panel_id,
        action: DockablePanelAction::ToggleDetach,
    });
    assert!(
        open_detach_task.units() > 0,
        "Initially detaching QuickReply must emit an OS window open task"
    );
    assert!(
        shell
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, tid)
            .is_some_and(|p| p.is_open && p.is_detached && p.detached_window_id.is_some()),
        "QuickReply must be open in a detached window"
    );

    // Periodic 1-second AutoUpdateTick and unrelated updates must emit ZERO `gain_focus` tasks!
    let tick_task = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::AutoUpdateTick,
    );
    assert_eq!(
        tick_task.units(),
        0,
        "1s AutoUpdateTick while detached QuickReply is open must NOT emit window::gain_focus (got {} units)",
        tick_task.units()
    );

    let noop_task = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::Noop,
    );
    assert_eq!(
        noop_task.units(),
        0,
        "Unrelated plugin updates while detached QuickReply is open must NOT steal OS window focus"
    );

    // Explicitly activating QuickReply again (e.g. quoting/re-opening into the already-open detached window)
    // MUST still bring the detached reply window to focus!
    let explicit_reopen_task = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::QuickReply(scry_plugin_chan::core::QuickReplyMessage::Open),
    );
    assert!(
        explicit_reopen_task.units() > 0,
        "Explicitly re-opening/quoting into an already-open detached QuickReply must focus its window"
    );
}

#[test]
fn test_user_defined_short_protocols_defaults_and_settings_editing() {
    let sandbox = TestSandbox::new("short_protocols_defaults_and_custom");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(scry_plugin_x::XPlugin::new());
    router.register_plugin(scry_plugin_reddit::RedditPlugin::new());
    router.register_plugin(NotesPlugin::new());
    let (mut shell, _) = BrowserShell::new(profile, router);

    let submit = |shell: &mut BrowserShell, url: &str| {
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            url.to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
    };
    let active_route = |shell: &BrowserShell| {
        shell
            .workspace()
            .focused_window()
            .and_then(|w| w.tab_tree().get_active_tab())
            .and_then(|n| n.kind.as_view())
            .cloned()
    };

    // 1. Default `4:` -> 4chan
    submit(&mut shell, "4:/g/");
    let r4 = active_route(&shell).expect("4chan route");
    assert_eq!(r4.plugin_id, CHAN_PLUGIN_ID);
    assert!(
        r4.uri.contains("boards.4chan.org/g"),
        "expected 4chan /g/ route, got {}",
        r4.uri
    );

    // 2. Default `8:` -> 8chan.moe
    submit(&mut shell, "8:/v/");
    let r8 = active_route(&shell).expect("8chan route");
    assert_eq!(r8.plugin_id, CHAN_PLUGIN_ID);
    assert!(
        r8.uri.contains("8chan.moe/v"),
        "expected 8chan /v/ route, got {}",
        r8.uri
    );

    // 3. Default `x:` -> x.com
    submit(&mut shell, "x:rustlang");
    let rx = active_route(&shell).expect("x route");
    assert_eq!(rx.plugin_id, scry_plugin_x::X_PLUGIN_ID);
    assert!(
        rx.uri.contains("x.com/rustlang"),
        "expected x.com/rustlang route, got {}",
        rx.uri
    );

    // 4. Default `r:` -> reddit (`r:/r/rust` -> subreddit route)
    submit(&mut shell, "r:/r/rust");
    let reddit_route = active_route(&shell).expect("reddit route");
    assert_eq!(reddit_route.plugin_id, scry_plugin_reddit::REDDIT_PLUGIN_ID);
    assert!(
        reddit_route.uri.contains("/r/rust"),
        "expected /r/rust route, got {}",
        reddit_route.uri
    );

    // 5. User-defined custom short protocol via SettingsController
    let custom_text = format!(
        "{}\nrs: = https://www.reddit.com/r/\n",
        scry_core::format_short_protocols_text(&scry_core::default_short_protocols())
    );
    let _ = shell.update(ShellMessage::Settings(scry_iced::SettingsEvent::ui(
        scry_runtime::ShellSettingsMessage::SetShortProtocolsText(custom_text),
        false,
    )));
    submit(&mut shell, "rs:programming");
    let custom_route = active_route(&shell).expect("custom reddit route");
    assert_eq!(custom_route.plugin_id, scry_plugin_reddit::REDDIT_PLUGIN_ID);
    assert!(
        custom_route.uri.contains("/r/programming"),
        "expected /r/programming route, got {}",
        custom_route.uri
    );

    // 6. ResetShortProtocols restores defaults
    let _ = shell.update(ShellMessage::Settings(scry_iced::SettingsEvent::ui(
        scry_runtime::ShellSettingsMessage::ResetShortProtocols,
        false,
    )));
    assert_eq!(
        shell.settings().short_protocols,
        scry_core::default_short_protocols()
    );
}

#[tokio::test]
async fn test_five_plugin_iced_shell_routing_settings_rolling_cache_and_unified_feed() {
    use scry_plugin_reddit::{
        REDDIT_PLUGIN_ID, RedditComment, RedditCommentNode, RedditCommentSort, RedditCommentTree,
        RedditMediaKind, RedditMessage, RedditPlugin, RedditRoute, RedditSubmission,
    };
    use scry_plugin_rss::{
        RSS_PLUGIN_ID, RssEntry, RssFeed, RssMessage, RssPlugin, RssRoute, compute_entry_key,
    };
    use scry_plugin_x::client::XEndpoints;
    use scry_plugin_x::client::conversation::ConversationFetchOutcome;
    use scry_plugin_x::{
        ConversationThreadData, X_PLUGIN_ID, XAuthor, XMessage, XPlugin, XPost,
    };
    use scry_runtime::SettingsControlSpec;

    let sandbox = TestSandbox::new("five_plugin_iced_shell");
    let profile = ShellProfile::sandboxed("scry", "scry", false, sandbox.path());

    // 1. Seed RollingCache across all four content plugins (`chan`, `x`, `reddit`, `rss`)
    let rolling_root = profile.effective_rolling_cache_root(&ShellSettings::default());
    for (plugin_id, bytes) in [
        ("chan", 2048usize),
        ("x", 1536usize),
        ("reddit", 1024usize),
        ("rss", 4096usize),
    ] {
        let dir = rolling_root.join(plugin_id);
        std::fs::create_dir_all(&dir).expect("create rolling cache plugin dir");
        std::fs::write(dir.join("cached.bin"), vec![0xCDu8; bytes])
            .expect("write rolling cache fixture");
    }

    let reddit_data_dir = profile.plugin_context(REDDIT_PLUGIN_ID).plugin_data_dir;
    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());
    router.register_plugin(
        XPlugin::new().with_endpoints(XEndpoints::with_loopback_base("http://127.0.0.1:9")),
    );
    router.register_plugin(RedditPlugin::with_base_url(
        "http://127.0.0.1:9",
        reddit_data_dir,
    ));
    router.register_plugin(RssPlugin::new());
    router.register_plugin(NotesPlugin::new());

    let (mut shell, _) = BrowserShell::new(profile, router);
    for msg in [
        SettingsMessage::SiteApiBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteImageBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteStaticBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteSysBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SaveSiteConfig,
    ] {
        let _ = shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            scry_plugin_chan::Message::Settings(msg),
        );
    }

    // 2. Verify SettingsWindow renders `privacy` (with `RSS:` in AppRollingCacheStats) + Reddit & RSS sections
    let _ = shell.update(ShellMessage::ShellCmd(ShellCommand::OpenSettings));
    let privacy_spec = shell
        .settings()
        .global_section_spec("privacy", shell.router().runtime());
    let rolling_callout = privacy_spec
        .iter_controls()
        .find_map(|c| match c {
            SettingsControlSpec::InfoCallout { id: Some(id), text, .. }
                if id == "scry_settings_rolling_cache_usage" =>
            {
                Some(text.clone())
            }
            _ => None,
        })
        .expect("scry_settings_rolling_cache_usage InfoCallout");
    for token in ["Chan:", "Reddit:", "RSS:", "X:"] {
        assert!(
            rolling_callout.contains(token),
            "Global Archive & Retention summary must contain '{token}', got: {rolling_callout}"
        );
    }
    for sec in [
        "privacy",
        "reddit:reading",
        "reddit:session",
        "reddit:storage",
        "reddit:filters",
        "rss:general",
        "rss:archiving",
    ] {
        shell.settings_mut().select_window_section(sec);
        assert_settings_window_renders_headlessly(&shell).await;
    }

    // 3. Create a 5-plugin Container (`chan`, `x`, `reddit`, `rss`, `notes`) and verify URL routing + UnifiedFeed
    let container_id = shell
        .modify_focused_tab(scry_core::TabModifyOp::AddContainer {
            parent_id: None,
            title: "All Five Plugins".to_string(),
            select: true,
        })
        .0
        .expect("container_id");

    let open_child = |shell: &mut BrowserShell, url: &str, expected_plugin: &str| -> scry_core::TabId {
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
            container_id,
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlInputChanged(
            url.to_string(),
        )));
        let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::UrlSubmitted));
        let tid = shell
            .focused_tree()
            .and_then(|t| t.active_tab_id)
            .expect("opened child tab");
        let pid = shell
            .focused_tree()
            .and_then(|t| t.get_node(tid))
            .and_then(|n| match &n.kind {
                ShellTabKind::View(r) => Some(r.plugin_id.as_str()),
                _ => None,
            });
        assert_eq!(pid, Some(expected_plugin), "URL '{url}' must route to '{expected_plugin}'");
        tid
    };

    let chan_tid = open_child(
        &mut shell,
        "https://boards.4chan.org/g/thread/66100",
        CHAN_PLUGIN_ID,
    );
    let x_tid = open_child(
        &mut shell,
        "https://x.com/rustlang/status/66200",
        X_PLUGIN_ID,
    );
    let reddit_tid = open_child(
        &mut shell,
        "https://www.reddit.com/r/rust/comments/i55/five/",
        REDDIT_PLUGIN_ID,
    );
    let rss_url = "https://feeds.example.test/iced-five.xml";
    let rss_tid = open_child(&mut shell, &format!("rss:{rss_url}"), RSS_PLUGIN_ID);
    let _notes_tid = open_child(&mut shell, "notes://welcome", NOTES_PLUGIN_ID);

    // Hydrate Chan, X, Reddit, RSS tabs
    let repo = shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let _ = shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &repo,
            false,
            chan_tid,
            "g",
            66_100,
            false,
            Ok(Thread::new(vec![Post {
                no: 66_100,
                time: 1_730_000_100,
                name: "Anonymous".to_string(),
                sub: Some("Iced 5-plugin Chan".to_string()),
                com: Some("Chan body".to_string()),
                ..Default::default()
            }])),
        ),
    );
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::ConversationLoaded {
            tab_id: x_tid,
            status_id: 66_200,
            result: Ok(Box::new(ConversationFetchOutcome {
                thread: ConversationThreadData {
                    focal_status_id: 66_200,
                    ancestors: Vec::new(),
                    focal_post: Some(XPost {
                        status_id: 66_200,
                        author: XAuthor {
                            rest_id: "66200".to_string(),
                            name: "Rust".to_string(),
                            handle: "rustlang".to_string(),
                            avatar_url: None,
                            bio: String::new(),
                            verified: false,
                            protected: false,
                        },
                        text: "Iced 5-plugin X".to_string(),
                        is_note_tweet: false,
                        created_at_unix: 1_730_000_200,
                        created_at_display: "1m".to_string(),
                        in_reply_to_status_id: None,
                        in_reply_to_handle: None,
                        in_reply_to_user_id: None,
                        reposted_by: None,
                        media: Vec::new(),
                        quoted_post: None,
                        poll: None,
                        community_note: None,
                        reply_count: 0,
                        repost_count: 0,
                        like_count: 0,
                        bookmark_count: 0,
                        view_count: None,
                        liked: false,
                        reposted: false,
                        bookmarked: false,
                        possibly_sensitive: false,
                        is_tombstone: false,
                        deleted: false,
                    }),
                    replies: Vec::new(),
                    reply_cursors: Vec::new(),
                    bottom_cursor: None,
                },
                auth_recovery: None,
            })),
        },
    );
    let _ = shell.send_plugin_message::<RedditPlugin>(
        REDDIT_PLUGIN_ID,
        RedditMessage::ThreadFetched {
            tab_id: reddit_tid,
            route: RedditRoute::Thread {
                subreddit: "rust".to_string(),
                submission_id: "i55".to_string(),
                slug: Some("five".to_string()),
                comment_id: None,
                sort: Some(RedditCommentSort::Best),
            },
            result: Ok(Box::new(RedditCommentTree {
                submission: RedditSubmission {
                    id: "i55".to_string(),
                    fullname: "t3_i55".to_string(),
                    subreddit: "rust".to_string(),
                    author: "ferris".to_string(),
                    title: "Iced 5-plugin Reddit".to_string(),
                    selftext: "Reddit body".to_string(),
                    permalink: "/r/rust/comments/i55/five/".to_string(),
                    url: "https://www.reddit.com/r/rust/comments/i55/five/".to_string(),
                    domain: "self.rust".to_string(),
                    score: 12,
                    num_comments: 1,
                    created_utc: 1_730_000_300,
                    flair_text: None,
                    over_18: false,
                    spoiler: false,
                    stickied: false,
                    locked: false,
                    archived: false,
                    media: RedditMediaKind::SelfText,
                    crosspost: None,
                },
                roots: vec![RedditCommentNode::Comment {
                    comment: RedditComment {
                        id: "i55_c1".to_string(),
                        fullname: "t1_i55_c1".to_string(),
                        parent_id: "t3_i55".to_string(),
                        author: "alice".to_string(),
                        body: "Reddit reply".to_string(),
                        score: 2,
                        created_utc: 1_730_000_310,
                        depth: 0,
                        is_submitter: false,
                        stickied: false,
                        distinguished: None,
                        author_flair: None,
                        permalink: "/r/rust/comments/i55/five/i55_c1/".to_string(),
                        inline_media: Vec::new(),
                    },
                    replies: Vec::new(),
                }],
            })),
        },
    );
    let _ = shell.send_plugin_message::<RssPlugin>(
        RSS_PLUGIN_ID,
        RssMessage::FeedFetched {
            tab_id: rss_tid,
            route: RssRoute::Feed {
                url: rss_url.to_string(),
            },
            result: Box::new(Ok((
                RssFeed {
                    url: rss_url.to_string(),
                    title: "Iced 5-plugin RSS".to_string(),
                    site_url: None,
                    description: None,
                    icon_url: None,
                    last_fetched_ts: Some(1_730_000_400),
                    is_archived: false,
                    is_full_media: false,
                    etag: None,
                    last_modified: None,
                },
                vec![RssEntry {
                    key: compute_entry_key(rss_url, "f1"),
                    feed_url: rss_url.to_string(),
                    entry_id: "f1".to_string(),
                    title: "Iced 5-plugin RSS entry".to_string(),
                    author: Some("Editor".to_string()),
                    link: None,
                    published_ts: Some(1_730_000_400),
                    summary: "Summary".to_string(),
                    content_text: "Body".to_string(),
                    media_url: None,
                    is_read: false,
                }],
            ))),
        },
    );

    // Collect chronological FeedItems across all 5 plugins and render UnifiedFeed headlessly!
    let (mut all_items, unprojected_tabs) = shell.router().collect_feed_items(
        shell.workspace(),
        shell.focused_tree().expect("tree"),
        container_id,
        shell.media_cache(),
        shell.shell_settings(),
        shell.profile().is_standalone,
    );
    sort_feed_items_chronologically(&mut all_items, true);
    assert_eq!(unprojected_tabs, 0);
    let present_plugins: std::collections::BTreeSet<&str> =
        all_items.iter().map(|i| i.plugin_id.as_str()).collect();
    for expected in [
        CHAN_PLUGIN_ID,
        X_PLUGIN_ID,
        REDDIT_PLUGIN_ID,
        RSS_PLUGIN_ID,
        NOTES_PLUGIN_ID,
    ] {
        assert!(
            present_plugins.contains(expected),
            "5-plugin UnifiedFeed must project items from '{expected}'; got: {present_plugins:?}"
        );
    }

    let _ = shell.update(ShellMessage::Sidebar(SidebarMessage::TabSelected(
        container_id,
    )));
    assert_shell_renders_headlessly(&shell).await;
}

#[cfg(feature = "egui")]
mod unified_feed_stubs_and_unicode_search {
use iced::advanced::Widget as _;
use iced::advanced::layout;
use iced::advanced::renderer::{self, Headless};
use iced::advanced::widget::tree::Tree;
use scry_core::{
    ContainerViewMode, DomainKeyCode, FeedFilterAction, KeyPressInput, STREAM_ACTION_JUMP_BACK,
    ShellCommand, ShellTabKind, TabTree, TestSandbox,
};
use scry_plugin_chan::model::api::{Post, Thread};
use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin};
use scry_plugin_notes::{NOTES_PLUGIN_ID, NoteDocument, NotesPlugin};
use scry_plugin_x::{
    HomeTimelineMode, TimelinePage, X_PLUGIN_ID, XAuthor, XMessage, XPlugin, XPost, XRoute,
};
use scry_runtime::{PluginEvent, SettingsEvent, ShellAction, ShellSettingsMessage};

fn collect_egui_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
    match shape {
        egui::epaint::Shape::Text(ts) => out.push(ts.galley.text().to_string()),
        egui::epaint::Shape::Vec(v) => {
            for s in v {
                collect_egui_texts(s, out);
            }
        }
        _ => {}
    }
}

#[tokio::test]
async fn unified_feed_filter_stubs_and_cross_plugin_unicode_regex_search_with_jump_back() {
    // --- Part 1: NotesPlugin + XPlugin /regex/i + Unicode Search & XPlugin StreamJumpList ---
    let x_sandbox = TestSandbox::new("x_and_notes_unicode_search");
    let x_profile =
        scry_iced::ShellProfile::sandboxed("scry", "scry", true, &x_sandbox).with_toolkit_id("iced");
    let x_router = scry_iced::ViewRouter::new()
        .with_plugin(XPlugin::new())
        .with_plugin(NotesPlugin::new());
    let mut init_tree: TabTree<scry_iced::PluginRoute> = TabTree::new();
    init_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
    let (mut shell, _) = scry_iced::BrowserShell::new_with_tree(x_profile, x_router, init_tree);

    // Seed Unicode note in NotesPlugin
    if let Some(notes) = shell.plugin_mut::<NotesPlugin>(NOTES_PLUGIN_ID) {
        notes.upsert_note(
            NoteDocument {
                slug: "unicode-test".to_string(),
                title: "Unicode Search Note".to_string(),
                author: "Tester".to_string(),
                updated_unix: 1_710_001_000,
                paragraphs: vec![
                    "First normal paragraph.".to_string(),
                    "Second paragraph with ÜBERÑO and ПРИВЕТ МИР.".to_string(),
                    "Third paragraph mentioning ÑANDÚ in Patagonia.".to_string(),
                ],
                cross_links: Vec::new(),
            },
            false,
        );
        assert_eq!(
            notes.matching_indices_for_slug("unicode-test", false, "/überño.*привет/i"),
            vec![1]
        );
        assert_eq!(
            notes.matching_indices_for_slug("unicode-test", false, "ñandú"),
            vec![2]
        );
    }

    // Open note:unicode-test in Iced and verify search highlight + layout
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("note:unicode-test".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("/", DomainKeyCode::Slash),
        is_input_focused: false,
    });
    let _ = shell.update(scry_iced::ShellMessage::SearchBar(
        scry_iced::SearchBarMessage::QueryChanged("/überño/i".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::SearchBar(
        scry_iced::SearchBarMessage::Submit,
    ));

    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");
    {
        let mut note_elem = shell.view();
        let mut tree = Tree::empty();
        tree.diff(&mut note_elem);
        note_elem.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(iced::Size::ZERO, iced::Size::new(1280.0, 860.0)),
        );
        assert!(tree.size.width > 0.0 && tree.size.height > 0.0);
    }

    // Open X Home timeline, seed posts directly, test /regex/i + Unicode search + Ctrl+o JumpBack!
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlInputChanged("https://x.com/home".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Sidebar(
        scry_iced::SidebarMessage::UrlSubmitted,
    ));
    let x_tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("x_tid");
    let x_route = shell
        .focused_tree()
        .and_then(|t| t.nodes.get(&x_tid))
        .and_then(|n| match &n.kind {
            ShellTabKind::View(r) => r.decode_payload::<XRoute>(),
            _ => None,
        })
        .unwrap_or(XRoute::HomeTimeline {
            mode: HomeTimelineMode::Following,
        });
    let x_posts = vec![
        XPost {
            status_id: 7001,
            author: XAuthor {
                rest_id: "u1".to_string(),
                name: "First Poster".to_string(),
                handle: "first_dev".to_string(),
                verified: false,
                ..Default::default()
            },
            text: "Starting card at top of timeline.".to_string(),
            created_at_unix: 1_720_000_100,
            created_at_display: "1m".to_string(),
            ..Default::default()
        },
        XPost {
            status_id: 7002,
            author: XAuthor {
                rest_id: "u2".to_string(),
                name: "Middle Poster".to_string(),
                handle: "mid_dev".to_string(),
                verified: false,
                ..Default::default()
            },
            text: "Middle filler post.".to_string(),
            created_at_unix: 1_720_000_090,
            created_at_display: "2m".to_string(),
            ..Default::default()
        },
        XPost {
            status_id: 7003,
            author: XAuthor {
                rest_id: "u3".to_string(),
                name: "Unicode Poster".to_string(),
                handle: "uni_dev".to_string(),
                verified: false,
                ..Default::default()
            },
            text: "Testing ÜBERÑO and ПРИВЕТ and ÑANDÚ in XPlugin!".to_string(),
            created_at_unix: 1_720_000_080,
            created_at_display: "3m".to_string(),
            ..Default::default()
        },
    ];
    let _ = shell.send_plugin_message::<XPlugin>(
        X_PLUGIN_ID,
        XMessage::TimelineLoaded {
            tab_id: x_tid,
            expected_route: x_route,
            append_cursor: None,
            result: Ok(Box::new(TimelinePage {
                posts: x_posts,
                trends: Vec::new(),
                top_cursor: None,
                bottom_cursor: None,
                resolved_location_name: None,
            })),
        },
    );
    if let Some(tab) = shell
        .plugin_tabs_mut::<XPlugin>(X_PLUGIN_ID)
        .and_then(|t| t.get_mut(x_tid))
    {
        tab.stream.scroll_y = 212.5;
    }

    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("/", DomainKeyCode::Slash),
        is_input_focused: false,
    });
    let _ = shell.update(scry_iced::ShellMessage::SearchBar(
        scry_iced::SearchBarMessage::QueryChanged("/überño.*ñandú/i".to_string()),
    ));
    let _ = shell.update(scry_iced::ShellMessage::SearchBar(
        scry_iced::SearchBarMessage::Submit,
    ));
    let _ = shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("n", DomainKeyCode::KeyN),
        is_input_focused: false,
    });
    {
        let tab = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .expect("x tab");
        assert_eq!(
            tab.stream.focused_idx, 2,
            "XPlugin FindNext must match post #7003 via /regex/i + non-ASCII Unicode"
        );
        assert_eq!(
            tab.stream
                .jump_list
                .entries()
                .last()
                .map(|e| (e.item_key, e.scroll_y)),
            Some((7001, 212.5)),
            "XPlugin SearchStep must record pre-search (focused_key, scroll_y) in StreamJumpList"
        );
    }
    let _ = shell.shell_core_mut().dispatch(ShellAction::PluginEvent {
        plugin_id: X_PLUGIN_ID.to_string(),
        window_id: None,
        event: PluginEvent::KeybindAction(STREAM_ACTION_JUMP_BACK.to_string()),
    });
    {
        let tab = shell
            .plugin_tabs::<XPlugin>(X_PLUGIN_ID)
            .and_then(|t| t.get(x_tid))
            .expect("x tab");
        assert_eq!(tab.stream.focused_idx, 0);
        assert_eq!(tab.stream.scroll_y, 212.5);
    }

    // --- Part 2: UnifiedFeed Filter Rules (Hide + CollapseStub), Quick Filter, & Search JumpBack across Iced & egui ---
    let egui_sandbox = TestSandbox::new("egui_unified_feed_stubs_and_search");
    let egui_profile = scry_egui::ShellProfile::sandboxed("scry", "scry", true, &egui_sandbox)
        .with_toolkit_id("egui");
    let mut egui_router = scry_egui::ViewRouter::new();
    egui_router.register_plugin(ChanPlugin::new_plugin());
    egui_router.register_plugin(NotesPlugin::new());
    let mut egui_tree: TabTree<scry_egui::PluginRoute> = TabTree::new();
    let container_id = egui_tree.add_tab(
        None,
        "Cross-Plugin Feed".to_string(),
        ShellTabKind::Container,
    );
    if let Some(node) = egui_tree.nodes.get_mut(&container_id) {
        node.container_view_mode = ContainerViewMode::UnifiedFeed;
    }
    let chan_route = scry_plugin_chan::model::tab::ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 400,
        title: "Feed Thread".to_string(),
        site: "4chan".to_string(),
    };
    let chan_meta = scry_runtime::PluginRouteMeta {
        canonical_uri: Some("https://boards.4chan.org/g/thread/400".to_string()),
        default_title: "/g/ - Feed Thread".to_string(),
        icon: "🍀".to_string(),
        display_type: "Thread".to_string(),
    };
    let chan_child = egui_tree.add_tab(
        Some(container_id),
        "/g/ - Feed Thread".to_string(),
        ShellTabKind::View(
            scry_egui::PluginRoute::from_typed(CHAN_PLUGIN_ID, chan_meta, &chan_route)
                .expect("route"),
        ),
    );
    let note_route = scry_plugin_notes::NotesRoute {
        slug: "feed-note".to_string(),
    };
    let note_meta = scry_runtime::PluginRouteMeta {
        canonical_uri: Some("notes://feed-note".to_string()),
        default_title: "Note: feed-note".to_string(),
        icon: "📝".to_string(),
        display_type: "Note".to_string(),
    };
    let _note_child = egui_tree.add_tab(
        Some(container_id),
        "Note: feed-note".to_string(),
        ShellTabKind::View(
            scry_egui::PluginRoute::from_typed(NOTES_PLUGIN_ID, note_meta, &note_route)
                .expect("route"),
        ),
    );
    egui_tree.active_tab_id = Some(container_id);

    let mut egui_shell =
        scry_egui::BrowserShell::new_with_tree(egui_profile, egui_router, egui_tree);
    for msg in [
        scry_plugin_chan::model::settings::SettingsMessage::SiteApiBaseChanged(
            "http://127.0.0.1:9".to_string(),
        ),
        scry_plugin_chan::model::settings::SettingsMessage::SiteImageBaseChanged(
            "http://127.0.0.1:9".to_string(),
        ),
        scry_plugin_chan::model::settings::SettingsMessage::SiteStaticBaseChanged(
            "http://127.0.0.1:9".to_string(),
        ),
        scry_plugin_chan::model::settings::SettingsMessage::SiteSysBaseChanged(
            "http://127.0.0.1:9".to_string(),
        ),
        scry_plugin_chan::model::settings::SettingsMessage::SaveSiteConfig,
    ] {
        egui_shell.send_plugin_message::<ChanPlugin>(
            CHAN_PLUGIN_ID,
            scry_plugin_chan::Message::Settings(msg),
        );
    }

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let raw_frame = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };
    for _ in 0..10 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let _ = egui_shell.run_headless_frame(&ctx, raw_frame());
    }

    if let Some(notes) = egui_shell.plugin_mut::<NotesPlugin>(NOTES_PLUGIN_ID) {
        notes.upsert_note(
            NoteDocument {
                slug: "feed-note".to_string(),
                title: "Unicode Feed Note".to_string(),
                author: "NoteAuthor".to_string(),
                updated_unix: 1_720_000_500,
                paragraphs: vec!["Cross-plugin note body with ÜBERÑO ПРИВЕТ.".to_string()],
                cross_links: Vec::new(),
            },
            false,
        );
    }
    let chan_repo = egui_shell
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    egui_shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::Message::prepared_thread(
            &chan_repo,
            false,
            chan_child,
            "g".to_string(),
            400,
            false,
            Ok(Thread {
                posts: vec![
                    Post {
                        no: 400,
                        resto: 0,
                        time: 1_720_000_900,
                        name: "Anonymous".to_string(),
                        sub: Some("Top Clean Item".to_string()),
                        com: Some("Clean opening post in unified feed.".to_string()),
                        ..Default::default()
                    },
                    Post {
                        no: 401,
                        resto: 400,
                        time: 1_720_000_800,
                        name: "Spammer".to_string(),
                        com: Some("CRYPTO SCAM TOKEN PROMO".to_string()),
                        ..Default::default()
                    },
                    Post {
                        no: 402,
                        resto: 400,
                        time: 1_720_000_700,
                        name: "SpoilerPoster".to_string(),
                        com: Some("MAJOR SPOILER ALERT ENDING DETAILS".to_string()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
        ),
    );

    // Configure UnifiedFeed Hide + CollapseStub rules via ShellSettingsMessage!
    for s_msg in [
        ShellSettingsMessage::SetUnifiedFeedFilterDraftAction(FeedFilterAction::Hide),
        ShellSettingsMessage::SetUnifiedFeedFilterDraftPattern("crypto scam".to_string()),
        ShellSettingsMessage::AddUnifiedFeedFilterRule,
        ShellSettingsMessage::SetUnifiedFeedFilterDraftAction(FeedFilterAction::CollapseStub),
        ShellSettingsMessage::SetUnifiedFeedFilterDraftPattern("/spoiler alert/i".to_string()),
        ShellSettingsMessage::AddUnifiedFeedFilterRule,
    ] {
        egui_shell.apply_settings_event(SettingsEvent::ui(s_msg, false));
    }

    let _ = egui_shell.run_headless_frame(&ctx, raw_frame());
    let out_uf = egui_shell.run_headless_frame(&ctx, raw_frame());
    let mut uf_texts = Vec::new();
    for c in &out_uf.shapes {
        collect_egui_texts(&c.shape, &mut uf_texts);
    }
    let joined_uf = uf_texts.join("\n");
    assert!(
        !joined_uf.contains("CRYPTO SCAM TOKEN PROMO"),
        "UnifiedFeed Hide rule must hide matching item"
    );
    assert!(
        joined_uf.contains("Filtered")
            && !joined_uf.contains("MAJOR SPOILER ALERT ENDING DETAILS"),
        "UnifiedFeed CollapseStub rule must render compact stub, got:\n{joined_uf}"
    );

    // Offscreen UnifiedFeed screenshot preparation & rendering must preserve unexpanded CollapseStub reasons!
    {
        let prep_shot = egui_shell
            .shell_core_mut()
            .prepare_tab_screenshot_snapshot(
                container_id,
                scry_core::ScreenshotCaptureScope::FullStream,
                None,
            )
            .expect("prepare unified feed screenshot with collapsed stub");
        let uf_job = prep_shot
            .payload
            .downcast_ref::<scry_runtime::UnifiedFeedScreenshotJob>()
            .expect("downcast UnifiedFeedScreenshotJob");
        let stub_item_key = uf_job
            .items
            .iter()
            .find(|it| it.body_summary.contains("MAJOR SPOILER ALERT"))
            .expect("stub item present")
            .stable_u64_key();
        assert_eq!(
            uf_job.collapsed_stub_reasons.get(&stub_item_key).map(String::as_str),
            Some("/spoiler alert/i"),
            "UnifiedFeedScreenshotJob must populate collapsed_stub_reasons for unexpanded CollapseStub items"
        );
        let shot_ctx = egui::Context::default();
        let mut shot_out = shot_ctx.run_ui(raw_frame(), |ui| {
            scry_egui::default_views::render_unified_feed_screenshot_cards(
                ui,
                uf_job,
                egui_shell.shell_core().media_store(),
                &scry_egui::DARK_PALETTE,
            );
        });
        shot_out.textures_delta.clear();
        let mut shot_texts = Vec::new();
        for c in &shot_out.shapes {
            collect_egui_texts(&c.shape, &mut shot_texts);
        }
        let joined_shot = shot_texts.join("\n");
        assert!(
            joined_shot.contains("Filtered")
                && !joined_shot.contains("MAJOR SPOILER ALERT ENDING DETAILS"),
            "Offscreen UnifiedFeed screenshot cards must render unexpanded CollapseStub as stub, got:\n{joined_shot}"
        );
    }

    // Focus stub item (index 1: 400 is 0, 402 is 1, feed-note is 2) and expand via STREAM_ACTION_TOGGLE_INLINE_EXPAND ('e')!
    let _ = egui_shell.dispatch_shell(ShellAction::UnifiedFeedStreamAction {
        container_id,
        action_id: scry_core::STREAM_ACTION_NEXT.to_string(),
    });
    let _ = egui_shell.dispatch_shell(ShellAction::UnifiedFeedStreamAction {
        container_id,
        action_id: scry_core::STREAM_ACTION_TOGGLE_INLINE_EXPAND.to_string(),
    });
    let _ = egui_shell.run_headless_frame(&ctx, raw_frame());
    let out_uf_exp = egui_shell.run_headless_frame(&ctx, raw_frame());
    let mut uf_exp_texts = Vec::new();
    for c in &out_uf_exp.shapes {
        collect_egui_texts(&c.shape, &mut uf_exp_texts);
    }
    let joined_uf_exp = uf_exp_texts.join("\n");
    assert!(
        joined_uf_exp.contains("MAJOR SPOILER ALERT ENDING DETAILS")
            && joined_uf_exp.contains("Collapse"),
        "Expanding UnifiedFeed stub must reveal body and Collapse pill, got:\n{joined_uf_exp}"
    );

    // Quick filter bar on UnifiedFeed: filter to /überño/i -> 1 item, then clear -> 3 items
    let _ = egui_shell.dispatch_shell(ShellAction::SetUnifiedFeedFilterQuery {
        container_id,
        query: "/überño/i".to_string(),
    });
    let wid = egui_shell.workspace().focused_id().expect("wid");
    assert_eq!(
        egui_shell
            .shell_core()
            .container_surface_view_model(wid, container_id)
            .expect("vm")
            .feed_items
            .len(),
        1
    );
    let _ = egui_shell.dispatch_shell(ShellAction::SetUnifiedFeedFilterQuery {
        container_id,
        query: String::new(),
    });
    assert_eq!(
        egui_shell
            .shell_core()
            .container_surface_view_model(wid, container_id)
            .expect("vm")
            .feed_items
            .len(),
        3
    );

    // Verify UnifiedFeed /regex/i + Unicode search stepping + VirtualStream::jump_list (Ctrl+o) restoration!
    {
        let uf = egui_shell
            .shell_core_mut()
            .unified_feed_stream_mut(container_id, false);
        let _ = uf.set_focus(0, None);
        uf.scroll_y = 188.0;
    }
    let _ = egui_shell.dispatch_shell(ShellAction::Command {
        window_id: Some(wid),
        command: ShellCommand::OpenSearch,
    });
    let _ = egui_shell.dispatch_shell(ShellAction::SearchQueryChanged {
        window_id: wid,
        query: "/überño.*привет/i".to_string(),
    });
    let _ = egui_shell.dispatch_shell(ShellAction::SearchStep {
        window_id: Some(wid),
        forward: true,
    });
    {
        let uf = egui_shell
            .shell_core()
            .unified_feed_stream(container_id)
            .expect("uf");
        assert_eq!(
            uf.focused_idx, 2,
            "UnifiedFeed SearchStep must jump to Unicode-matched note item"
        );
        assert_eq!(
            uf.jump_list.entries().last().map(|e| e.scroll_y),
            Some(188.0),
            "UnifiedFeed SearchStep must record pre-search scroll_y directly in VirtualStream::jump_list"
        );
    }
    let _ = egui_shell.dispatch_shell(ShellAction::UnifiedFeedStreamAction {
        container_id,
        action_id: STREAM_ACTION_JUMP_BACK.to_string(),
    });
    {
        let uf = egui_shell
            .shell_core()
            .unified_feed_stream(container_id)
            .expect("uf");
        assert_eq!(
            uf.focused_idx, 0,
            "Ctrl+o JumpBack must restore pre-search item 0"
        );
        assert_eq!(
            uf.scroll_y, 188.0,
            "Ctrl+o JumpBack must restore pre-search scroll_y"
        );
    }
}

#[tokio::test]
async fn unified_feed_hybrid_filter_editor_two_way_syncs_quick_add_toggles_and_text_area_in_iced() {
    use scry_runtime::SettingsControlSpec;

    let sandbox = TestSandbox::new("unified_feed_hybrid_filters_iced");
    let profile = scry_runtime::ShellProfile::sandboxed("scry", "scry", false, sandbox.path());
    let router = scry_iced::ViewRouter::new().with_plugin(NotesPlugin::new());
    let (mut shell, _) = scry_iced::BrowserShell::new(profile, router);

    // 1. Add a rule via Quick-Add -> updates unified_feed_filter_rules_text live
    for msg in [
        ShellSettingsMessage::SetUnifiedFeedFilterDraftAction(FeedFilterAction::CollapseStub),
        ShellSettingsMessage::SetUnifiedFeedFilterDraftPattern("/spoiler\\s+alert/i".to_string()),
        ShellSettingsMessage::AddUnifiedFeedFilterRule,
    ] {
        let _ = shell.update(scry_iced::ShellMessage::Settings(SettingsEvent::ui(
            msg, false,
        )));
    }

    let spec = shell
        .settings()
        .global_section_spec("appearance", shell.router().runtime());
    match spec.find_text_area("unified_feed_filter_rules_text") {
        Some(SettingsControlSpec::TextArea { value, .. }) => {
            assert_eq!(value, "/spoiler\\s+alert/i; stub");
        }
        other => panic!("expected unified_feed_filter_rules_text TextArea, got {other:?}"),
    }

    // 2. Edit unified_feed_filter_rules_text directly -> updates unified_feed_filter_rules live!
    let _ = shell.update(scry_iced::ShellMessage::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetUnifiedFeedFilterRulesText(
            "# comment\ncrypto scam; hide\n#ad; stub\n# disabled: @bot; hide".to_string(),
        ),
        false,
    )));
    assert_eq!(shell.settings().unified_feed_filter_rules.len(), 3);
    assert_eq!(
        shell.settings().unified_feed_filter_rules[1].action,
        FeedFilterAction::CollapseStub
    );
    assert!(!shell.settings().unified_feed_filter_rules[2].enabled);

    // 3. Invalid regex in unified_feed_filter_rules_text keeps 3 valid rules without panic
    let _ = shell.update(scry_iced::ShellMessage::Settings(SettingsEvent::ui(
        ShellSettingsMessage::SetUnifiedFeedFilterRulesText("/[unclosed(/i; hide".to_string()),
        false,
    )));
    assert_eq!(shell.settings().unified_feed_filter_rules.len(), 3);

    // 4. Open scry://settings/appearance in scry-iced and lay out multi-line text_editor cleanly
    let _ = shell.open_settings_tab(Some("appearance"));
    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");
    let mut el = shell.view();
    let mut tree = Tree::empty();
    tree.diff(&mut el);
    el.layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(iced::Size::ZERO, iced::Size::new(1100.0, 800.0)),
    );
    assert!(tree.size.width > 0.0);
}

#[cfg(all(
    feature = "chan",
    feature = "x",
    feature = "reddit",
    feature = "rss",
    feature = "hn",
    feature = "forum"
))]
#[test]
fn test_tab_switch_emits_scroll_to_y_including_zero_across_all_plugins() {
    use scry_core::ShellCommand;
    use scry_plugin_chan::{CHAN_PLUGIN_ID, ChanPlugin, Message as ChanMessage};
    use scry_plugin_chan::model::api::{Post as ChanPost, Thread as ChanThread};
    use scry_plugin_forum::{FORUM_PLUGIN_ID, ForumPlugin};
    use scry_plugin_hn::{HN_PLUGIN_ID, HnPlugin};
    use scry_plugin_reddit::{REDDIT_PLUGIN_ID, RedditPlugin};
    use scry_plugin_rss::{RSS_PLUGIN_ID, RssPlugin};
    use scry_plugin_x::{X_PLUGIN_ID, XPlugin};
    use scry_runtime::{RuntimeRouter, ScrollOp, ShellAction, ShellCore};

    let (_sb, mut core) = ShellCore::sandboxed(
        "tab_switch_scroll_restore_all_plugins",
        RuntimeRouter::new()
            .with_plugin(ChanPlugin::new())
            .with_plugin(XPlugin::new())
            .with_plugin(RedditPlugin::new())
            .with_plugin(RssPlugin::new())
            .with_plugin(HnPlugin::new())
            .with_plugin(ForumPlugin::new()),
    );
    core.set_settle_capture(false);

    let active_tab = |c: &ShellCore| {
        c.workspace()
            .focused_window()
            .and_then(|w| w.active_tab_id())
            .expect("active tab")
    };
    let has_scroll_to_y = |fx: &scry_runtime::HostEffects, tab_id: scry_core::TabId, expected: f32| {
        fx.scroll_intents.iter().any(|(_, intents)| {
            intents.iter().any(|intent| {
                intent.tab_id == tab_id
                    && matches!(intent.op, ScrollOp::ScrollToY(y) if (y - expected).abs() < 0.5)
            })
        })
    };

    // 1. Chan: Tab A at y=0.0, Tab B at y=1200.0; switching B -> A MUST emit ScrollToY(0.0)
    // so iced's reused scrollable::State never bleeds Tab B's bottom offset into Tab A!
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("https://boards.4chan.org/g/thread/1000".to_string()),
    });
    let chan_a = active_tab(&core);
    let repo = core
        .router()
        .plugin::<ChanPlugin>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let thread_a = ChanThread::new(vec![ChanPost {
        no: 1000,
        resto: 0,
        com: Some("OP A".to_string()),
        ..Default::default()
    }]);
    let _ = core.dispatch(ShellAction::PluginMessage(
        scry_runtime::RouterMessage::new(
            CHAN_PLUGIN_ID,
            ChanMessage::prepared_thread(
                &repo,
                false,
                chan_a,
                "g".to_string(),
                1000,
                false,
                Ok(thread_a),
            ),
        ),
    ));

    let _ = core.dispatch(ShellAction::Command {
        window_id: None,
        command: ShellCommand::NewTab,
    });
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("https://boards.4chan.org/g/thread/2000".to_string()),
    });
    let chan_b = active_tab(&core);
    let thread_b = ChanThread::new(vec![ChanPost {
        no: 2000,
        resto: 0,
        com: Some("OP B".to_string()),
        ..Default::default()
    }]);
    let _ = core.dispatch(ShellAction::PluginMessage(
        scry_runtime::RouterMessage::new(
            CHAN_PLUGIN_ID,
            ChanMessage::prepared_thread(
                &repo,
                false,
                chan_b,
                "g".to_string(),
                2000,
                false,
                Ok(thread_b),
            ),
        ),
    ));
    core.router_mut()
        .plugin_tabs_mut::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get_mut(chan_b))
        .expect("chan B tab")
        .set_scroll_y(1200.0);

    let fx_to_a = core.dispatch(ShellAction::SelectTab {
        window_id: None,
        tab_id: chan_a,
    });
    assert!(
        has_scroll_to_y(&fx_to_a, chan_a, 0.0),
        "Switching from bottom-scrolled Chan tab B to top-of-thread tab A must emit ScrollToY(0.0); got {:?}",
        fx_to_a.scroll_intents
    );

    let fx_to_b = core.dispatch(ShellAction::SelectTab {
        window_id: None,
        tab_id: chan_b,
    });
    assert!(
        has_scroll_to_y(&fx_to_b, chan_b, 1200.0),
        "Switching back to Chan tab B must emit ScrollToY(1200.0); got {:?}",
        fx_to_b.scroll_intents
    );

    // 2. HN & Forum: both y=0.0 and non-zero scroll_y restore cleanly on tab switch
    let _ = core.dispatch(ShellAction::Command {
        window_id: None,
        command: ShellCommand::NewTab,
    });
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("https://news.ycombinator.com/top".to_string()),
    });
    let hn_tab = active_tab(&core);
    core.router_mut()
        .plugin_tabs_mut::<HnPlugin>(HN_PLUGIN_ID)
        .and_then(|t| t.get_mut(hn_tab))
        .expect("hn tab")
        .stream
        .scroll_y = 540.0;

    let _ = core.dispatch(ShellAction::Command {
        window_id: None,
        command: ShellCommand::NewTab,
    });
    let _ = core.dispatch(ShellAction::SubmitUrl {
        window_id: None,
        url: Some("https://vi-control.net/community/".to_string()),
    });
    let forum_tab = active_tab(&core);
    core.router_mut()
        .plugin_tabs_mut::<ForumPlugin>(FORUM_PLUGIN_ID)
        .and_then(|t| t.get_mut(forum_tab))
        .expect("forum tab")
        .stream
        .scroll_y = 0.0;

    let fx_hn = core.dispatch(ShellAction::SelectTab {
        window_id: None,
        tab_id: hn_tab,
    });
    assert!(
        has_scroll_to_y(&fx_hn, hn_tab, 540.0),
        "HN tab must emit ScrollToY(540.0) on switch back"
    );

    let fx_forum = core.dispatch(ShellAction::SelectTab {
        window_id: None,
        tab_id: forum_tab,
    });
    assert!(
        has_scroll_to_y(&fx_forum, forum_tab, 0.0),
        "Forum tab at y=0.0 must emit ScrollToY(0.0) on switch back"
    );

    // 3. X, Reddit, RSS at y=0.0 also emit ScrollToY(0.0) on switch back
    for (url, pid) in [
        ("https://x.com/home", X_PLUGIN_ID),
        ("https://www.reddit.com/r/rust/", REDDIT_PLUGIN_ID),
        ("rss://feeds", RSS_PLUGIN_ID),
    ] {
        let _ = core.dispatch(ShellAction::Command {
            window_id: None,
            command: ShellCommand::NewTab,
        });
        let _ = core.dispatch(ShellAction::SubmitUrl {
            window_id: None,
            url: Some(url.to_string()),
        });
        let tid = active_tab(&core);
        let _ = core.dispatch(ShellAction::SelectTab {
            window_id: None,
            tab_id: hn_tab,
        });
        let fx_back = core.dispatch(ShellAction::SelectTab {
            window_id: None,
            tab_id: tid,
        });
        assert!(
            has_scroll_to_y(&fx_back, tid, 0.0),
            "Plugin '{pid}' tab at y=0.0 must emit ScrollToY(0.0) on switch back; got {:?}",
            fx_back.scroll_intents
        );
    }
}


}
