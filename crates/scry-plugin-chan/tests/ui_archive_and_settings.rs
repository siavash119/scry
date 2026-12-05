#![cfg(feature = "iced")]

mod common;
use common::create_test_app;

use iced::keyboard::key::{Code, Named};
use iced::keyboard::{Key, Modifiers};
use scry_core::{DomainKeyCode, DomainNamedKey, KeyPressInput, ShellCommand};
use scry_iced::{
    PendingSettingsReset, ProfilePathKind, SearchBarMessage, SettingsOutcome, SettingsStatus,
    ShellMessage, SidebarMessage, key_press_input_from_iced,
};
use scry_plugin_chan::gui::app::{CHAN_PLUGIN_ID, Message};
use scry_plugin_chan::gui::components::PostStreamMessage;
use scry_plugin_chan::gui::components::board_view::BoardMessage;
use scry_plugin_chan::model::settings::{SettingsMessage, SettingsNumericField};
use scry_plugin_chan::gui::components::thread_view::ThreadViewMode;
use scry_plugin_chan::model::command::ChanCommand;
use scry_plugin_chan::model::tab::{ChanRoute, ChanTabKindExt, TabKind};

fn parse_key_command(input: &KeyPressInput, is_input_focused: bool) -> Option<ChanCommand> {
    use scry_core::{
        CompiledPluginKeybinds, KeySequenceState, SequenceMatchOutcome,
        default_stream_keybind_specs,
    };
    use scry_runtime::PluginCore;
    use std::collections::HashMap;

    let empty = HashMap::new();
    let chan_specs = scry_plugin_chan::ChanCore::new_plugin().keybind_specs();
    let chan_compiled = CompiledPluginKeybinds::compile(&chan_specs, &empty);
    let mut seq = KeySequenceState::default();
    if let SequenceMatchOutcome::Matched(act) =
        chan_compiled.match_input("chan", input, is_input_focused, &mut seq)
    {
        return ChanCommand::from_action_name(&act);
    }
    let shared_specs = default_stream_keybind_specs();
    let shared_compiled = CompiledPluginKeybinds::compile(&shared_specs, &empty);
    let mut s_seq = KeySequenceState::default();
    if let SequenceMatchOutcome::Matched(act) =
        shared_compiled.match_input("shared", input, is_input_focused, &mut s_seq)
    {
        return ChanCommand::from_action_name(&act);
    }
    None
}

#[test]
fn test_iced_app_search_filter_and_view_mode_toggle() {
    let mut app = create_test_app();
    let active_id = app.active_tab_id().unwrap();

    let _ = app.send(Message::Board(BoardMessage::FilterChanged(
        "linux".to_string(),
    )));
    assert_eq!(app.tab(active_id).search_filter(), "linux");

    let _ = app.send(Message::PostStream(PostStreamMessage::FilterChanged(
        "rust".to_string(),
    )));
    assert_eq!(app.tab(active_id).search_filter(), "rust");

    let _ = app.send(Message::PostStream(PostStreamMessage::ViewModeChanged(
        ThreadViewMode::Gallery,
    )));
    assert_eq!(app.tab(active_id).view_mode(), ThreadViewMode::Gallery);

    let _ = app.send(Message::PostStream(PostStreamMessage::ViewModeChanged(
        ThreadViewMode::ImagesOnly,
    )));
    assert_eq!(app.tab(active_id).view_mode(), ThreadViewMode::ImagesOnly);
}

#[test]
fn test_auto_thread_updater_toggle() {
    let mut app = create_test_app();
    let initial_setting = app.chan().settings.auto_update_threads;

    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleAutoUpdate));
    assert_eq!(app.chan().settings.auto_update_threads, !initial_setting);

    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleAutoUpdate));
    assert_eq!(app.chan().settings.auto_update_threads, initial_setting);
}

#[test]
fn test_keyboard_command_shortcuts_all_functional() {
    let empty_mod = Modifiers::empty();
    let ctrl_mod = Modifiers::CTRL;

    // Search and filter keybinds
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("/".into()), &Code::Slash, &empty_mod),
            false,
        ),
        Some(scry_core::ShellCommand::OpenSearch)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("f".into()), &Code::KeyF, &ctrl_mod),
            false,
        ),
        Some(ChanCommand::FocusFilterInput)
    );

    // Vim navigation
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("j".into()), &Code::KeyJ, &empty_mod),
            false,
        ),
        Some(ChanCommand::NavigateNext)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("k".into()), &Code::KeyK, &empty_mod),
            false,
        ),
        Some(ChanCommand::NavigatePrev)
    );

    // Media controls
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character(" ".into()), &Code::Space, &empty_mod),
            false,
        ),
        Some(ChanCommand::ToggleVideoPlayback)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("m".into()), &Code::KeyM, &empty_mod),
            false,
        ),
        Some(ChanCommand::ToggleVideoMute)
    );

    // Tab renaming
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Named(Named::F2), &Code::F2, &empty_mod),
            false,
        ),
        Some(scry_core::ShellCommand::RenameActiveTab)
    );
}

#[test]
fn test_keyboard_commands_dispatch_in_iced_app() {
    let mut app = create_test_app();
    let board_tab_id = app.active_tab_id().unwrap();

    // 1. New Tab command (Ctrl+t)
    let _ = app.shell_cmd(scry_core::ShellCommand::NewTab);
    assert_eq!(app.tree().nodes.len(), 2);

    // 2. Tab Navigation commands (Ctrl+Tab, Ctrl+Shift+Tab)
    let _ = app.shell_cmd(scry_core::ShellCommand::SelectNextTab);
    let _ = app.shell_cmd(scry_core::ShellCommand::SelectPrevTab);

    // Activate the /g/ board tab so plugin commands target an active ChanPlugin tab
    let _ = app.select_tab(board_tab_id);
    assert_eq!(app.active_tab_id(), Some(board_tab_id));

    // 3. View toggling (i, v)
    let _ = app.cmd(ChanCommand::ToggleImagesOnly);
    assert_eq!(app.tab(board_tab_id).view_mode(), ThreadViewMode::ImagesOnly);

    let _ = app.cmd(ChanCommand::ToggleGallery);
    assert_eq!(app.tab(board_tab_id).view_mode(), ThreadViewMode::Gallery);

    let _ = app.cmd(ChanCommand::ToggleGallery);
    assert_eq!(app.tab(board_tab_id).view_mode(), ThreadViewMode::All);

    // 4. Sidebar toggle (Ctrl+b)
    let initial_sidebar = app.is_sidebar_visible();
    let _ = app.shell_cmd(scry_core::ShellCommand::ToggleSidebar);
    assert_eq!(app.is_sidebar_visible(), !initial_sidebar);

    // 5. Global UI & Font scaling (`Ctrl+=`, `Ctrl+0` via ShellCommand)
    let _ = app.shell_cmd(scry_core::ShellCommand::IncreaseUiScale);
    assert!((app.shell_settings().ui_scale - 1.1).abs() < 1e-4);
    let _ = app.shell_cmd(scry_core::ShellCommand::ResetUiScale);
    assert!((app.shell_settings().ui_scale - 1.0).abs() < 1e-4);

    // 5b. Focus filter posts input (f / Ctrl+f) and close search overlay (Esc)
    let _ = app.shell_cmd(scry_core::ShellCommand::OpenSearch);
    assert!(app.is_search_open());
    let _ = app.cmd(ChanCommand::FocusFilterInput);
    let _ = app.shell_cmd(scry_core::ShellCommand::CloseOverlay);
    assert!(!app.is_search_open());

    // 6. Media expansion toggle (e, E)
    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleExpandMedia(
        vec![999],
    )));
    assert!(app.tab(board_tab_id).is_media_path_expanded(&[999]));
    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleExpandMedia(
        vec![999],
    )));
    assert!(!app.tab(board_tab_id).is_media_path_expanded(&[999]));

    // 7. Vim navigation (j, k, g, G) on board view
    app.tab_mut(board_tab_id)
        .set_board_data(Some(scry_plugin_chan::model::api::index::IndexPage {
            threads: vec![
                scry_plugin_chan::model::api::index::PageThread::default(),
                scry_plugin_chan::model::api::index::PageThread::default(),
                scry_plugin_chan::model::api::index::PageThread::default(),
            ],
        }));

    assert_eq!(app.tab(board_tab_id).focused_idx(), 0);
    let _ = app.cmd(ChanCommand::NavigateNext);
    assert_eq!(app.tab(board_tab_id).focused_idx(), 1);
    let _ = app.cmd(ChanCommand::NavigateNext);
    assert_eq!(app.tab(board_tab_id).focused_idx(), 2);
    let _ = app.cmd(ChanCommand::NavigatePrev);
    assert_eq!(app.tab(board_tab_id).focused_idx(), 1);
    let _ = app.cmd(ChanCommand::NavigateBottom);
    assert_eq!(app.tab(board_tab_id).focused_idx(), 2);
    let _ = app.cmd(ChanCommand::NavigateTop);
    assert_eq!(app.tab(board_tab_id).focused_idx(), 0);
}

#[test]
fn test_settings_save_and_reload() {
    let temp_dir = scry_plugin_chan::model::settings::TestSandbox::new("settings_reload");
    let config_file = temp_dir.join("settings.json");

    let settings = scry_plugin_chan::model::settings::AppSettings {
        auto_update_interval_secs: 45,
        ..Default::default()
    };
    settings.save_to(&config_file).unwrap();

    let loaded = scry_plugin_chan::model::settings::AppSettings::load_from(&config_file).unwrap();
    assert_eq!(loaded.auto_update_interval_secs, 45);
}

#[test]
fn test_jk_navigation_skips_hidden_posts_when_filtering_images_only() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread(
            "g".to_string(),
            100,
            "".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(t1);

    // Thread structure:
    // Post 0: OP with image
    // Post 1: Text-only (no file)
    // Post 2: Text-only (no file)
    // Post 3: Reply with image
    // Post 4: Text-only (no file)
    // Post 5: Reply with image
    let thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 100,
                tim: Some(100),
                ext: Some(".jpg".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 101,
                com: Some("Text 1".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 102,
                com: Some("Text 2".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 103,
                tim: Some(103),
                ext: Some(".png".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 104,
                com: Some("Text 3".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 105,
                tim: Some(105),
                ext: Some(".gif".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    app.tab_mut(t1).set_thread_data(Some(thread));
    app.tab_mut(t1).focus_item(0);

    // Toggle Images Only view mode
    let _ = app.cmd(ChanCommand::ToggleImagesOnly);
    assert_eq!(app.tab(t1).view_mode(), ThreadViewMode::ImagesOnly);

    // Press 'j' (NavigateNext): must skip post 1 and 2, jumping straight to visible post 3!
    let _ = app.cmd(ChanCommand::NavigateNext);
    assert_eq!(
        app.tab(t1).focused_idx(),
        3,
        "j must skip text posts and land on next image post (idx 3)"
    );

    // Press 'j' again: must skip post 4, jumping straight to visible post 5!
    let _ = app.cmd(ChanCommand::NavigateNext);
    assert_eq!(
        app.tab(t1).focused_idx(),
        5,
        "j must skip text post and land on next image post (idx 5)"
    );

    // Press 'k' (NavigatePrev): must skip post 4, jumping straight back to visible post 3!
    let _ = app.cmd(ChanCommand::NavigatePrev);
    assert_eq!(
        app.tab(t1).focused_idx(),
        3,
        "k must skip text post and land on previous image post (idx 3)"
    );

    // Press 'k' again: jumps back to visible post 0!
    let _ = app.cmd(ChanCommand::NavigatePrev);
    assert_eq!(app.tab(t1).focused_idx(), 0, "k must land on image post 0");
}

#[test]
fn test_in_page_bottom_search_bar_flow() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread(
            "g".to_string(),
            100,
            "".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(t1);

    let thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 100,
                resto: 0,
                sub: Some("Rust Programming".to_string()),
                com: Some("Hello World from post one".to_string()),
                name: "Anonymous".to_string(),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 101,
                resto: 100,
                com: Some("Learning Python today".to_string()),
                name: "Dev".to_string(),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 102,
                resto: 100,
                com: Some("RUST is very fast and safe".to_string()),
                name: "Ferris".to_string(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    {
        let state = app.tab_mut(t1);
        state.set_thread_data(Some(thread));
        state.focus_item(0);
    }
    app.ensure_comment_contents(t1);

    // 1. Initially bottom search bar is closed
    assert!(!app.is_search_open());

    // 2. Pressing '/' opens bottom search bar and focuses input
    let _ = app.shell_cmd(scry_core::ShellCommand::OpenSearch);
    assert!(app.is_search_open());

    // 3. Typing in search bar does NOT filter posts; searches among visible posts (case-insensitive & regex supported)
    let _ = app.search_bar(SearchBarMessage::QueryChanged("rust".to_string()));
    assert_eq!(app.tab(t1).in_page_search_query(), "rust");

    // All 3 posts remain visible in thread view
    let matches = app.tab(t1).matching_visible_post_indices("g", &[]);
    assert_eq!(matches, vec![0, 2]); // Post 100 ("Rust Programming") and Post 102 ("RUST is very fast")

    // 4. Test regex support (e.g. `post \w+`)
    let _ = app.search_bar(SearchBarMessage::QueryChanged(r"post \w+".to_string()));
    let regex_matches = app.tab(t1).matching_visible_post_indices("g", &[]);
    assert_eq!(regex_matches, vec![0]); // Matches "post one"

    // 5. Back to "rust"
    let _ = app.search_bar(SearchBarMessage::QueryChanged("rust".to_string()));

    // 6. Hitting 'Enter' (SearchBarMessage::Submit) navigates to first match relative to currently selected post,
    // puts focus onto the view (exits search text input), and keeps search bottom bar visible!
    app.tab_mut(t1).focus_item(0);
    let _ = app.search_bar(SearchBarMessage::Submit);
    assert_eq!(app.tab(t1).focused_idx(), 2);
    assert!(
        app.is_search_open(),
        "Search bottom bar must remain visible after hitting Enter"
    );

    // Next again wraps around to 0
    let _ = app.shell_cmd(scry_core::ShellCommand::FindNext);
    assert_eq!(app.tab(t1).focused_idx(), 0);

    // Pressing 'N' (FindPrev) goes backward to 2
    let _ = app.shell_cmd(scry_core::ShellCommand::FindPrev);
    assert_eq!(app.tab(t1).focused_idx(), 2);

    // 7. Enable "highlight matches"
    assert!(!app.tab(t1).in_page_search_highlight());
    let _ = app.search_bar(SearchBarMessage::ToggleHighlight);
    assert!(app.tab(t1).in_page_search_highlight());

    // Set scroll position before closing
    app.tab_mut(t1).set_scroll_y(150.0);
    let scroll_before = app.tab(t1).scroll_y();

    // Render view with search bar and match highlights
    let _ = app.view();

    // 8. Pressing 'esc' hides the bottom bar, removes highlighting of matches, and does NOT change scroll position
    let _ = app.shell_cmd(scry_core::ShellCommand::CloseOverlay);
    assert!(!app.is_search_open(), "Search bar must be hidden on Esc");
    assert!(
        !app.tab(t1).in_page_search_highlight(),
        "Match highlighting must be removed on Esc"
    );
    assert_eq!(
        app.tab(t1).scroll_y(),
        scroll_before,
        "Esc must not change scroll position"
    );

    // Render view confirms normal clean view without bottom bar and with scroll preserved
    let _ = app.view();
    assert_eq!(app.tab(t1).scroll_y(), scroll_before);
}

#[test]
fn test_search_on_board_view() {
    let mut app = create_test_app();

    let b1 = app.add_tab(
        None,
        "/g/ - Board".to_string(),
        TabKind::board("g".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(b1);

    let index_page = scry_plugin_chan::model::api::index::IndexPage {
        threads: vec![
            scry_plugin_chan::model::api::index::PageThread {
                posts: vec![scry_plugin_chan::model::api::post::Post {
                    no: 500,
                    resto: 0,
                    sub: Some("ThinkPad General".to_string()),
                    com: Some("Discuss best laptops".to_string()),
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            scry_plugin_chan::model::api::index::PageThread {
                posts: vec![scry_plugin_chan::model::api::post::Post {
                    no: 600,
                    resto: 0,
                    sub: Some("Daily Programming Thread".to_string()),
                    com: Some("What are you building in Rust?".to_string()),
                    name: "Dev".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            scry_plugin_chan::model::api::index::PageThread {
                posts: vec![
                    scry_plugin_chan::model::api::post::Post {
                        no: 700,
                        resto: 0,
                        sub: Some("Linux Desktop Setup".to_string()),
                        com: Some("Show your rice".to_string()),
                        name: "Anon".to_string(),
                        ..Default::default()
                    },
                    scry_plugin_chan::model::api::post::Post {
                        no: 701,
                        resto: 700,
                        com: Some("I use a custom thinkpad kernel".to_string()),
                        name: "Hacker".to_string(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        ],
    };

    {
        let state = app.tab_mut(b1);
        state.set_board_data(Some(index_page));
        state.focus_item(0);
    }

    // 1. Press '/' to open in-page search on board view
    let _ = app.shell_cmd(scry_core::ShellCommand::OpenSearch);
    assert!(app.is_search_open());

    // 2. Type regex query: "thinkpad" (case-insensitive) matches thread 0 (OP sub) and thread 2 (reply com)
    let _ = app.search_bar(SearchBarMessage::QueryChanged("thinkpad".to_string()));
    let matches = app.tab(b1).matching_visible_post_indices("g", &[]);
    assert_eq!(
        matches,
        vec![0, 2],
        "Search on board view must find matches in OP and replies"
    );

    // 3. Press Enter (Submit) navigates to first match relative to focused_idx 0 -> 2
    let _ = app.search_bar(SearchBarMessage::Submit);
    assert_eq!(app.tab(b1).focused_idx(), 2);
    assert!(app.is_search_open());

    // 4. Press 'n' (FindNext) wraps back to 0
    let _ = app.shell_cmd(scry_core::ShellCommand::FindNext);
    assert_eq!(app.tab(b1).focused_idx(), 0);

    // 5. Press 'N' (FindPrev) navigates back to 2
    let _ = app.shell_cmd(scry_core::ShellCommand::FindPrev);
    assert_eq!(app.tab(b1).focused_idx(), 2);

    // 6. Toggle highlight matches on board view
    let _ = app.search_bar(SearchBarMessage::ToggleHighlight);
    assert!(app.tab(b1).in_page_search_highlight());

    // 7. Render view with search bar and match badges on board view
    let _ = app.view();

    // 8. Press 'esc' closes search bar and clears highlights
    let _ = app.shell_cmd(scry_core::ShellCommand::CloseOverlay);
    assert!(!app.is_search_open());
    assert!(!app.tab(b1).in_page_search_highlight());

    let _ = app.view();
}

#[test]
fn test_arrows_and_page_up_down_scroll_view_not_change_tabs() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread(
            "g".to_string(),
            10,
            "".to_string(),
            "4chan".to_string(),
        ),
    );
    let _t2 = app.add_tab(
        None,
        "/v/ - #20".to_string(),
        TabKind::thread(
            "v".to_string(),
            20,
            "".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(t1);

    // Initial state: t1 is active, scroll_y is 100.0
    app.tab_mut(t1).set_scroll_y(100.0);

    // 1. Pressing Down Arrow (ScrollViewDown) scrolls view down and does NOT change tabs
    let _ = app.cmd(ChanCommand::ScrollViewDown);
    assert_eq!(app.active_tab_id(), Some(t1), "Down Arrow must not change tab");
    assert_eq!(app.tab(t1).scroll_y(), 180.0, "Down Arrow must scroll view down");

    // 2. Pressing Up Arrow (ScrollViewUp) scrolls view up and does NOT change tabs
    let _ = app.cmd(ChanCommand::ScrollViewUp);
    assert_eq!(app.active_tab_id(), Some(t1), "Up Arrow must not change tab");
    assert_eq!(app.tab(t1).scroll_y(), 100.0, "Up Arrow must scroll view up");

    // 3. Pressing Page Down (ScrollViewPageDown) scrolls by page and does NOT change tabs
    let _ = app.cmd(ChanCommand::ScrollViewPageDown);
    assert_eq!(app.active_tab_id(), Some(t1), "Page Down must not change tab");
    assert!(app.tab(t1).scroll_y() > 100.0, "Page Down must scroll view down");

    // 4. Pressing Page Up (ScrollViewPageUp) scrolls by page up and does NOT change tabs
    let _ = app.cmd(ChanCommand::ScrollViewPageUp);
    assert_eq!(app.active_tab_id(), Some(t1), "Page Up must not change tab");

    // 5. Verify keyboard parsing: ArrowUp / ArrowDown / PageUp / PageDown parse to scroll commands
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(
                &Key::Named(Named::ArrowDown),
                &Code::ArrowDown,
                &Modifiers::empty(),
            ),
            false,
        ),
        Some(ChanCommand::ScrollViewDown)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(
                &Key::Named(Named::ArrowUp),
                &Code::ArrowUp,
                &Modifiers::empty(),
            ),
            false,
        ),
        Some(ChanCommand::ScrollViewUp)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(
                &Key::Named(Named::PageDown),
                &Code::PageDown,
                &Modifiers::empty(),
            ),
            false,
        ),
        Some(ChanCommand::ScrollViewPageDown)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("d".into()), &Code::KeyD, &Modifiers::CTRL),
            false,
        ),
        Some(ChanCommand::ScrollViewPageDown)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(
                &Key::Named(Named::PageUp),
                &Code::PageUp,
                &Modifiers::empty(),
            ),
            false,
        ),
        Some(ChanCommand::ScrollViewPageUp)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("u".into()), &Code::KeyU, &Modifiers::CTRL),
            false,
        ),
        Some(ChanCommand::ScrollViewPageUp)
    );

    // 6. Ctrl+Tab still cycles tabs
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Named(Named::Tab), &Code::Tab, &Modifiers::CTRL),
            false,
        ),
        Some(scry_core::ShellCommand::SelectNextTab)
    );
}

#[test]
fn test_post_font_scaling_keybinds_and_view_rendering() {
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;

    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - 100".to_string(),
        TabKind::thread(
            "g".to_string(),
            100,
            "".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(t1);

    let thread = Thread {
        posts: vec![Post {
            no: 100,
            resto: 0,
            name: "Anonymous".to_string(),
            sub: Some("Test Subject".to_string()),
            com: Some("Font scaling test comment\n>greentext line\n>>100".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    };

    app.tab_mut(t1).set_thread_data(Some(thread));
    app.ensure_comment_contents(t1);

    // 1. Initial UI scale is 1.0
    assert!((app.shell_settings().ui_scale - 1.0).abs() < 1e-4);
    let _ = app.view();

    // 2. Increase UI scale via global shell keybind (`ShellCommand::IncreaseUiScale`)
    let _ = app.shell_cmd(scry_core::ShellCommand::IncreaseUiScale);
    assert!((app.shell_settings().ui_scale - 1.1).abs() < 1e-4);
    let _ = app.view();

    // 3. Increase UI scale further
    let _ = app.shell_cmd(scry_core::ShellCommand::IncreaseUiScale);
    let _ = app.shell_cmd(scry_core::ShellCommand::IncreaseUiScale);
    let _ = app.shell_cmd(scry_core::ShellCommand::IncreaseUiScale);
    let _ = app.shell_cmd(scry_core::ShellCommand::IncreaseUiScale);
    assert!((app.shell_settings().ui_scale - 1.5).abs() < 1e-4);
    let _ = app.view();

    // 4. Decrease UI scale via global shell keybind (`ShellCommand::DecreaseUiScale`)
    let _ = app.shell_cmd(scry_core::ShellCommand::DecreaseUiScale);
    assert!((app.shell_settings().ui_scale - 1.4).abs() < 1e-4);
    let _ = app.view();

    // 5. Reset UI scale via global shell keybind (`ShellCommand::ResetUiScale`)
    let _ = app.shell_cmd(scry_core::ShellCommand::ResetUiScale);
    assert!((app.shell_settings().ui_scale - 1.0).abs() < 1e-4);
    let _ = app.view();

    // 6. Test UI scaling messages from Browser Shell General Settings UI
    let _ = app.shell_settings_msg(scry_iced::ShellSettingsMessage::IncreaseUiScale);
    assert!((app.shell_settings().ui_scale - 1.1).abs() < 1e-4);
    let _ = app.shell_settings_msg(scry_iced::ShellSettingsMessage::DecreaseUiScale);
    assert!((app.shell_settings().ui_scale - 1.0).abs() < 1e-4);
    let _ = app.shell_settings_msg(scry_iced::ShellSettingsMessage::DecreaseUiScale);
    assert!((app.shell_settings().ui_scale - 0.9).abs() < 1e-4);
    let _ = app.shell_settings_msg(scry_iced::ShellSettingsMessage::ResetUiScale);
    assert!((app.shell_settings().ui_scale - 1.0).abs() < 1e-4);
}

#[test]
fn test_ui_settings_modal_keybind_updates_in_app() {
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;

    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - Thread 100".to_string(),
        TabKind::thread(
            "g".to_string(),
            100,
            "".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(t1);

    let thread = Thread {
        posts: vec![
            Post {
                no: 100,
                resto: 0,
                ..Default::default()
            },
            Post {
                no: 101,
                resto: 100,
                ..Default::default()
            },
            Post {
                no: 102,
                resto: 100,
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    {
        let state = app.tab_mut(t1);
        state.set_thread_data(Some(thread));
        state.focus_item(0);
    }

    // 1. Open standalone SettingsWindow on the Keybindings section and render
    let _ = app.open_settings(Some("keybindings"));
    assert!(app.is_settings_window_open());
    assert_eq!(app.settings_window_section(), "keybindings");
    let _ = app.view();
    let _ = app.view_settings_window();

    // 2. Typing trailing commas works without being stripped in SettingsController draft state
    let _ = app.apply_settings(|ctrl, router| {
        ctrl.set_plugin_keybind(CHAN_PLUGIN_ID, "copy_post_media", "Ctrl+p,", router);
        SettingsOutcome::none()
    });
    assert_eq!(
        app.settings()
            .plugin_keybind_draft(CHAN_PLUGIN_ID, "copy_post_media"),
        Some("Ctrl+p,"),
        "Comma in progress must not be stripped from UI text input"
    );

    // 3. User finishes typing "Ctrl+j, Down" for SharedKeybind stream_next:
    let _ = app.apply_settings(|ctrl, _router| {
        ctrl.set_stream_keybind("stream_next", "Ctrl+j, Down");
        SettingsOutcome::none()
    });
    assert!(
        app.shell_settings()
            .stream_keybinds
            .contains_key("stream_next")
    );

    // Close settings window
    let _ = app.close_settings_window();
    assert!(!app.is_settings_window_open());

    // 4. Default key 'j' must NOT work anymore because navigate_next was rebound to "Ctrl+j, Down"
    let _ = app.press_iced_key(&Key::Character("j".into()), &Code::KeyJ, &Modifiers::empty(), false);
    assert_eq!(
        app.tab(t1).focused_idx(),
        0,
        "Old default 'j' must NOT navigate next when rebound"
    );

    // 5. New keybind 'Ctrl+j' works and navigates to post 1
    let _ = app.press_iced_key(&Key::Character("j".into()), &Code::KeyJ, &Modifiers::CTRL, false);
    assert_eq!(
        app.tab(t1).focused_idx(),
        1,
        "'Ctrl+j' must trigger navigate_next"
    );

    // 6. Second keybind "Down" ALSO works and navigates to post 2
    let _ = app.press_iced_key(
        &Key::Named(Named::ArrowDown),
        &Code::ArrowDown,
        &Modifiers::empty(),
        false,
    );
    assert_eq!(
        app.tab(t1).focused_idx(),
        2,
        "Second keybind 'Down' must ALSO trigger navigate_next"
    );

    // 7. Reset all keybindings to factory defaults restores 'j' and surfaces status in settings footer
    app.settings_mut()
        .request_reset(PendingSettingsReset::AllKeybindings);
    assert!(app.pending_settings_reset().is_some());
    let _ = app.apply_settings(|ctrl, router| ctrl.confirm_pending_reset(router));
    assert!(!app.shell_settings().stream_keybinds.contains_key("stream_next"));
    assert!(!app.shell_settings().plugin_keybinds.contains_key(CHAN_PLUGIN_ID));
    assert!(matches!(
        app.settings_status(),
        Some(SettingsStatus::Success(msg)) if msg.contains("Reset all Browser Shell and plugin keyboard shortcuts")
    ));

    // Dismiss status notification
    app.settings_mut().dismiss_status();
    assert!(app.settings_status().is_none());

    // 8. Custom keybindings for images only (SharedKeybind toggle_media_only) and gallery mode (ChanPlugin) in thread view
    let _ = app.apply_settings(|ctrl, router| {
        ctrl.set_stream_keybind("toggle_media_only", "Ctrl+i, y");
        ctrl.set_plugin_keybind(CHAN_PLUGIN_ID, "toggle_gallery", "Ctrl+g, g", router);
        SettingsOutcome::none()
    });

    // Pressing 'y' toggles images only mode
    assert_eq!(app.tab(t1).view_mode(), ThreadViewMode::All);
    let _ = app.press_iced_key(&Key::Character("y".into()), &Code::KeyY, &Modifiers::empty(), false);
    assert_eq!(app.tab(t1).view_mode(), ThreadViewMode::ImagesOnly);

    // Pressing 'Ctrl+g' toggles gallery mode
    let _ = app.press_iced_key(&Key::Character("g".into()), &Code::KeyG, &Modifiers::CTRL, false);
    assert_eq!(app.tab(t1).view_mode(), ThreadViewMode::Gallery);

    // Old default 'i' must NOT toggle images only when rebound
    let _ = app.press_iced_key(&Key::Character("i".into()), &Code::KeyI, &Modifiers::empty(), false);
    assert_eq!(app.tab(t1).view_mode(), ThreadViewMode::Gallery);
}

#[test]
fn test_refactored_toolbar_builder() {
    use scry_iced::{
        Toolbar, toolbar_button, toolbar_button_style, toolbar_disabled_button_style,
        toolbar_refresh_button, toolbar_toggle_button, toolbar_toggle_button_style,
    };
    use scry_iced::theme::{DARK_PALETTE, LIGHT_PALETTE};

    #[derive(Debug, Clone)]
    #[allow(dead_code)]
    enum TestMsg {
        Filter(String),
        Refresh,
        Toggle,
        Action,
    }

    // 1. Verify Toolbar builder with standard buttons and toggle buttons
    let toolbar: iced::Element<TestMsg> = Toolbar::new(&DARK_PALETTE)
        .title("Test Board")
        .push_pill("Page 1")
        .push_pill("10 posts")
        .push_button("Action", TestMsg::Action)
        .push_toggle_button("View Mode", true, TestMsg::Toggle)
        .push_right_button("Right Action", TestMsg::Action)
        .search("Search...", "", TestMsg::Filter)
        .refresh(false, TestMsg::Refresh)
        .view();

    let _ = toolbar;

    // 2. Test refresh button states (refreshing vs idle)
    let btn_idle: iced::Element<TestMsg> =
        toolbar_refresh_button(false, &DARK_PALETTE, TestMsg::Refresh);
    let btn_refreshing: iced::Element<TestMsg> =
        toolbar_refresh_button(true, &DARK_PALETTE, TestMsg::Refresh);
    let _ = btn_idle;
    let _ = btn_refreshing;

    // 3. Test standalone helper constructors
    let btn_regular: iced::Element<TestMsg> =
        toolbar_button("Click", &DARK_PALETTE, TestMsg::Action);
    let btn_active: iced::Element<TestMsg> =
        toolbar_toggle_button("Active", true, &DARK_PALETTE, TestMsg::Toggle);
    let btn_inactive: iced::Element<TestMsg> =
        toolbar_toggle_button("Inactive", false, &DARK_PALETTE, TestMsg::Toggle);
    let _ = btn_regular;
    let _ = btn_active;
    let _ = btn_inactive;

    // 4. Test button styling assertions
    for palette in [&DARK_PALETTE, &LIGHT_PALETTE] {
        // Normal button style
        let style_normal = toolbar_button_style(palette, iced::widget::button::Status::Active);
        assert_eq!(style_normal.background, Some(palette.bg_card.into()));
        assert_eq!(style_normal.text_color, palette.text_primary);
        assert_eq!(style_normal.border.color, palette.border_color);

        let style_hovered = toolbar_button_style(palette, iced::widget::button::Status::Hovered);
        assert_eq!(style_hovered.background, Some(palette.bg_card_hover.into()));
        assert_eq!(style_hovered.border.color, palette.accent);

        // Toggle button style (active)
        let toggle_active =
            toolbar_toggle_button_style(palette, true, iced::widget::button::Status::Active);
        assert_eq!(toggle_active.background, Some(palette.accent.into()));
        assert_eq!(toggle_active.text_color, palette.text_primary);
        assert_eq!(toggle_active.border.color, palette.accent);

        let toggle_active_hover =
            toolbar_toggle_button_style(palette, true, iced::widget::button::Status::Hovered);
        assert_eq!(
            toggle_active_hover.background,
            Some(palette.accent_hover.into())
        );
        assert_eq!(toggle_active_hover.border.color, palette.accent_hover);

        // Toggle button style (inactive)
        let toggle_inactive =
            toolbar_toggle_button_style(palette, false, iced::widget::button::Status::Active);
        assert_eq!(toggle_inactive.background, Some(palette.bg_card.into()));
        assert_eq!(toggle_inactive.text_color, palette.text_secondary);
        assert_eq!(toggle_inactive.border.color, palette.border_color);

        let toggle_inactive_hover =
            toolbar_toggle_button_style(palette, false, iced::widget::button::Status::Hovered);
        assert_eq!(
            toggle_inactive_hover.background,
            Some(palette.bg_card_hover.into())
        );
        assert_eq!(toggle_inactive_hover.border.color, palette.accent);

        // Disabled button style
        let disabled_style = toolbar_disabled_button_style(palette);
        assert_eq!(disabled_style.background, Some(palette.bg_input.into()));
        assert_eq!(disabled_style.text_color, palette.text_muted);
        assert_eq!(disabled_style.border.color, palette.border_subtle);
    }
}

#[test]
fn test_theme_resolution_and_custom_palette() {
    use scry_core::{CustomColors, ShellSettings};
    use scry_iced::resolve_palette;
    use scry_iced::theme::{
        CustomColorsExt, DARK_PALETTE, LIGHT_PALETTE, color_to_hex, hex_to_color,
    };

    // 1. Default ShellSettings resolves to DARK_PALETTE
    let mut settings = ShellSettings::default();
    assert_eq!(settings.theme, "dark");
    assert_eq!(
        resolve_palette(&settings.theme, settings.custom_colors.as_ref()),
        DARK_PALETTE
    );

    // 2. Setting theme to "light" resolves to LIGHT_PALETTE
    settings.theme = "light".to_string();
    assert_eq!(
        resolve_palette(&settings.theme, settings.custom_colors.as_ref()),
        LIGHT_PALETTE
    );

    // 3. Hex parsing helpers
    let red_color = hex_to_color("#ff0000").expect("Valid hex");
    assert_eq!(color_to_hex(red_color), "#ff0000");

    // 4. Custom colors resolution
    settings.theme = "custom".to_string();
    let mut custom = CustomColors::from_palette(&DARK_PALETTE);
    custom.bg_base = "#123456".to_string();
    custom.accent = "#abcdef".to_string();
    settings.custom_colors = Some(custom);

    let resolved = resolve_palette(&settings.theme, settings.custom_colors.as_ref());
    assert_eq!(color_to_hex(resolved.bg_base), "#123456");
    assert_eq!(color_to_hex(resolved.accent), "#abcdef");
    assert_eq!(resolved.text_primary, DARK_PALETTE.text_primary);
}

#[test]
fn test_app_theme_switching_lifecycle() {
    use scry_iced::theme::{DARK_PALETTE, LIGHT_PALETTE, color_to_hex};

    let mut app = create_test_app();
    assert_eq!(app.global_palette(), DARK_PALETTE);
    assert_eq!(app.content_palette_for_plugin(Some(CHAN_PLUGIN_ID)), DARK_PALETTE);
    assert_eq!(app.chan().effective_palette(), DARK_PALETTE);

    // Switch global theme to Light via BrowserShell settings
    let _ = app.apply_settings(|ctrl, _| ctrl.set_global_theme("light"));
    assert_eq!(app.shell_settings().theme, "light");
    assert_eq!(app.global_palette(), LIGHT_PALETTE);
    assert_eq!(app.content_palette_for_plugin(Some(CHAN_PLUGIN_ID)), LIGHT_PALETTE);
    assert_eq!(app.chan().effective_palette(), LIGHT_PALETTE);

    // Switch global theme to Custom
    let _ = app.apply_settings(|ctrl, _| ctrl.set_global_theme("custom"));
    assert_eq!(app.shell_settings().theme, "custom");
    assert!(app.shell_settings().custom_colors.is_some());

    // Modify a custom color field
    let _ = app.apply_settings(|ctrl, _| ctrl.set_custom_color("bg_base", "#990000"));
    assert_eq!(
        app.shell_settings().custom_colors.as_ref().unwrap().bg_base,
        "#990000"
    );
    assert_eq!(color_to_hex(app.global_palette().bg_base), "#990000");
    assert_eq!(
        color_to_hex(app.chan().effective_palette().bg_base),
        "#990000"
    );

    // Verify per-plugin theme override for ChanPlugin
    let _ = app.apply_settings(|ctrl, _| {
        ctrl.set_plugin_theme_override(CHAN_PLUGIN_ID, Some("light".to_string()))
    });
    assert_eq!(
        app.content_palette_for_plugin(Some(CHAN_PLUGIN_ID)),
        LIGHT_PALETTE
    );
    assert_eq!(app.chan().effective_palette(), LIGHT_PALETTE);
    let _ = app.apply_settings(|ctrl, _| ctrl.set_plugin_theme_override(CHAN_PLUGIN_ID, None));

    // Both main window and SettingsWindow render cleanly with custom theme
    let _ = app.view();
    let _ = app.view_settings_window();

    // Restore dark theme
    let _ = app.apply_settings(|ctrl, _| ctrl.set_global_theme("dark"));
    assert_eq!(app.shell_settings().theme, "dark");
    assert_eq!(app.global_palette(), DARK_PALETTE);
}

#[test]
fn test_4chan_x_post_filters_integration() {
    let mut app = create_test_app();

    // 1. Add a 4chan X filter for comments on /g/
    let _ = app.send(Message::Settings(SettingsMessage::UpdatePostFilter {
        category: "comment".to_string(),
        filter_text: "/bitcoin|crypto/i; boards:g;".to_string(),
    }));

    assert_eq!(app.chan().compiled_filters.len(), 1);

    let post_crypto = scry_plugin_chan::model::api::post::Post {
        no: 101,
        resto: 100,
        com: Some("Check out this new crypto token!".to_string()),
        ..Default::default()
    };

    let post_normal = scry_plugin_chan::model::api::post::Post {
        no: 102,
        resto: 100,
        com: Some("Normal discussion post".to_string()),
        ..Default::default()
    };

    // On /g/, crypto post should be hidden
    assert!(!scry_plugin_chan::gui::app::is_post_visible(
        &post_crypto,
        "g",
        ThreadViewMode::All,
        "",
        &app.chan().compiled_filters,
    ));

    // Normal post is visible
    assert!(scry_plugin_chan::gui::app::is_post_visible(
        &post_normal,
        "g",
        ThreadViewMode::All,
        "",
        &app.chan().compiled_filters,
    ));

    // On /biz/, crypto post is visible (because boards:g was specified)
    assert!(scry_plugin_chan::gui::app::is_post_visible(
        &post_crypto,
        "biz",
        ThreadViewMode::All,
        "",
        &app.chan().compiled_filters,
    ));

    // 2. Add an op:only filter
    let _ = app.send(Message::Settings(SettingsMessage::UpdatePostFilter {
        category: "subject".to_string(),
        filter_text: "/general/i; op:only;".to_string(),
    }));

    let op_general = scry_plugin_chan::model::api::post::Post {
        no: 200,
        resto: 0,
        sub: Some("/v/ general".to_string()),
        ..Default::default()
    };

    let reply_general = scry_plugin_chan::model::api::post::Post {
        no: 201,
        resto: 200,
        sub: Some("/v/ general".to_string()),
        ..Default::default()
    };

    // OP matching /general/ is hidden
    assert!(!scry_plugin_chan::gui::app::is_post_visible(
        &op_general,
        "v",
        ThreadViewMode::All,
        "",
        &app.chan().compiled_filters,
    ));

    // Reply matching /general/ is NOT hidden (op:only was specified)
    assert!(scry_plugin_chan::gui::app::is_post_visible(
        &reply_general,
        "v",
        ThreadViewMode::All,
        "",
        &app.chan().compiled_filters,
    ));

    // 3. String matching for Unique ID
    let _ = app.send(Message::Settings(SettingsMessage::UpdatePostFilter {
        category: "id".to_string(),
        filter_text: "TrollId123; boards:pol;".to_string(),
    }));

    let post_troll = scry_plugin_chan::model::api::post::Post {
        no: 300,
        resto: 0,
        id: Some("TrollId123".to_string()),
        ..Default::default()
    };

    assert!(!scry_plugin_chan::gui::app::is_post_visible(
        &post_troll,
        "pol",
        ThreadViewMode::All,
        "",
        &app.chan().compiled_filters,
    ));

    // Verify standalone SettingsWindow renders cleanly on the Filters section
    let _ = app.open_settings(Some("chan:filters"));
    let _ = app.view();
    let _ = app.view_settings_window();
}

#[test]
fn test_settings_filter_tab_and_category_dropdown_navigation() {
    let mut app = create_test_app();
    let _ = app.open_settings(Some("chan:filters"));
    assert!(app.is_settings_window_open());
    assert_eq!(app.settings_window_section(), "chan:filters");

    // 1. Select a category from the dropdown (e.g. "subject")
    let _ = app.send(Message::Settings(SettingsMessage::FilterCategorySelected(
        "subject".to_string(),
    )));
    assert_eq!(app.chan().settings_state.active_filter_category, "subject");

    // 2. Enter multiple lines of filter rules (processed line-by-line)
    let multiline_rules = r#"
# General game threads filter
/general/i; boards:v,vg; op:only;
# Discussion threads
/hiring/i; boards:g;
"#;
    let _ = app.send(Message::Settings(SettingsMessage::UpdatePostFilter {
        category: "subject".to_string(),
        filter_text: multiline_rules.to_string(),
    }));

    // Both rules should be compiled line-by-line (comments ignored)
    assert_eq!(app.chan().compiled_filters.len(), 2);

    let op_v = scry_plugin_chan::model::api::post::Post {
        no: 100,
        resto: 0,
        sub: Some("Indie Games General".to_string()),
        ..Default::default()
    };
    assert!(!scry_plugin_chan::gui::app::is_post_visible(
        &op_v,
        "v",
        ThreadViewMode::All,
        "",
        &app.chan().compiled_filters,
    ));

    // 3. Verify SettingsWindow and inline `scry://settings` render without panic across all sections
    for section in [
        "appearance",
        "media",
        "screenshots",
        "keybindings",
        "privacy",
        "backup",
        "chan:general",
        "chan:auth",
        "chan:storage",
        "chan:filters",
    ] {
        app.settings_mut().select_window_section(section);
        assert_eq!(app.settings_window_section(), section);
        let _ = app.view_settings_window();
        let _ = app.open_settings_tab(Some(section));
        let _ = app.view();
    }

    // 4. Clear filter category and verify active rules are removed and status surfaces in footer
    let _ = app.send(Message::Settings(SettingsMessage::ClearFilterCategory(
        "subject".to_string(),
    )));
    assert_eq!(app.chan().compiled_filters.len(), 0);
    assert!(matches!(
        app.settings_status(),
        Some(SettingsStatus::Success(msg)) if msg.contains("Cleared 'subject' filter rules")
    ));

    // 5. Verify Keybindings search filter and single-action reset via BrowserShell
    app.settings_mut().select_window_section("keybindings");
    app.settings_mut().set_keybind_filter_query("screenshot");
    assert_eq!(app.settings().keybind_filter_query(), "screenshot");
    let _ = app.view_settings_window();

    let _ = app.apply_settings(|ctrl, router| {
        ctrl.set_plugin_keybind(CHAN_PLUGIN_ID, "screenshot_thread", "Alt+Shift+s", router);
        SettingsOutcome::none()
    });
    assert!(
        app.shell_settings()
            .plugin_keybinds
            .get(CHAN_PLUGIN_ID)
            .and_then(|m| m.get("screenshot_thread"))
            .is_some()
    );
    let _ = app.apply_settings(|ctrl, router| {
        ctrl.reset_plugin_keybind(CHAN_PLUGIN_ID, "screenshot_thread", router);
        SettingsOutcome::none()
    });
    assert!(
        app.shell_settings()
            .plugin_keybinds
            .get(CHAN_PLUGIN_ID)
            .and_then(|m| m.get("screenshot_thread"))
            .is_none()
    );

    // 6. Verify Posting Defaults auto-save immediately on input change
    let _ = app.send(Message::Settings(SettingsMessage::DefaultNameChanged(
        "TripUser#pass".to_string(),
    )));
    assert_eq!(app.chan().settings.default_post_name, "TripUser#pass");
    let _ = app.send(Message::Settings(SettingsMessage::DeletionPasswordChanged(
        "secret123".to_string(),
    )));
    assert_eq!(app.chan().settings.deletion_password, "secret123");
}

#[test]
fn test_jk_navigation_skips_posts_filtered_by_user_settings() {
    let mut app = create_test_app();

    // 1. Thread tab on /g/
    let t1 = app.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread(
            "g".to_string(),
            100,
            "".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(t1);

    // 5 posts:
    // 0: OP ("Linux thread")
    // 1: Reply ("crypto spam") -> FILTERED
    // 2: Reply ("regular comment")
    // 3: Reply ("bitcoin scam") -> FILTERED
    // 4: Reply ("useful linux tip")
    let posts = vec![
        scry_plugin_chan::model::api::post::Post {
            no: 100,
            resto: 0,
            sub: Some("Linux thread".to_string()),
            com: Some("Welcome".to_string()),
            name: "Anon".to_string(),
            ..Default::default()
        },
        scry_plugin_chan::model::api::post::Post {
            no: 101,
            resto: 100,
            com: Some("crypto spam here".to_string()),
            name: "Anon".to_string(),
            ..Default::default()
        },
        scry_plugin_chan::model::api::post::Post {
            no: 102,
            resto: 100,
            com: Some("regular comment".to_string()),
            name: "Anon".to_string(),
            ..Default::default()
        },
        scry_plugin_chan::model::api::post::Post {
            no: 103,
            resto: 100,
            com: Some("buy bitcoin scam".to_string()),
            name: "Anon".to_string(),
            ..Default::default()
        },
        scry_plugin_chan::model::api::post::Post {
            no: 104,
            resto: 100,
            com: Some("useful linux tip".to_string()),
            name: "Anon".to_string(),
            ..Default::default()
        },
    ];

    let _ = app.send_thread_loaded(t1, Ok(scry_plugin_chan::model::api::Thread::new(posts)));

    // 2. Add 4chan X filter for crypto / bitcoin
    let _ = app.send(Message::Settings(SettingsMessage::UpdatePostFilter {
        category: "comment".to_string(),
        filter_text: "/crypto|bitcoin/i; boards:g;".to_string(),
    }));

    // Initial focused post is 0
    assert_eq!(app.tab(t1).focused_idx(), 0);

    // 3. Press 'j' (NavigateNext): skips post 1 and lands directly on post 2!
    let _ = app.cmd(ChanCommand::NavigateNext);
    assert_eq!(
        app.tab(t1).focused_idx(),
        2,
        "Pressing 'j' must skip filtered post 1 and select post 2"
    );

    // 4. Press 'j' (NavigateNext): skips post 3 and lands directly on post 4!
    let _ = app.cmd(ChanCommand::NavigateNext);
    assert_eq!(
        app.tab(t1).focused_idx(),
        4,
        "Pressing 'j' must skip filtered post 3 and select post 4"
    );

    // 5. Press 'k' (NavigatePrev): skips post 3 and lands back on post 2!
    let _ = app.cmd(ChanCommand::NavigatePrev);
    assert_eq!(
        app.tab(t1).focused_idx(),
        2,
        "Pressing 'k' must skip filtered post 3 and select post 2"
    );

    // 6. Press 'k' (NavigatePrev): skips post 1 and lands back on post 0!
    let _ = app.cmd(ChanCommand::NavigatePrev);
    assert_eq!(
        app.tab(t1).focused_idx(),
        0,
        "Pressing 'k' must skip filtered post 1 and select post 0"
    );
}

#[test]
fn test_refresh_board_with_first_post_filtered_selects_first_visible_thread() {
    let mut app = create_test_app();

    let board_tab = app.add_tab(
        None,
        "/g/ - Board Index".to_string(),
        TabKind::View(ChanRoute::Board {
            board_code: "g".to_string(),
            page: 1,
            site: "4chan".to_string(),
        }),
    );
    let _ = app.select_tab(board_tab);

    let index_data = scry_plugin_chan::model::api::index::IndexPage {
        threads: vec![
            scry_plugin_chan::model::api::index::PageThread {
                posts: vec![scry_plugin_chan::model::api::post::Post {
                    no: 105076684,
                    resto: 0,
                    sub: Some("OP 1".to_string()),
                    com: Some("First post on board".to_string()),
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            scry_plugin_chan::model::api::index::PageThread {
                posts: vec![scry_plugin_chan::model::api::post::Post {
                    no: 105076685,
                    resto: 0,
                    sub: Some("OP 2".to_string()),
                    com: Some("Second post on board".to_string()),
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            scry_plugin_chan::model::api::index::PageThread {
                posts: vec![scry_plugin_chan::model::api::post::Post {
                    no: 105076686,
                    resto: 0,
                    sub: Some("OP 3".to_string()),
                    com: Some("Third post on board".to_string()),
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
    };

    // 1. Filter the first post by post number (/105076684/)
    let _ = app.send(Message::Settings(SettingsMessage::UpdatePostFilter {
        category: "postid".to_string(),
        filter_text: "/105076684/; boards:g;".to_string(),
    }));

    // 2. Load board index with the filtered thread 0
    let _ = app.send_board_loaded(board_tab, Ok(index_data.clone()));

    // Thread 0 is filtered out, so the first visible thread (index 1) must be selected!
    assert_eq!(
        app.tab(board_tab).focused_idx(),
        1,
        "Filtered thread 0 must not be selected; index 1 must be selected"
    );

    // 3. Refreshing the board index view must preserve or select the first visible thread (index 1)
    let _ = app.send(Message::Board(BoardMessage::Refresh));
    let _ = app.send_board_loaded(board_tab, Ok(index_data));

    assert_eq!(
        app.tab(board_tab).focused_idx(),
        1,
        "Refreshing board index page must not select filtered thread 0; index 1 must be selected"
    );

    // 4. Pressing OpenSelected must open thread 1 (#105076685), NOT the filtered thread 0
    let _ = app.cmd(ChanCommand::OpenSelected);
    if let Some(ChanRoute::Thread { thread_no, .. }) = app.active_chan_route() {
        assert_eq!(
            thread_no, 105076685,
            "OpenSelected must open the first visible thread"
        );
    } else {
        panic!("Expected active tab to be the opened thread");
    }
}

#[test]
fn test_regex_filtering_across_views() {
    use scry_plugin_chan::gui::app::state::{
        is_catalog_thread_visible, is_post_visible, is_thread_visible, matches_filter,
    };
    use scry_plugin_chan::model::api::catalog::CatalogThread;
    use scry_plugin_chan::model::api::index::PageThread;
    use scry_plugin_chan::model::api::post::Post;

    // 1. matches_filter unit validation:
    // Regex alternation
    assert!(matches_filter(
        "rust|python",
        &["I love Rust programming", "other"]
    ));
    assert!(matches_filter(
        "rust|python",
        &["I love Python programming", "other"]
    ));
    assert!(!matches_filter(
        "rust|python",
        &["I love JavaScript", "other"]
    ));

    // Regex case-insensitivity
    assert!(matches_filter("^rUsT", &["rust is fast"]));

    // Regex digits pattern
    assert!(matches_filter(r"#\d{3,5}", &["Post #1234 in thread"]));
    assert!(!matches_filter(r"#\d{5}", &["Post #1234 in thread"]));

    // Graceful fallback on invalid regex (e.g. unclosed bracket)
    assert!(matches_filter(
        "[incomplete",
        &["This has [incomplete bracket"]
    ));
    assert!(!matches_filter("[incomplete", &["This does not match"]));

    // 2. Thread / Container Post Visibility:
    let post = Post {
        no: 5001,
        com: Some("Discussing kernel memory safety in Rust".to_string()),
        sub: Some("Linux 6.12 Announcement".to_string()),
        name: "Linus".to_string(),
        ..Default::default()
    };

    assert!(is_post_visible(
        &post,
        "g",
        ThreadViewMode::All,
        r"kernel\s+memory",
        &[]
    ));
    assert!(is_post_visible(
        &post,
        "g",
        ThreadViewMode::All,
        r"\b6\.\d+\b",
        &[]
    ));
    assert!(is_post_visible(
        &post,
        "g",
        ThreadViewMode::All,
        r"linus|greg",
        &[]
    ));
    assert!(!is_post_visible(
        &post,
        "g",
        ThreadViewMode::All,
        r"windows|bsd",
        &[]
    ));

    // 3. Board Index Thread Visibility:
    let page_thread = PageThread {
        posts: vec![post.clone()],
        ..Default::default()
    };
    assert!(is_thread_visible(&page_thread, "g", r"linux|unix", &[]));
    assert!(!is_thread_visible(&page_thread, "g", r"solaris|aix", &[]));

    // 4. Catalog Thread Visibility:
    let cat_thread = CatalogThread {
        no: 5001,
        sub: Some("Linux 6.12 Announcement".to_string()),
        com: Some("Discussing kernel memory safety in Rust".to_string()),
        name: "Linus".to_string(),
        ..Default::default()
    };
    assert!(is_catalog_thread_visible(
        &cat_thread,
        "g",
        r"memory.*rust",
        &[]
    ));
    assert!(!is_catalog_thread_visible(
        &cat_thread,
        "g",
        r"cpp.*legacy",
        &[]
    ));

    // 5. Archive Record Visibility:
    let record = scry_plugin_chan::model::db::ArchivedThreadRecord {
        board: "g".to_string(),
        thread_no: 5001,
        op_time: 1700000000,
        last_modified: 1700000000,
        subject: Some("Linux 6.12 Announcement".to_string()),
        comment: Some("Discussing kernel memory safety in Rust".to_string()),
        author: Some("Linus".to_string()),
        tripcode: None,
        replies_count: 50,
        images_count: 10,
        is_closed: false,
        is_sticky: false,
        is_dead: false,
        op_media_tim: None,
        op_media_filename: None,
        op_media_ext: None,
        op_media_w: None,
        op_media_h: None,
        op_media_size: None,
        op_media_md5: None,
        folder_path: "/tmp/fake".to_string(),
        has_thumbnail: true,
        has_original_media: true,
        is_fully_archived: true,
        scanned_at: 1700000000,
        ..Default::default()
    };
    let no_str = record.thread_no.to_string();
    assert!(matches_filter(
        r"linux|unix",
        &[
            &record.board,
            &no_str,
            record.subject.as_deref().unwrap_or_default(),
            record.comment.as_deref().unwrap_or_default(),
            record.author.as_deref().unwrap_or_default(),
        ]
    ));
    assert!(!matches_filter(
        r"solaris|aix",
        &[
            &record.board,
            &no_str,
            record.subject.as_deref().unwrap_or_default(),
            record.comment.as_deref().unwrap_or_default(),
            record.author.as_deref().unwrap_or_default(),
        ]
    ));
}

#[test]
fn test_text_input_fields_theme_styling() {
    use iced::Background;
    use iced::widget::text_input::Status;
    use scry_iced::theme::{DARK_PALETTE, LIGHT_PALETTE, text_input_style};

    // 1. Dark theme checks
    let dark_style = text_input_style(&DARK_PALETTE, Status::Active);
    assert_eq!(dark_style.background, Background::Color(DARK_PALETTE.bg_input));
    assert_eq!(dark_style.placeholder, DARK_PALETTE.text_muted);
    assert_eq!(dark_style.value, DARK_PALETTE.text_primary);
    assert_eq!(dark_style.border.color, DARK_PALETTE.border_subtle);

    let dark_focused = text_input_style(&DARK_PALETTE, Status::Focused { is_hovered: false });
    assert_eq!(dark_focused.border.color, DARK_PALETTE.accent);

    let dark_hovered = text_input_style(&DARK_PALETTE, Status::Hovered);
    assert_eq!(dark_hovered.border.color, DARK_PALETTE.border_color);

    // 2. Light theme checks
    let light_style = text_input_style(&LIGHT_PALETTE, Status::Active);
    assert_eq!(light_style.background, Background::Color(LIGHT_PALETTE.bg_input));
    assert_eq!(light_style.placeholder, LIGHT_PALETTE.text_muted);
    assert_eq!(light_style.value, LIGHT_PALETTE.text_primary);
    assert_eq!(light_style.border.color, LIGHT_PALETTE.border_subtle);

    let light_focused = text_input_style(&LIGHT_PALETTE, Status::Focused { is_hovered: false });
    assert_eq!(light_focused.border.color, LIGHT_PALETTE.accent);

    // 3. Render app views with inputs in both themes
    let mut app = create_test_app();
    let _ = app.view();

    // Open SettingsWindow on Storage section
    let _ = app.open_settings(Some("chan:storage"));
    let _ = app.view_settings_window();

    // Switch theme to Light and verify inputs render cleanly
    let _ = app.apply_settings(|ctrl, _| ctrl.set_global_theme("light"));
    assert_eq!(app.shell_settings().theme, "light");
    let _ = app.view();
    let _ = app.view_settings_window();

    // Restore dark theme
    let _ = app.apply_settings(|ctrl, _| ctrl.set_global_theme("dark"));
    assert_eq!(app.shell_settings().theme, "dark");
}

#[test]
fn test_auto_archiving_and_loading_local_files() {
    use scry_plugin_chan::model::archive_store::ArchiveStore;

    let mut app = create_test_app();
    let temp_dir = app.chan().settings.storage_directory.clone();
    let store = ArchiveStore::new(&temp_dir);

    // 1. Manually write an archived thread file
    let sample_thread_json = r#"{"posts":[{"no":888999,"time":1600000000,"name":"Anonymous","sub":"Local Archived Subject","com":"This is a saved thread."}]}"#;
    store.save_thread_json("g", 888999, sample_thread_json);

    // Verify it is on disk
    let loaded_content = store
        .load_thread_json("g", 888999)
        .expect("Should load archived thread");
    assert!(loaded_content.contains("Local Archived Subject"));

    // 2. Open thread in App: because network will fail for dummy 888999, it automatically falls back to local archive
    // and auto-populates the tab title from the OP just like Catalog / Board Index!
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("g/888999".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    let active = app.tree().get_active_tab().unwrap();
    assert_eq!(active.title, "/g/ - Local Archived Subject");

    // 3. Verify list_archived_threads sees the thread
    let archived = store.list_archived_threads();
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].thread_no, 888999);
    assert_eq!(archived[0].board, "g");
    assert_eq!(archived[0].title, "Local Archived Subject");
}

#[test]
fn test_active_target_archive_dir_resolution() {
    let mut app = create_test_app();
    let base_storage = app.chan().settings.storage_directory.clone();

    // 1. Thread tab active: resolves to canonical {storage_dir}/{board}/{YYYY-MM}/{thread_no} folder
    let thread_tab_id = app.add_tab(
        None,
        "/g/ - #110111460".to_string(),
        TabKind::thread(
            "g".to_string(),
            110111460,
            "".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(thread_tab_id);

    let thread_dir = {
        let (chan, tabs) = app.chan_with_tabs();
        chan.active_target_archive_dir(tabs, app.chan_topology())
    };
    assert_eq!(
        thread_dir,
        base_storage
            .join("4chan")
            .join("g")
            .join("2024-10")
            .join("110111460")
    );

    // 2. Thread tab with slash-padded board code: /vt/
    let vt_thread_tab_id = app.add_tab(
        None,
        "/vt/ - #55555".to_string(),
        TabKind::thread(
            "/vt/".to_string(),
            55555,
            "".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(vt_thread_tab_id);
    let vt_dir = {
        let (chan, tabs) = app.chan_with_tabs();
        chan.active_target_archive_dir(tabs, app.chan_topology())
    };
    assert_eq!(
        vt_dir,
        base_storage
            .join("4chan")
            .join("vt")
            .join("2024-10")
            .join("55555")
    );

    // 3. Board tab active: resolves to board archive folder
    let board_tab_id = app.add_tab(
        None,
        "/v/ - Board".to_string(),
        TabKind::board("v".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(board_tab_id);
    let board_dir = {
        let (chan, tabs) = app.chan_with_tabs();
        chan.active_target_archive_dir(tabs, app.chan_topology())
    };
    assert_eq!(board_dir, base_storage.join("4chan").join("v"));

    // 4. Blank tab or root tab: falls back to base storage directory
    let blank_tab_id = app.add_tab(None, "New Tab".to_string(), TabKind::Blank);
    let _ = app.select_tab(blank_tab_id);
    let fallback_dir = {
        let (chan, tabs) = app.chan_with_tabs();
        chan.active_target_archive_dir(tabs, app.chan_topology())
    };
    assert_eq!(fallback_dir, base_storage);
}

#[test]
fn test_archive_view_rendering_and_filtering() {
    use scry_plugin_chan::gui::components::archive_view::ArchiveMessage;

    let mut app = create_test_app();
    let tab_id = app.add_tab(
        None,
        "Local Archive".to_string(),
        TabKind::View(ChanRoute::Archive {
            board_code: None,
            site: None,
        }),
    );
    let _ = app.select_tab(tab_id);

    let records = vec![
        scry_plugin_chan::model::db::ArchivedThreadRecord {
            board: "g".to_string(),
            thread_no: 1111,
            op_time: 1700000000,
            last_modified: 1700001000,
            subject: Some("Daily Programming".to_string()),
            comment: Some(
                "Welcome to the thread\nLine 2 of comment\n>greentext line".to_string(),
            ),
            author: Some("Anon".to_string()),
            tripcode: None,
            replies_count: 10,
            images_count: 2,
            is_closed: false,
            is_sticky: true,
            is_dead: false,
            op_media_tim: Some(1700000000100),
            op_media_filename: Some("prog".to_string()),
            op_media_ext: Some(".jpg".to_string()),
            op_media_w: Some(800),
            op_media_h: Some(600),
            op_media_size: Some(123456),
            op_media_md5: None,
            folder_path: "g/2023-11/1111".to_string(),
            has_thumbnail: true,
            has_original_media: true,
            is_fully_archived: true,
            scanned_at: 1700002000,
            ..Default::default()
        },
        scry_plugin_chan::model::db::ArchivedThreadRecord {
            board: "v".to_string(),
            thread_no: 2222,
            op_time: 1700005000,
            last_modified: 1700006000,
            subject: Some("Retro Games".to_string()),
            comment: Some("What classic game are you playing?".to_string()),
            author: Some("Player".to_string()),
            tripcode: Some("!abc".to_string()),
            replies_count: 25,
            images_count: 8,
            is_closed: true,
            is_sticky: false,
            is_dead: true,
            op_media_tim: None,
            op_media_filename: None,
            op_media_ext: None,
            op_media_w: None,
            op_media_h: None,
            op_media_size: None,
            op_media_md5: None,
            folder_path: "v/2023-11/2222".to_string(),
            has_thumbnail: false,
            has_original_media: false,
            is_fully_archived: false,
            scanned_at: 1700007000,
            ..Default::default()
        },
    ];

    let _ = app.send(Message::ArchiveThreadsLoaded {
        tab_id,
        result: Ok((records, vec!["g".to_string(), "v".to_string()])),
    });

    // Verify view renders with loaded threads
    let _view = app.view();
    drop(_view);

    // Verify filter changed
    let _ = app.send(Message::Archive(ArchiveMessage::FilterChanged(
        "Retro".to_string(),
    )));
    assert_eq!(app.tab(tab_id).search_filter(), "Retro");

    // Verify toggle expand media
    let _ = app.send(Message::Archive(ArchiveMessage::ToggleExpandMedia(1111)));
    assert!(app.tab(tab_id).is_media_path_expanded(&[1111]));

    let _ = app.send(Message::Archive(ArchiveMessage::ToggleExpandMedia(1111)));
    assert!(!app.tab(tab_id).is_media_path_expanded(&[1111]));

    // Verify ToggleFullMediaOnly filters to only fully archived threads
    let _ = app.send(Message::Archive(ArchiveMessage::ToggleFullMediaOnly));
    assert!(app.tab(tab_id).archive_full_media_only());

    let _view_full = app.view();
    drop(_view_full);

    let _ = app.send(Message::Archive(ArchiveMessage::ToggleFullMediaOnly));
    assert!(!app.tab(tab_id).archive_full_media_only());
}

#[test]
fn test_archive_view_in_page_search_and_keyboard_expansion() {
    let mut app = create_test_app();
    let tab_id = app.add_tab(
        None,
        "Local Archive".to_string(),
        TabKind::View(ChanRoute::Archive {
            board_code: None,
            site: None,
        }),
    );
    let _ = app.select_tab(tab_id);

    let records = vec![
        scry_plugin_chan::model::db::ArchivedThreadRecord {
            board: "g".to_string(),
            thread_no: 3001,
            op_time: 1700000000,
            last_modified: 1700001000,
            subject: Some("Rust GUI frameworks discussion".to_string()),
            comment: Some("Testing in-page search in archive".to_string()),
            author: Some("Anon".to_string()),
            tripcode: None,
            replies_count: 5,
            images_count: 1,
            is_closed: false,
            is_sticky: false,
            is_dead: false,
            op_media_tim: Some(1700000000111),
            op_media_filename: Some("screenshot".to_string()),
            op_media_ext: Some(".png".to_string()),
            op_media_w: Some(1920),
            op_media_h: Some(1080),
            op_media_size: Some(100000),
            op_media_md5: None,
            folder_path: "g/2023-11/3001".to_string(),
            has_thumbnail: true,
            has_original_media: false,
            is_fully_archived: false,
            scanned_at: 1700002000,
            ..Default::default()
        },
        scry_plugin_chan::model::db::ArchivedThreadRecord {
            board: "v".to_string(),
            thread_no: 3002,
            op_time: 1700005000,
            last_modified: 1700006000,
            subject: Some("Video Games".to_string()),
            comment: Some("Other discussion".to_string()),
            author: Some("Anon2".to_string()),
            tripcode: None,
            replies_count: 2,
            images_count: 0,
            is_closed: false,
            is_sticky: false,
            is_dead: false,
            op_media_tim: None,
            op_media_filename: None,
            op_media_ext: None,
            op_media_w: None,
            op_media_h: None,
            op_media_size: None,
            op_media_md5: None,
            folder_path: "v/2023-11/3002".to_string(),
            has_thumbnail: false,
            has_original_media: false,
            is_fully_archived: false,
            scanned_at: 1700007000,
            ..Default::default()
        },
    ];

    let _ = app.send(Message::ArchiveThreadsLoaded {
        tab_id,
        result: Ok((records, vec!["g".to_string(), "v".to_string()])),
    });

    // 1. In-page search via bottom search bar ('/')
    let _ = app.shell_cmd(scry_core::ShellCommand::OpenSearch);
    assert!(app.is_search_open());

    let _ = app.search_bar(SearchBarMessage::QueryChanged("frameworks".to_string()));
    assert_eq!(app.tab(tab_id).in_page_search_query(), "frameworks");

    let matches = app
        .tab(tab_id)
        .matching_visible_post_indices("", &app.chan().compiled_filters);
    assert_eq!(matches, vec![0]);

    // View should render with highlight matches and match tags
    let _view = app.view();
    drop(_view);

    // Navigate to next search match ('n')
    let _ = app.shell_cmd(scry_core::ShellCommand::FindNext);
    assert_eq!(app.tab(tab_id).focused_idx(), 0);

    // 2. Keyboard toggle expand media ('e')
    let _ = app.cmd(ChanCommand::ToggleInlineExpand);
    assert!(app.tab(tab_id).is_media_path_expanded(&[3001]));

    let _ = app.cmd(ChanCommand::ToggleInlineExpand);
    assert!(!app.tab(tab_id).is_media_path_expanded(&[3001]));
}

#[test]
fn test_archive_view_delete_thread_and_files() {
    use scry_plugin_chan::gui::components::archive_view::ArchiveMessage;

    let mut app = create_test_app();
    let temp_dir = app.chan().settings.storage_directory.clone();
    let _ = std::fs::create_dir_all(&temp_dir);

    let thread_dir = temp_dir.join("4chan").join("g").join("2024-05").join("8888");
    std::fs::create_dir_all(&thread_dir).unwrap();
    std::fs::write(
        thread_dir.join("thread.json"),
        r#"{"posts":[{"no":8888,"time":1715000000,"name":"Anon","com":"Test"}]}"#,
    )
    .unwrap();

    // Upsert into db
    let db = scry_plugin_chan::model::db::ArchiveDatabase::open_or_create(&temp_dir).unwrap();
    let record = scry_plugin_chan::model::db::ArchivedThreadRecord {
        board: "g".to_string(),
        thread_no: 8888,
        op_time: 1715000000,
        last_modified: 1715000000,
        subject: Some("To Be Deleted".to_string()),
        comment: Some("Test".to_string()),
        author: Some("Anon".to_string()),
        tripcode: None,
        replies_count: 0,
        images_count: 0,
        is_closed: false,
        is_sticky: false,
        is_dead: false,
        op_media_tim: None,
        op_media_filename: None,
        op_media_ext: None,
        op_media_w: None,
        op_media_h: None,
        op_media_size: None,
        op_media_md5: None,
        folder_path: "4chan/g/2024-05/8888".to_string(),
        has_thumbnail: false,
        has_original_media: false,
        is_fully_archived: false,
        scanned_at: 1715000000,
        ..Default::default()
    };
    db.upsert_thread(&record).unwrap();
    drop(db);

    let tab_id = app.add_tab(
        None,
        "Local Archive".to_string(),
        TabKind::View(ChanRoute::Archive {
            board_code: None,
            site: None,
        }),
    );
    let _ = app.select_tab(tab_id);
    app.tab_mut(tab_id).set_archive_threads(Some(vec![record]));

    assert!(thread_dir.exists());

    // Dispatch DeleteThread
    let _ = app.send(Message::Archive(ArchiveMessage::DeleteThread {
        board_code: "g".to_string(),
        thread_no: 8888,
    }));

    // Verify folder deleted from disk
    assert!(!thread_dir.exists());

    // Verify record deleted from database
    let db2 = scry_plugin_chan::model::db::ArchiveDatabase::open_or_create(&temp_dir).unwrap();
    assert!(db2.get_thread("g", 8888).unwrap().is_none());

    // Verify thread removed from active tab state
    assert!(app.tab(tab_id).archive_threads().unwrap().is_empty());
}

#[test]
fn test_archive_url_shorthand_and_navbar_routing() {
    let mut app = create_test_app();

    // 1. URL bar shorthand "archive"
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("archive".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    assert!(matches!(
        app.active_chan_route(),
        Some(ChanRoute::Archive {
            board_code: None,
            ..
        })
    ));

    // 2. URL bar shorthand "/g/archive"
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("/g/archive".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    assert!(matches!(
        app.active_chan_route(),
        Some(ChanRoute::Archive {
            board_code: Some(ref b),
            ..
        }) if b == "g"
    ));

    // 3. Navbar OpenArchive message
    let _ = app.send(Message::OpenArchive {
        board_code: Some("pol".to_string()),
    });
    assert!(matches!(
        app.active_chan_route(),
        Some(ChanRoute::Archive {
            board_code: Some(ref b),
            ..
        }) if b == "pol"
    ));

    // 4. BoardView OpenArchive
    let _ = app.send(Message::Board(BoardMessage::OpenArchive("v".to_string())));
    let v_arch_1 = app.active_tab_id().unwrap();
    assert!(matches!(
        app.active_chan_route(),
        Some(ChanRoute::Archive {
            board_code: Some(ref b),
            ..
        }) if b == "v"
    ));

    // 5. Duplicate archive view tabs are allowed via OpenArchive and URL bar
    let count_before = app.tree().nodes.len();
    let _ = app.send(Message::Board(BoardMessage::OpenArchive("v".to_string())));
    assert_eq!(app.tree().nodes.len(), count_before + 1);
    let active5 = app.active_tab_id().unwrap();
    assert_ne!(active5, v_arch_1);
    assert!(matches!(
        app.active_chan_route(),
        Some(ChanRoute::Archive {
            board_code: Some(ref b),
            ..
        }) if b == "v"
    ));

    let _ = app.sidebar(SidebarMessage::UrlInputChanged("/g/archive".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    assert_eq!(app.tree().nodes.len(), count_before + 2);
}

#[test]
fn test_user_settings_storage_directory_workflow() {
    // 1. Verify Ctrl+, keybind parses to OpenSettings
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character(",".into()), &Code::Comma, &Modifiers::CTRL),
            false,
        ),
        Some(scry_core::ShellCommand::OpenSettings)
    );

    let mut app = create_test_app();
    assert!(!app.is_settings_window_open());

    // 2. Open standalone SettingsWindow
    let _ = app.open_settings(Some("chan:storage"));
    assert!(app.is_settings_window_open());
    assert_eq!(app.settings_window_section(), "chan:storage");
    assert_eq!(
        app.chan().settings_state.storage_input,
        app.chan().settings.storage_directory.to_string_lossy()
    );

    // 3. Render views confirm main window and standalone SettingsWindow render cleanly
    let _ = app.view();
    let _ = app.view_settings_window();

    // 4. Change storage directory input
    let custom_sandbox = scry_plugin_chan::model::settings::TestSandbox::lazy("custom_storage");
    let custom_dir = custom_sandbox.path().to_path_buf();
    let custom_str = custom_dir.to_string_lossy().to_string();

    let _ = app.send(Message::Settings(SettingsMessage::StorageInputChanged(
        custom_str.clone(),
    )));
    assert_eq!(app.chan().settings_state.storage_input, custom_str);

    // 5. Save storage directory
    let _ = app.send(Message::Settings(SettingsMessage::SaveStorageDirectory));
    assert_eq!(app.chan().settings.storage_directory, custom_dir);
    assert!(matches!(
        app.settings_status(),
        Some(SettingsStatus::Success(msg)) if msg.contains("Saved storage directory")
    ));
    assert!(
        std::fs::metadata(&custom_dir).is_ok(),
        "Directory must be created on disk"
    );

    // 6. Switch to Backup & Profile section and verify rendering
    app.settings_mut().select_window_section("backup");
    assert_eq!(app.settings_window_section(), "backup");
    let _ = app.view_settings_window();

    // 6b. Test custom profile config directory workflow via BrowserShell
    let custom_cfg_sandbox = scry_plugin_chan::model::settings::TestSandbox::new("custom_cfg");
    let custom_cfg_dir = custom_cfg_sandbox.path().to_path_buf();
    let custom_cfg_str = custom_cfg_dir.to_string_lossy().to_string();
    let _ = app.apply_settings(|ctrl, _| {
        ctrl.set_profile_path_draft(ProfilePathKind::ConfigDir, custom_cfg_str);
        ctrl.save_profile_path_draft(ProfilePathKind::ConfigDir)
    });
    assert_eq!(
        app.shell_settings().custom_config_dir,
        Some(custom_cfg_dir.clone())
    );
    assert_eq!(app.profile().config_dir, custom_cfg_dir);
    let _ = app.apply_settings(|ctrl, _| {
        ctrl.relocate_profile_path(ProfilePathKind::ConfigDir, None)
    });
    assert_eq!(app.shell_settings().custom_config_dir, None);
    assert_eq!(app.profile().config_dir, app.profile().default_config_dir);

    // 6c. Test custom profile session file workflow via BrowserShell
    let custom_sess_sandbox = scry_plugin_chan::model::settings::TestSandbox::new("custom_sess");
    let custom_session = custom_sess_sandbox.join("session.json");
    let custom_sess_str = custom_session.to_string_lossy().to_string();
    let _ = app.apply_settings(|ctrl, _| {
        ctrl.set_profile_path_draft(ProfilePathKind::SessionFile, custom_sess_str);
        ctrl.save_profile_path_draft(ProfilePathKind::SessionFile)
    });
    assert_eq!(
        app.shell_settings().custom_session_file,
        Some(custom_session.clone())
    );
    assert_eq!(app.profile().session_file_path(), custom_session);
    let _ = app.apply_settings(|ctrl, _| {
        ctrl.relocate_profile_path(ProfilePathKind::SessionFile, None)
    });
    assert_eq!(app.shell_settings().custom_session_file, None);

    // 6d. Reset storage directory to default
    let default_dir = app.chan().default_storage_directory();
    let _ = app.send(Message::Settings(
        SettingsMessage::ResetStorageDirectoryToDefault,
    ));
    assert_eq!(app.chan().settings.storage_directory, default_dir);
    assert!(matches!(
        app.settings_status(),
        Some(SettingsStatus::Success(msg)) if msg.contains("Reset storage directory to default")
    ));

    // 6e. Test custom screenshots directory & mode workflow
    let custom_shots_sandbox = scry_plugin_chan::model::settings::TestSandbox::lazy("custom_shots");
    let custom_shots_dir = custom_shots_sandbox.path().to_path_buf();
    let custom_shots_str = custom_shots_dir.to_string_lossy().to_string();
    let _ = app.send(Message::Settings(SettingsMessage::ScreenshotsInputChanged(
        custom_shots_str.clone(),
    )));
    assert_eq!(
        app.chan().settings_state.screenshots_input,
        custom_shots_str
    );
    let _ = app.send(Message::Settings(SettingsMessage::SaveScreenshotsDirectory));
    assert_eq!(app.chan().settings.screenshots_directory, custom_shots_dir);
    assert!(matches!(
        app.settings_status(),
        Some(SettingsStatus::Success(msg)) if msg.contains("Saved screenshots directory")
    ));
    assert!(
        std::fs::metadata(&custom_shots_dir).is_ok(),
        "Screenshots directory must be created on disk"
    );
    let _ = app.send(Message::Settings(
        SettingsMessage::ScreenshotStorageModeSelected(
            scry_plugin_chan::model::settings::ScreenshotStorageMode::RelativeToData,
        ),
    ));
    assert_eq!(
        app.chan().settings.screenshot_storage_mode,
        scry_plugin_chan::model::settings::ScreenshotStorageMode::RelativeToData
    );
    let default_shots_dir = app.chan().default_screenshots_directory();
    let _ = app.send(Message::Settings(
        SettingsMessage::ResetScreenshotsDirectoryToDefault,
    ));
    assert_eq!(
        app.chan().settings.screenshots_directory,
        default_shots_dir
    );

    // 7. Toggle preferences
    let orig_archive = app.chan().settings.auto_archive;
    let _ = app.send(Message::Settings(SettingsMessage::ToggleAutoArchive));
    assert_eq!(app.chan().settings.auto_archive, !orig_archive);

    let orig_update = app.chan().settings.auto_update_threads;
    let _ = app.send(Message::Settings(SettingsMessage::ToggleAutoUpdate));
    assert_eq!(app.chan().settings.auto_update_threads, !orig_update);

    // 8. Close standalone SettingsWindow via close_settings_window
    let _ = app.close_settings_window();
    assert!(!app.is_settings_window_open());

    // 9. Open via sidebar header action and dismiss via Escape scoped to SettingsWindow
    let _ = app.open_settings_from_sidebar();
    assert!(app.is_settings_window_open());
    let settings_win_id = app.settings_window_id().unwrap();
    let _ = app.update(ShellMessage::KeyPressed {
        window_id: Some(settings_win_id),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(!app.is_settings_window_open());

    // 10. Open via ShellCommand::OpenSettings (Ctrl+,), preserving previously selected section
    let _ = app.shell_cmd(ShellCommand::OpenSettings);
    assert!(app.is_settings_window_open());
    assert_eq!(app.settings_window_section(), "backup");
    let _ = app.close_settings_window();
    assert!(!app.is_settings_window_open());
}

#[test]
fn test_cargo_test_never_modifies_user_live_config_or_session() {
    let app = create_test_app();
    assert!(app.profile().is_sandboxed);

    // Must be in a temporary directory
    let temp = std::env::temp_dir();
    assert!(
        app.profile().config_dir.starts_with(&temp),
        "Profile config_dir must reside in temp_dir, not user directory"
    );
    assert!(
        app.profile().data_dir.starts_with(&temp),
        "Profile data_dir must reside in temp_dir, not user directory"
    );
    assert!(
        app.profile().shell_settings_path().starts_with(&temp),
        "Shell settings path must reside in temp_dir, not user directory"
    );
    assert!(
        app.profile().session_file_path().starts_with(&temp),
        "Session path must reside in temp_dir, not user directory"
    );
    assert!(
        app.chan().settings.storage_directory.starts_with(&temp),
        "Storage directory must reside in temp_dir"
    );
    assert!(
        app.chan().settings.screenshots_directory.starts_with(&temp),
        "Screenshots directory must reside in temp_dir"
    );

    // PluginContext-bound defaults & cookie paths must also reside inside sandboxed temp_dir
    assert!(app.chan().default_storage_directory().starts_with(&temp));
    assert!(app.chan().default_screenshots_directory().starts_with(&temp));
    assert!(
        app.chan()
            .cookie_store
            .cookie_path()
            .as_ref()
            .is_some_and(|p| p.starts_with(&temp))
    );
}

#[test]
fn test_background_thread_open_and_blink_in_archive_view() {
    use scry_plugin_chan::gui::components::archive_view::ArchiveMessage;

    let mut app = create_test_app();
    let archive_tab_id = app.add_tab(
        None,
        "Local Archive Explorer".to_string(),
        TabKind::View(ChanRoute::Archive {
            board_code: None,
            site: None,
        }),
    );
    let _ = app.select_tab(archive_tab_id);

    let records = vec![
        scry_plugin_chan::model::db::ArchivedThreadRecord {
            board: "g".to_string(),
            thread_no: 3001,
            op_time: 1700000000,
            last_modified: 1700001000,
            subject: Some("Archive Thread 3001".to_string()),
            comment: Some("Comment 3001".to_string()),
            author: Some("Anon".to_string()),
            tripcode: None,
            replies_count: 10,
            images_count: 2,
            is_closed: false,
            is_sticky: false,
            is_dead: false,
            op_media_tim: None,
            op_media_filename: None,
            op_media_ext: None,
            op_media_w: None,
            op_media_h: None,
            op_media_size: None,
            op_media_md5: None,
            folder_path: "g/2023-11/3001".to_string(),
            has_thumbnail: false,
            has_original_media: false,
            is_fully_archived: false,
            scanned_at: 1700000000,
            ..Default::default()
        },
        scry_plugin_chan::model::db::ArchivedThreadRecord {
            board: "g".to_string(),
            thread_no: 3002,
            op_time: 1700002000,
            last_modified: 1700003000,
            subject: Some("Archive Thread 3002".to_string()),
            comment: Some("Comment 3002".to_string()),
            author: Some("Anon".to_string()),
            tripcode: None,
            replies_count: 5,
            images_count: 1,
            is_closed: false,
            is_sticky: false,
            is_dead: false,
            op_media_tim: None,
            op_media_filename: None,
            op_media_ext: None,
            op_media_w: None,
            op_media_h: None,
            op_media_size: None,
            op_media_md5: None,
            folder_path: "g/2023-11/3002".to_string(),
            has_thumbnail: false,
            has_original_media: false,
            is_fully_archived: false,
            scanned_at: 1700000000,
            ..Default::default()
        },
    ];
    app.tab_mut(archive_tab_id)
        .set_archive_threads(Some(records));
    app.tab_mut(archive_tab_id).focus_item(0);

    // 1. Ctrl+g keybind in archive view: opens thread 3001 in background
    let _ = app.cmd(ChanCommand::OpenThreadBackground);
    assert_eq!(
        app.active_tab_id(),
        Some(archive_tab_id),
        "Active tab must not change"
    );
    let thread_3001_id = app
        .tree()
        .nodes
        .keys()
        .copied()
        .find(|&id| {
            matches!(
                app.chan_route_of(id),
                Some(ChanRoute::Thread {
                    thread_no: 3001,
                    ..
                })
            )
        })
        .expect("Thread 3001 must be opened as tab");
    assert_eq!(
        app.tree().nodes.get(&thread_3001_id).unwrap().parent_id,
        Some(archive_tab_id)
    );

    // Ctrl+g again: thread 3001 is already open -> tab blinks in tree!
    let _ = app.cmd(ChanCommand::OpenThreadBackground);
    assert_eq!(app.active_tab_id(), Some(archive_tab_id));
    assert!(app.tab_blink().is_some(), "Tab blink must be triggered");
    assert_eq!(app.tab_blink().unwrap().tab_id, thread_3001_id);

    // Verify view renders with blinking highlight without panic
    let _view = app.view();
    drop(_view);

    // 2. Middle-click in archive view: opens thread 3002 in background
    let _ = app.send(Message::Archive(ArchiveMessage::OpenThreadBackground {
        board_code: "g".to_string(),
        thread_no: 3002,
        title: "/g/ - Thread 3002".to_string(),
    }));
    assert_eq!(app.active_tab_id(), Some(archive_tab_id));
    let thread_3002_id = app
        .tree()
        .nodes
        .keys()
        .copied()
        .find(|&id| {
            matches!(
                app.chan_route_of(id),
                Some(ChanRoute::Thread {
                    thread_no: 3002,
                    ..
                })
            )
        })
        .expect("Thread 3002 must be opened");

    // Middle-click again: blinks thread 3002!
    let _ = app.send(Message::Archive(ArchiveMessage::OpenThreadBackground {
        board_code: "g".to_string(),
        thread_no: 3002,
        title: "/g/ - Thread 3002".to_string(),
    }));
    assert_eq!(app.tab_blink().unwrap().tab_id, thread_3002_id);

    // 3. Ctrl-click in archive view: OpenThread with CTRL modifier opens in background
    let _ = app.update(ShellMessage::ModifiersChanged(Modifiers::CTRL));
    let _ = app.send(Message::Archive(ArchiveMessage::OpenThread {
        board_code: "g".to_string(),
        thread_no: 3003,
        title: "/g/ - Thread 3003".to_string(),
    }));
    assert_eq!(app.active_tab_id(), Some(archive_tab_id));
    let thread_3003_id = app
        .tree()
        .nodes
        .keys()
        .copied()
        .find(|&id| {
            matches!(
                app.chan_route_of(id),
                Some(ChanRoute::Thread {
                    thread_no: 3003,
                    ..
                })
            )
        })
        .expect("Thread 3003 must be opened via Ctrl-click");

    // Ctrl-click again: blinks thread 3003!
    let _ = app.send(Message::Archive(ArchiveMessage::OpenThread {
        board_code: "g".to_string(),
        thread_no: 3003,
        title: "/g/ - Thread 3003".to_string(),
    }));
    assert_eq!(app.tab_blink().unwrap().tab_id, thread_3003_id);
}

#[test]
fn test_archive_view_configurable_keybinds() {
    let mut app = create_test_app();
    assert!(matches!(app.active_chan_route(), Some(ChanRoute::Board { .. })));

    // 1. OpenArchive command opens the local archive tab
    let _ = app.cmd(ChanCommand::OpenArchive);
    let archive_id = app.active_tab_id().expect("Must switch to archive tab");
    if let Some(ChanRoute::Archive { board_code, .. }) = app.active_chan_route() {
        assert_eq!(
            board_code.as_deref(),
            Some("g"),
            "Archive opened from /g/ should start on /g/"
        );
    } else {
        panic!("Active tab must be Archive");
    }

    // Setup boards in state
    {
        let state = app.tab_mut(archive_id);
        state.set_archive_loaded(Vec::new(), vec!["g".to_string(), "v".to_string()]);
        state.set_archive_full_media_only(false);
    }

    // 2. ArchiveToggleFullMedia command toggles full media filter
    let _ = app.cmd(ChanCommand::ArchiveToggleFullMedia);
    assert!(
        app.tab(archive_id).archive_full_media_only(),
        "Full media only must be toggled on"
    );

    let _ = app.cmd(ChanCommand::ArchiveToggleFullMedia);
    assert!(
        !app.tab(archive_id).archive_full_media_only(),
        "Full media only must be toggled off"
    );

    // 3. ArchiveCycleBoard ('B') expands and focuses the board dropdown selection
    assert!(!app.tab(archive_id).archive_board_picker_open());
    let _ = app.cmd(ChanCommand::ArchiveCycleBoard);
    assert!(
        app.tab(archive_id).archive_board_picker_open(),
        "'B' must expand the board dropdown"
    );
    assert_eq!(
        app.tab(archive_id).archive_board_picker_idx(),
        1,
        "Should focus currently selected /g/ (index 1)"
    );

    // Navigate to next board in dropdown ('j')
    let _ = app.cmd(ChanCommand::NavigateNext);
    assert_eq!(
        app.tab(archive_id).archive_board_picker_idx(),
        2,
        "'j' should focus /v/ (index 2)"
    );

    // Select focused board ('Enter')
    let _ = app.cmd(ChanCommand::OpenSelected);
    assert!(
        !app.tab(archive_id).archive_board_picker_open(),
        "Selecting board must close dropdown"
    );
    if let Some(ChanRoute::Archive { board_code, .. }) = app.active_chan_route() {
        assert_eq!(board_code.as_deref(), Some("v"), "Must select /v/");
    } else {
        panic!("Active tab must remain Archive");
    }

    // Expand dropdown again with 'B' and close with Escape
    let _ = app.cmd(ChanCommand::ArchiveCycleBoard);
    assert!(app.tab(archive_id).archive_board_picker_open());
    let _ = app.shell_cmd(scry_core::ShellCommand::CloseOverlay);
    assert!(
        !app.tab(archive_id).archive_board_picker_open(),
        "Escape must close the board picker dropdown"
    );

    // 4. ArchiveRescan triggers archive rescanning task
    let rescan_task = app.cmd(ChanCommand::ArchiveRescan);
    let _ = rescan_task;
}

#[test]
fn test_keyboard_only_mouseless_workflows_and_vim_keybinds() {
    use scry_plugin_chan::model::db::ArchivedThreadRecord;

    // 1. Verify Vim-aligned default keybindings (Ctrl+Alt+h/l collapse/expand tree tabs; bare h/l are stream nest parent/child)
    let ctrl_alt = Modifiers::CTRL | Modifiers::ALT;
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("h".into()), &Code::KeyH, &ctrl_alt),
            false,
        ),
        Some(scry_core::ShellCommand::CollapseActiveTab)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("l".into()), &Code::KeyL, &ctrl_alt),
            false,
        ),
        Some(scry_core::ShellCommand::ExpandActiveTab)
    );
    let alt_shift = Modifiers::ALT | Modifiers::SHIFT;
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("H".into()), &Code::KeyH, &alt_shift),
            false,
        ),
        Some(scry_core::ShellCommand::DecreaseIndent)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("L".into()), &Code::KeyL, &alt_shift),
            false,
        ),
        Some(scry_core::ShellCommand::IncreaseIndent)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("J".into()), &Code::KeyJ, &alt_shift),
            false,
        ),
        Some(scry_core::ShellCommand::MoveTabDown)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("K".into()), &Code::KeyK, &alt_shift),
            false,
        ),
        Some(scry_core::ShellCommand::MoveTabUp)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("x".into()), &Code::KeyX, &Modifiers::empty()),
            false,
        ),
        Some(scry_core::ShellCommand::CloseActiveTab)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("f".into()), &Code::KeyF, &Modifiers::empty()),
            false,
        ),
        Some(ChanCommand::FocusFilterInput)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("V".into()), &Code::KeyV, &Modifiers::SHIFT),
            false,
        ),
        Some(ChanCommand::ToggleCatalog)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("L".into()), &Code::KeyL, &Modifiers::SHIFT),
            false,
        ),
        Some(ChanCommand::NextPage)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("H".into()), &Code::KeyH, &Modifiers::SHIFT),
            false,
        ),
        Some(ChanCommand::PrevPage)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(
                &Key::Named(Named::PageDown),
                &Code::PageDown,
                &Modifiers::CTRL,
            ),
            false,
        ),
        Some(scry_core::ShellCommand::SelectNextTab)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(
                &Key::Named(Named::PageUp),
                &Code::PageUp,
                &Modifiers::CTRL,
            ),
            false,
        ),
        Some(scry_core::ShellCommand::SelectPrevTab)
    );

    // 2. ToggleCatalog ('V') switches Board <-> Catalog and Thread -> Board
    let mut app = create_test_app();
    let board_tab_id = app.active_tab_id().unwrap();
    assert!(matches!(app.active_chan_route(), Some(ChanRoute::Board { .. })));

    let _ = app.cmd(ChanCommand::ToggleCatalog);
    assert!(matches!(
        app.active_chan_route(),
        Some(ChanRoute::Catalog { ref board_code, .. }) if board_code == "g"
    ));

    let _ = app.cmd(ChanCommand::ToggleCatalog);
    assert!(matches!(
        app.active_chan_route(),
        Some(ChanRoute::Board { ref board_code, .. }) if board_code == "g"
    ));

    let thread_tab_id = app.add_tab(
        Some(board_tab_id),
        "/g/ - Thread 900".to_string(),
        TabKind::thread(
            "g".to_string(),
            900,
            "Thread 900".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(thread_tab_id);
    let _ = app.cmd(ChanCommand::ToggleCatalog);
    assert!(matches!(
        app.active_chan_route(),
        Some(ChanRoute::Board { ref board_code, .. }) if board_code == "g"
    ));
    let _ = app.select_tab(thread_tab_id);

    // 3. Standalone SettingsWindow keyboard navigation (Ctrl+Tab, Ctrl+Shift+Tab, Escape) & background isolation
    let _ = app.shell_cmd(ShellCommand::OpenSettings);
    assert!(app.is_settings_window_open());
    assert_eq!(app.settings_window_section(), "appearance");
    let settings_win_id = app.settings_window_id().unwrap();

    // Pressing 'x' inside SettingsWindow must NOT close any tab in the main browser window
    let tab_count_before = app.tree().nodes.len();
    let _ = app.update(ShellMessage::KeyPressed {
        window_id: Some(settings_win_id),
        input: KeyPressInput::char("x", DomainKeyCode::KeyX),
        is_input_focused: false,
    });
    assert_eq!(app.tree().nodes.len(), tab_count_before);

    // Ctrl+Tab inside SettingsWindow cycles sections forward ("appearance" -> "media")
    let _ = app.update(ShellMessage::KeyPressed {
        window_id: Some(settings_win_id),
        input: KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab).with_ctrl(),
        is_input_focused: false,
    });
    assert_eq!(app.settings_window_section(), "media");

    // Ctrl+Shift+Tab cycles sections backward ("media" -> "appearance")
    let _ = app.update(ShellMessage::KeyPressed {
        window_id: Some(settings_win_id),
        input: KeyPressInput::named(DomainNamedKey::Tab, DomainKeyCode::Tab)
            .with_ctrl()
            .with_shift(),
        is_input_focused: false,
    });
    assert_eq!(app.settings_window_section(), "appearance");

    // Escape inside SettingsWindow closes it
    let _ = app.update(ShellMessage::KeyPressed {
        window_id: Some(settings_win_id),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(!app.is_settings_window_open());

    // 4. Quick Reply Alt+g / Alt+u / Alt+f / Alt+i PanelKeybind toggles
    let _ = app.cmd(ChanCommand::ToggleQuickReply);
    assert!(app.tab(thread_tab_id).draft().is_open);
    assert!(app.is_quick_reply_panel_open());
    assert!(!app.tab(thread_tab_id).draft().spoiler);
    assert!(!app.tab(thread_tab_id).draft().randomize_filename);
    assert!(!app.tab(thread_tab_id).draft().keep_open);

    let _ = app.press_iced_key(&Key::Character("g".into()), &Code::KeyG, &Modifiers::ALT, true);
    assert!(app.tab(thread_tab_id).draft().options.contains("sage"));

    let _ = app.press_iced_key(&Key::Character("u".into()), &Code::KeyU, &Modifiers::ALT, true);
    assert!(app.tab(thread_tab_id).draft().spoiler);

    let _ = app.press_iced_key(&Key::Character("f".into()), &Code::KeyF, &Modifiers::ALT, true);
    assert!(app.tab(thread_tab_id).draft().randomize_filename);

    let _ = app.press_iced_key(&Key::Character("i".into()), &Code::KeyI, &Modifiers::ALT, true);
    assert!(app.tab(thread_tab_id).draft().keep_open);

    // Close Quick Reply
    let _ = app.cmd(ChanCommand::ToggleQuickReply);
    assert!(!app.tab(thread_tab_id).draft().is_open);
    assert!(!app.is_quick_reply_panel_open());

    // 5. DeleteSelectedPost ('D' / 'Delete') in ArchiveView deletes the focused archived thread
    let _ = app.cmd(ChanCommand::OpenArchive);
    let archive_id = app.active_tab_id().unwrap();
    app.tab_mut(archive_id).set_archive_threads(Some(vec![
        ArchivedThreadRecord {
            board: "g".to_string(),
            thread_no: 4001,
            op_time: 1700000000,
            last_modified: 1700000100,
            subject: Some("Thread 4001".to_string()),
            comment: None,
            author: Some("Anonymous".to_string()),
            tripcode: None,
            replies_count: 2,
            images_count: 1,
            is_closed: false,
            is_sticky: false,
            is_dead: false,
            op_media_tim: None,
            op_media_filename: None,
            op_media_ext: None,
            op_media_w: None,
            op_media_h: None,
            op_media_size: None,
            op_media_md5: None,
            folder_path: "g/2023-11/4001".to_string(),
            has_thumbnail: false,
            has_original_media: false,
            is_fully_archived: false,
            scanned_at: 1700000000,
            ..Default::default()
        },
        ArchivedThreadRecord {
            board: "g".to_string(),
            thread_no: 4002,
            op_time: 1700000000,
            last_modified: 1700000200,
            subject: Some("Thread 4002".to_string()),
            comment: None,
            author: Some("Anonymous".to_string()),
            tripcode: None,
            replies_count: 3,
            images_count: 1,
            is_closed: false,
            is_sticky: false,
            is_dead: false,
            op_media_tim: None,
            op_media_filename: None,
            op_media_ext: None,
            op_media_w: None,
            op_media_h: None,
            op_media_size: None,
            op_media_md5: None,
            folder_path: "g/2023-11/4002".to_string(),
            has_thumbnail: false,
            has_original_media: false,
            is_fully_archived: false,
            scanned_at: 1700000000,
            ..Default::default()
        },
    ]));
    app.tab_mut(archive_id).focus_item(0);

    let _ = app.cmd(ChanCommand::DeleteSelectedPost);
    let remaining = app.tab(archive_id).archive_threads().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].thread_no, 4002);
}

#[test]
fn test_board_and_archive_op_comment_max_height_and_expansion() {
    use scry_plugin_chan::gui::components::archive_view::ArchiveMessage;
    use scry_plugin_chan::gui::components::rich_comment::compute_collapsible_comment_metrics;
    use scry_plugin_chan::model::api::index::{IndexPage, PageThread};
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::db::ArchivedThreadRecord;

    let mut app = create_test_app();
    assert_eq!(app.chan().settings.effective_op_comment_max_height(), 180.0);

    // 1. Verify exact layout metrics for short vs overflowing OP comments
    let (short_overflows, short_vis_h, short_total_h) =
        compute_collapsible_comment_metrics(96.0, 24.0, 180.0, 6.0, false);
    assert!(!short_overflows);
    assert_eq!(short_vis_h, 96.0);
    assert_eq!(short_total_h, 96.0);

    let (long_overflows, collapsed_vis_h, collapsed_total_h) =
        compute_collapsible_comment_metrics(420.0, 24.0, 180.0, 6.0, false);
    assert!(long_overflows);
    assert_eq!(collapsed_vis_h, 180.0);
    assert_eq!(collapsed_total_h, 180.0 + 6.0 + 24.0);

    let (expanded_overflows, expanded_vis_h, expanded_total_h) =
        compute_collapsible_comment_metrics(420.0, 24.0, 180.0, 6.0, true);
    assert!(expanded_overflows);
    assert_eq!(expanded_vis_h, 420.0);
    assert_eq!(expanded_total_h, 420.0 + 6.0 + 24.0);

    // 2. Setup Board Index tab with a short OP comment (#5001) and a long overflowing OP comment (#5002)
    let board_tab_id = app.add_tab(
        None,
        "/g/ - Index".to_string(),
        TabKind::board("g".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(board_tab_id);

    let long_html = (1..=30)
        .map(|i| format!("Line {} of a very long OP post comment in board index", i))
        .collect::<Vec<_>>()
        .join("<br>");

    {
        let state = app.tab_mut(board_tab_id);
        state.set_board_data(Some(IndexPage {
            threads: vec![
                PageThread {
                    posts: vec![Post {
                        no: 5001,
                        resto: 0,
                        com: Some("Short OP comment".to_string()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                PageThread {
                    posts: vec![Post {
                        no: 5002,
                        resto: 0,
                        com: Some(long_html.clone()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ],
        }));
        state.focus_item(1); // Focus the long OP post (#5002)
    }
    app.ensure_comment_contents(board_tab_id);

    let _ = app.view();

    // Clicking "▼ Show Full Post" (BoardMessage::ToggleExpandComment) expands OP #5002
    let _ = app.send(Message::Board(BoardMessage::ToggleExpandComment(5002)));
    assert!(
        app.tab(board_tab_id).is_comment_expanded(5002),
        "ToggleExpandComment must mark OP #5002 as expanded"
    );
    let _ = app.view();

    // Pressing 'c' (TogglePostNesting) in Board view toggles the focused OP comment back to collapsed
    let _ = app.cmd(ChanCommand::TogglePostNesting);
    assert!(
        !app.tab(board_tab_id).is_comment_expanded(5002),
        "Pressing 'c' must collapse the focused OP comment"
    );

    // Pressing 'C' (ToggleSubNesting) in Board view expands all visible OP comments
    let _ = app.cmd(ChanCommand::ToggleSubNesting);
    assert!(app.tab(board_tab_id).is_comment_expanded(5001));
    assert!(app.tab(board_tab_id).is_comment_expanded(5002));
    let _ = app.view();

    // Pressing Escape (CloseOverlay) collapses expanded OP comments
    let _ = app.shell_cmd(scry_core::ShellCommand::CloseOverlay);
    assert!(app.tab(board_tab_id).stream().expanded_bodies.is_empty());

    // 3. Verify ArchiveView OP comment max height and expansion
    let _ = app.cmd(ChanCommand::OpenArchive);
    let archive_id = app.active_tab_id().unwrap();
    {
        let arch_state = app.tab_mut(archive_id);
        arch_state.set_archive_threads(Some(vec![ArchivedThreadRecord {
            board: "g".to_string(),
            thread_no: 6001,
            op_time: 1700000000,
            last_modified: 1700000100,
            subject: Some("Archived Thread 6001".to_string()),
            comment: Some(long_html),
            author: Some("Anonymous".to_string()),
            tripcode: None,
            replies_count: 5,
            images_count: 2,
            is_closed: false,
            is_sticky: false,
            is_dead: false,
            op_media_tim: None,
            op_media_filename: None,
            op_media_ext: None,
            op_media_w: None,
            op_media_h: None,
            op_media_size: None,
            op_media_md5: None,
            folder_path: "g/2023-11/6001".to_string(),
            has_thumbnail: false,
            has_original_media: false,
            is_fully_archived: false,
            scanned_at: 1700000000,
            ..Default::default()
        }]));
        arch_state.focus_item(0);
    }
    app.ensure_comment_contents(archive_id);

    let _ = app.view();
    let _ = app.send(Message::Archive(ArchiveMessage::ToggleExpandComment(6001)));
    assert!(app.tab(archive_id).is_comment_expanded(6001));
    let _ = app.view();

    // Pressing 'c' in ArchiveView collapses focused OP comment
    let _ = app.cmd(ChanCommand::TogglePostNesting);
    assert!(!app.tab(archive_id).is_comment_expanded(6001));

    // Pressing 'C' in ArchiveView expands all visible OP comments
    let _ = app.cmd(ChanCommand::ToggleSubNesting);
    assert!(app.tab(archive_id).is_comment_expanded(6001));

    // 4. Verify Settings OP Post Max Height configuration
    let op_h_field = SettingsNumericField::OpCommentMaxHeightPx;
    let _ = app.send(Message::Settings(SettingsMessage::StepNumeric {
        field: op_h_field,
        steps: 1,
    }));
    assert_eq!(app.chan().settings.effective_op_comment_max_height(), 200.0);
    let _ = app.send(Message::Settings(SettingsMessage::StepNumeric {
        field: op_h_field,
        steps: -1,
    }));
    assert_eq!(app.chan().settings.effective_op_comment_max_height(), 180.0);
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: op_h_field,
        value: "240".to_string(),
    }));
    assert_eq!(app.chan().settings.effective_op_comment_max_height(), 240.0);
    let _ = app.send(Message::Settings(SettingsMessage::ResetNumeric(op_h_field)));
    assert_eq!(app.chan().settings.effective_op_comment_max_height(), 180.0);
}

#[test]
fn test_collapse_overflow_and_nested_replies_keeps_comment_in_view() {
    use iced::Rectangle;
    use iced::widget::Id;
    use scry_plugin_chan::gui::components::archive_view::ArchiveMessage;
    use scry_plugin_chan::gui::components::board_view::BOARD_SCROLLABLE_ID;
    use scry_plugin_chan::gui::components::thread_view::THREAD_SCROLLABLE_ID;
    use scry_iced::scroll_ops::{WidgetPlacement, compute_collapse_scroll_delta};
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::index::{IndexPage, PageThread};
    use scry_plugin_chan::model::api::post::{Post, QuoteTarget};

    // 1. Verify compute_collapse_scroll_delta pure geometry rules
    let viewport = Rectangle {
        x: 0.0,
        y: 48.0,
        width: 900.0,
        height: 700.0,
    };
    // win_top = 60.0, win_bottom = 736.0, win_height = 676.0

    // Card scrolled above viewport after collapsing long overflow/nested replies
    let clipped_above = WidgetPlacement {
        card_screen_bounds: Rectangle {
            x: 12.0,
            y: -340.0,
            width: 876.0,
            height: 200.0,
        },
        viewport_screen_bounds: viewport,
    };
    assert_eq!(
        compute_collapse_scroll_delta(&clipped_above),
        Some(-400.0),
        "Card above win_top (60.0) must scroll up by card_top - win_top (-400.0)"
    );

    // Card already completely within [win_top, win_bottom]
    let already_visible = WidgetPlacement {
        card_screen_bounds: Rectangle {
            x: 12.0,
            y: 120.0,
            width: 876.0,
            height: 220.0,
        },
        viewport_screen_bounds: viewport,
    };
    assert_eq!(
        compute_collapse_scroll_delta(&already_visible),
        None,
        "Card already fully visible in viewport must not scroll"
    );

    // Tall card (e.g. Board card with preview replies) already aligned at win_top
    let tall_at_top = WidgetPlacement {
        card_screen_bounds: Rectangle {
            x: 12.0,
            y: 60.0,
            width: 876.0,
            height: 900.0,
        },
        viewport_screen_bounds: viewport,
    };
    assert_eq!(
        compute_collapse_scroll_delta(&tall_at_top),
        None,
        "Tall card whose top is already at win_top must not scroll down when collapsing OP comment"
    );

    // 2. Verify Board OP comment collapse sets pending_collapse_check_path and realigns scroll_y
    let mut app = create_test_app();
    let board_tab_id = app.add_tab(
        None,
        "/g/ - Technology".to_string(),
        TabKind::board("g".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(board_tab_id);
    {
        let state = app.tab_mut(board_tab_id);
        state.set_board_data(Some(IndexPage {
            threads: vec![PageThread {
                posts: vec![Post {
                    no: 7001,
                    resto: 0,
                    com: Some("Long OP comment".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            }],
        }));
        state.focus_item(0);
    }

    // Expanding sets pending_expand_check_path = Some(vec![7001]) to ensure expanded OP is in view
    let _ = app.send(Message::Board(BoardMessage::ToggleExpandComment(7001)));
    assert_eq!(
        app.tab(board_tab_id).pending_expand_check_path(),
        Some(vec![7001])
    );

    // Simulate expanded OP whose bottom (900.0) is below win_bottom (736.0) and fits in window (400.0 <= 676.0) -> aligns bottom like 'b' (+164.0)
    let expanded_fits_below = WidgetPlacement {
        card_screen_bounds: Rectangle {
            x: 12.0,
            y: 500.0,
            width: 876.0,
            height: 400.0,
        },
        viewport_screen_bounds: viewport,
    };
    app.tab_mut(board_tab_id).set_scroll_y(100.0);
    let _ = app.send(Message::ProcessPendingFrameLifecycle);
    let _ = app.send(Message::ExpandBoundsResolved {
        placement: Some(expanded_fits_below),
        scroller_id: Id::new(BOARD_SCROLLABLE_ID),
    });
    assert_eq!(
        app.tab(board_tab_id).scroll_y(),
        264.0,
        "Expanding OP comment that fits in one window must align bottom edge like 'b'"
    );

    // Collapsing via button sets pending_collapse_check_path = Some(vec![7001])
    let _ = app.send(Message::Board(BoardMessage::ToggleExpandComment(7001)));
    assert_eq!(
        app.tab(board_tab_id).pending_collapse_check_path(),
        Some(vec![7001])
    );

    // Simulate user having scrolled down to y = 600.0 before collapsing
    app.tab_mut(board_tab_id).set_scroll_y(600.0);
    let _ = app.send(Message::ProcessPendingFrameLifecycle);
    assert_eq!(
        app.tab(board_tab_id).pending_collapse_check_path(),
        None,
        "ProcessPendingFrameLifecycle must consume pending_collapse_check_path"
    );

    let _ = app.send(Message::CollapseBoundsResolved {
        placement: Some(clipped_above),
        scroller_id: Id::new(BOARD_SCROLLABLE_ID),
    });
    assert_eq!(
        app.tab(board_tab_id).scroll_y(),
        200.0,
        "CollapseBoundsResolved must adjust scroll_y by -400.0 so the collapsed OP card is back in view"
    );

    // 3. Verify Thread nested reply expansion and collapse (root & sub-nested) sets pending_expand/collapse_check_path
    let thread_tab_id = app.add_tab(
        None,
        "/g/ - Thread #8001".to_string(),
        TabKind::thread(
            "g".to_string(),
            8001,
            "Thread".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(thread_tab_id);
    {
        let state = app.tab_mut(thread_tab_id);
        state.set_thread_data(Some(Thread {
            posts: vec![
                Post {
                    no: 8001,
                    resto: 0,
                    com: Some("OP post".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 8002,
                    resto: 8001,
                    com: Some(
                        "<a href=\"#p8001\" class=\"quotelink\">&gt;&gt;8001</a> Reply 1"
                            .to_string(),
                    ),
                    ..Default::default()
                },
                Post {
                    no: 8003,
                    resto: 8001,
                    com: Some(
                        "<a href=\"#p8002\" class=\"quotelink\">&gt;&gt;8002</a> Reply 2"
                            .to_string(),
                    ),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }));
        state.focus_item(0);
    }

    // Press 'c' to nest replies under root #8001 -> sets pending_expand_check_path = Some(vec![8001])
    let _ = app.cmd(ChanCommand::TogglePostNesting);
    assert_eq!(
        app.tab(thread_tab_id).nested_quotes(),
        &[(vec![8001], 8002)]
    );
    assert_eq!(
        app.tab(thread_tab_id).pending_expand_check_path(),
        Some(vec![8001])
    );

    // Simulate expanded post + nested replies now bigger than one window (height 900.0 > 676.0, top at 300.0 > win_top 60.0) -> aligns top like 't' (+240.0)
    let expanded_tall_below = WidgetPlacement {
        card_screen_bounds: Rectangle {
            x: 12.0,
            y: 300.0,
            width: 876.0,
            height: 900.0,
        },
        viewport_screen_bounds: viewport,
    };
    app.tab_mut(thread_tab_id).set_scroll_y(50.0);
    let _ = app.send(Message::ProcessPendingFrameLifecycle);
    let _ = app.send(Message::ExpandBoundsResolved {
        placement: Some(expanded_tall_below),
        scroller_id: Id::new(THREAD_SCROLLABLE_ID),
    });
    assert_eq!(
        app.tab(thread_tab_id).scroll_y(),
        290.0,
        "Expanding nested replies that make post taller than one window must align top edge like 't'"
    );

    // Focus nested reply [8001, 8002] and press 'C' to nest sub-reply #8003 -> sets pending_expand_check_path = Some(vec![8001, 8002])
    let _ = app.send(Message::PostStream(PostStreamMessage::NestedPostFocused(
        vec![8001, 8002],
    )));
    let _ = app.cmd(ChanCommand::ToggleSubNesting);
    assert!(
        app.tab(thread_tab_id)
            .nested_quotes()
            .contains(&(vec![8001, 8002], 8003))
    );
    assert_eq!(
        app.tab(thread_tab_id).pending_expand_check_path(),
        Some(vec![8001, 8002])
    );

    // Focus deeper nested reply [8001, 8002, 8003] and unnest it via QuoteLeftClicked on parent [8001, 8002]
    let _ = app.send(Message::PostStream(PostStreamMessage::NestedPostFocused(
        vec![8001, 8002, 8003],
    )));
    let _ = app.send(Message::PostStream(PostStreamMessage::QuoteLeftClicked {
        path: vec![8001, 8002],
        target: QuoteTarget::Local(8003),
    }));
    assert_eq!(
        app.tab(thread_tab_id).pending_collapse_check_path(),
        Some(vec![8001, 8002]),
        "Collapsing a sub-nested reply must target the immediate parent nested card [8001, 8002]"
    );
    assert_eq!(
        app.tab(thread_tab_id).focused_nested_path(),
        Some(&[8001, 8002][..]),
        "Focus inside a collapsed subtree must fall back to the parent nested card"
    );

    // Press 'c' to collapse root post #8001's nested replies
    let _ = app.cmd(ChanCommand::TogglePostNesting);
    assert!(app.tab(thread_tab_id).nested_quotes().is_empty());
    assert_eq!(
        app.tab(thread_tab_id).pending_collapse_check_path(),
        Some(vec![8001]),
        "Collapsing root nested replies must target the root post card [8001]"
    );

    app.tab_mut(thread_tab_id).set_scroll_y(750.0);
    let _ = app.send(Message::CollapseBoundsResolved {
        placement: Some(clipped_above),
        scroller_id: Id::new(THREAD_SCROLLABLE_ID),
    });
    assert_eq!(
        app.tab(thread_tab_id).scroll_y(),
        350.0,
        "Collapsing nested replies when root card is above viewport must scroll up to keep card in view"
    );

    // 4. Verify Archive comment expansion/collapse and 't'/'b' alignment targets
    let _ = app.cmd(ChanCommand::OpenArchive);
    let arch_id = app.active_tab_id().unwrap();
    {
        let arch_state = app.tab_mut(arch_id);
        arch_state.set_archive_threads(Some(vec![scry_plugin_chan::model::db::ArchivedThreadRecord {
            thread_no: 9001,
            board: "g".to_string(),
            subject: Some("Archive Subject".to_string()),
            comment: Some("Archive OP Comment".to_string()),
            author: Some("Anonymous".to_string()),
            tripcode: None,
            op_time: 1700000000,
            last_modified: 1700000100,
            replies_count: 5,
            images_count: 2,
            is_closed: false,
            is_sticky: false,
            is_dead: false,
            op_media_tim: None,
            op_media_filename: None,
            op_media_ext: None,
            op_media_w: None,
            op_media_h: None,
            op_media_size: None,
            op_media_md5: None,
            folder_path: "/tmp/g/2023-11/9001".to_string(),
            has_thumbnail: false,
            has_original_media: false,
            is_fully_archived: true,
            scanned_at: 1700000000,
            ..Default::default()
        }]));
        arch_state.focus_item(0);
        arch_state.set_body_expanded(9001, true);
    }
    let _ = app.send(Message::Archive(ArchiveMessage::ToggleExpandComment(9001)));
    assert_eq!(
        app.tab(arch_id).pending_collapse_check_path(),
        Some(vec![9001])
    );

    let arch_kind = app.active_chan_kind().unwrap();
    assert_eq!(
        app.tab(arch_id).selected_scroll_target(&arch_kind, &[], true),
        Some(scry_runtime::ScrollOp::AlignItem {
            item_key: 9001,
            sub_path: None,
            slot: scry_runtime::ScrollSlot::Card,
            mode: scry_runtime::ScrollAlignMode::AlignEdge { align_top: true },
        })
    );
    assert_eq!(
        app.tab(arch_id).selected_scroll_target(&arch_kind, &[], false),
        Some(scry_runtime::ScrollOp::AlignItem {
            item_key: 9001,
            sub_path: None,
            slot: scry_runtime::ScrollSlot::Card,
            mode: scry_runtime::ScrollAlignMode::AlignEdge { align_top: false },
        })
    );

    // 5. Verify Board Index J/K preview reply navigation, post actions, and t/b alignment
    let _ = app.select_tab(board_tab_id);
    {
        let state = app.tab_mut(board_tab_id);
        state.set_board_data(Some(IndexPage {
            threads: vec![
                PageThread {
                    posts: vec![
                        Post {
                            no: 7001,
                            resto: 0,
                            com: Some("OP 7001".to_string()),
                            ..Default::default()
                        },
                        Post {
                            no: 7002,
                            resto: 7001,
                            com: Some("Preview reply 1".to_string()),
                            ..Default::default()
                        },
                        Post {
                            no: 7003,
                            resto: 7001,
                            com: Some("Preview reply 2".to_string()),
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                },
                PageThread {
                    posts: vec![Post {
                        no: 7010,
                        resto: 0,
                        com: Some("OP 7010".to_string()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ],
        }));
        state.focus_item(0);
        state.set_focused_nested_path(None);
    }

    let board_kind = app.active_chan_kind().unwrap();
    // When OP is focused on Board:
    // - t/b (`selected_scroll_target`) targets the entire thread card (`sub_path: None`, `ScrollSlot::Card` -> `thread_card_id(7001)`)
    // - B (`selected_post_body_scroll_target`) targets just the OP post body (`ScrollSlot::Body` -> `board_op_card_id(7001)`)
    assert_eq!(
        app.tab(board_tab_id)
            .selected_scroll_target(&board_kind, &[], false),
        Some(scry_runtime::ScrollOp::AlignItem {
            item_key: 7001,
            sub_path: None,
            slot: scry_runtime::ScrollSlot::Card,
            mode: scry_runtime::ScrollAlignMode::AlignEdge { align_top: false },
        })
    );
    assert_eq!(
        app.tab(board_tab_id)
            .selected_post_body_scroll_target(&board_kind, &[], false),
        Some(scry_runtime::ScrollOp::AlignItem {
            item_key: 7001,
            sub_path: None,
            slot: scry_runtime::ScrollSlot::Body,
            mode: scry_runtime::ScrollAlignMode::AlignEdge { align_top: false },
        })
    );

    // Press J -> focuses first preview reply [7001, 7002]
    let _ = app.cmd(ChanCommand::NavigateNextNested);
    assert_eq!(
        app.tab(board_tab_id).focused_nested_path(),
        Some(&[7001, 7002][..])
    );
    assert_eq!(
        app.tab(board_tab_id)
            .focused_text_for_copy(&board_kind, &[])
            .as_deref(),
        Some("Preview reply 1")
    );
    // When preview reply is focused, t/b aligns that preview reply card [7001, 7002]
    assert_eq!(
        app.tab(board_tab_id)
            .selected_scroll_target(&board_kind, &[], true),
        Some(scry_runtime::ScrollOp::AlignItem {
            item_key: 7001,
            sub_path: Some(vec![7001, 7002]),
            slot: scry_runtime::ScrollSlot::Card,
            mode: scry_runtime::ScrollAlignMode::AlignEdge { align_top: true },
        })
    );

    // Press J -> focuses second preview reply [7001, 7003]
    let _ = app.cmd(ChanCommand::NavigateNextNested);
    assert_eq!(
        app.tab(board_tab_id).focused_nested_path(),
        Some(&[7001, 7003][..])
    );

    // Press K -> steps back to first preview reply [7001, 7002]
    let _ = app.cmd(ChanCommand::NavigatePrevNested);
    assert_eq!(
        app.tab(board_tab_id).focused_nested_path(),
        Some(&[7001, 7002][..])
    );

    // Press j -> steps to next thread #7010 and clears focused_nested_path
    let _ = app.cmd(ChanCommand::NavigateNext);
    assert_eq!(app.tab(board_tab_id).focused_idx(), 1);
    assert_eq!(app.tab(board_tab_id).focused_nested_path(), None);

    // 6. Verify Archive board picker (`B`) preserves scroll/selection until a new board is selected
    let _ = app.select_tab(arch_id);
    app.chan_mut().is_refreshing = false;
    {
        let arch_state = app.tab_mut(arch_id);
        arch_state.set_archive_loaded(
            vec![scry_plugin_chan::model::db::ArchivedThreadRecord {
                thread_no: 9001,
                board: "g".to_string(),
                subject: Some("Archive Subject".to_string()),
                comment: Some("Archive OP Comment".to_string()),
                author: Some("Anonymous".to_string()),
                tripcode: None,
                op_time: 1700000000,
                last_modified: 1700000100,
                replies_count: 5,
                images_count: 2,
                is_closed: false,
                is_sticky: false,
                is_dead: false,
                op_media_tim: None,
                op_media_filename: None,
                op_media_ext: None,
                op_media_w: None,
                op_media_h: None,
                op_media_size: None,
                op_media_md5: None,
                folder_path: "/tmp/g/2023-11/9001".to_string(),
                has_thumbnail: false,
                has_original_media: false,
                is_fully_archived: true,
                scanned_at: 1700000000,
                ..Default::default()
            }],
            vec!["g".to_string(), "v".to_string()],
        );
        arch_state.focus_item(0);
        arch_state.set_scroll_y(420.0);
    }

    // Pressing `B` opens the board picker without changing threads, focused_idx, or scroll_y
    let _ = app.cmd(ChanCommand::ArchiveCycleBoard);
    assert!(app.tab(arch_id).archive_board_picker_open());
    assert!(app.tab(arch_id).archive_threads().is_some());
    assert_eq!(app.tab(arch_id).scroll_y(), 420.0);

    // Selecting the already-active board ("g") closes the picker without refreshing or scrolling
    let _ = app.cmd(ChanCommand::OpenSelected);
    assert!(!app.tab(arch_id).archive_board_picker_open());
    assert!(app.tab(arch_id).archive_threads().is_some());
    assert_eq!(app.tab(arch_id).scroll_y(), 420.0);
    assert!(!app.chan().is_refreshing);

    // Selecting a new board ("v") refreshes and resets scroll_y to 0.0
    let _ = app.cmd(ChanCommand::ArchiveCycleBoard);
    let _ = app.cmd(ChanCommand::NavigateNext);
    let _ = app.cmd(ChanCommand::OpenSelected);
    assert!(!app.tab(arch_id).archive_board_picker_open());
    assert!(app.tab(arch_id).archive_threads().is_none());
    assert_eq!(app.tab(arch_id).scroll_y(), 0.0);
    assert!(app.chan().is_refreshing);
}

#[test]
fn test_settings_dedicated_window_lifecycle_and_resize_persistence() {
    let mut app = create_test_app();

    // 1. Opening settings spawns a dedicated standalone OS window
    let _ = app.open_settings(None);
    assert!(app.is_settings_window_open());
    let settings_win_id = app
        .settings_window_id()
        .expect("Settings should spawn a dedicated window");
    assert_eq!(app.window_title(settings_win_id), "scry-chan — Settings");

    // 2. Render both the main window and the dedicated settings window
    let _ = app.view();
    let _ = app.view_window(settings_win_id);

    // 3. Resizing the dedicated settings window updates and persists settings_window_width/height on ShellSettings
    let _ = app.update(ShellMessage::WindowResized {
        window_id: settings_win_id,
        width: 960.0,
        height: 720.0,
    });
    assert_eq!(app.shell_settings().settings_window_width, 960.0);
    assert_eq!(app.shell_settings().settings_window_height, 720.0);

    // 4. Closing via OS window close cleans up settings_window_id and marks SettingsWindow closed
    let _ = app.update(ShellMessage::WindowClosed(settings_win_id));
    assert!(app.settings_window_id().is_none());
    assert!(!app.is_settings_window_open());

    // 5. Re-open via ChanCommand::OpenSettings and close via Escape on the settings window
    let _ = app.shell_cmd(scry_core::ShellCommand::OpenSettings);
    assert!(app.is_settings_window_open());
    let reopened_win_id = app.settings_window_id().expect("Re-opened settings window");
    let _ = app.update(ShellMessage::KeyPressed {
        window_id: Some(reopened_win_id),
        input: KeyPressInput::named(DomainNamedKey::Escape, DomainKeyCode::Escape),
        is_input_focused: false,
    });
    assert!(app.settings_window_id().is_none());
    assert!(!app.is_settings_window_open());
}

#[test]
fn test_archive_view_large_thread_list_virtualization_and_fast_jk_navigation() {
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Operation;
    use iced::advanced::{Layout, Widget};
    use iced::{Rectangle, Size};
    use scry_iced::scroll_ops::{find_bounds, WidgetPlacement};
    use scry_plugin_chan::gui::components::archive_view::archive_thread_card_id;
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::db::ArchivedThreadRecord;

    let renderer = iced::futures::executor::block_on(
        <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("tiny-skia"),
        ),
    )
    .expect("tiny-skia renderer");

    let mut app = create_test_app();
    let storage_dir = app.chan().settings.storage_directory.clone();
    let store = ArchiveStore::new(&storage_dir);
    let archive_tab = app.add_tab(None, "Archive", TabKind::archive(None));
    let _ = app.select_tab(archive_tab);

    let records: Vec<ArchivedThreadRecord> = (0..300u64)
        .map(|i| {
            let t_no = 600_000 + i;
            let op_time = 1_700_000_000 + i;
            let tim = 1_700_000_000_000 + i;
            ArchivedThreadRecord {
                board: "g".to_string(),
                thread_no: t_no,
                op_time,
                last_modified: op_time,
                subject: Some(format!("Archived Thread #{t_no}")),
                comment: Some(format!(
                    "OP comment #{t_no}<br>&gt;greentext line<br>Reference &gt;&gt;{}",
                    t_no - 1
                )),
                author: Some("Anonymous".to_string()),
                tripcode: None,
                replies_count: 180,
                images_count: 45,
                is_closed: false,
                is_sticky: false,
                is_dead: true,
                op_media_tim: Some(tim),
                op_media_filename: Some(format!("img_{i}")),
                op_media_ext: Some(".jpg".to_string()),
                op_media_w: Some(1920),
                op_media_h: Some(1080),
                op_media_size: Some(420_000),
                op_media_md5: None,
                folder_path: store.thread_dir("g", op_time, t_no).to_string_lossy().to_string(),
                has_thumbnail: true,
                has_original_media: true,
                is_fully_archived: true,
                scanned_at: op_time,
                ..Default::default()
            }
        })
        .collect();

    let _ = app.send(Message::ArchiveThreadsLoaded {
        tab_id: archive_tab,
        result: Ok((records, vec!["g".to_string()])),
    });

    let win_size = Size::new(1280.0, 840.0);
    let viewport = Rectangle::with_size(win_size);
    let mut tree = iced::advanced::widget::Tree::empty();

    let resolve_archive_card = |root: &mut iced::Element<'_, ShellMessage>,
                                tree: &mut iced::advanced::widget::Tree,
                                t_no: u64|
     -> Option<WidgetPlacement> {
        let mut op = find_bounds(archive_thread_card_id(t_no));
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

    // Initial layout pass
    {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        assert!(resolve_archive_card(&mut root, &mut tree, 600_000).is_some());
    }

    // Measure 8 j/k steps with full layout + find_bounds on 300 archived threads
    let t_start = std::time::Instant::now();
    for step in 1..=6u64 {
        let _ = app.cmd(ChanCommand::NavigateNext);
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        assert!(
            resolve_archive_card(&mut root, &mut tree, 600_000 + step).is_some(),
            "Focused archive card #{t_no} must be mounted for find_bounds",
            t_no = 600_000 + step
        );
    }
    for step in (4..=5u64).rev() {
        let _ = app.cmd(ChanCommand::NavigatePrev);
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        assert!(resolve_archive_card(&mut root, &mut tree, 600_000 + step).is_some());
    }
    let avg_step_ms = (t_start.elapsed().as_secs_f64() * 1000.0) / 8.0;
    assert!(
        avg_step_ms < 35.0,
        "ArchiveView j/k step must stay fast via virtualization + width caching (got {avg_step_ms:.2}ms/step on 300 threads)"
    );

    // Jumping to bottom (`G`) on virtualized ArchiveView must mount the final card for find_bounds
    let _ = app.cmd(ChanCommand::NavigateBottom);
    assert_eq!(app.tab(archive_tab).focused_idx(), 299);
    {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        assert!(
            resolve_archive_card(&mut root, &mut tree, 600_299).is_some(),
            "Bottom archive card #600299 must be mounted in virtualized focus slice"
        );
    }
}

#[test]
fn test_chan_post_card_width_mode_uses_scry_core_card_width_mode_and_roundtrips_settings_bundle() {
    use scry_core::{CardWidthMode, SettingsBundle};
    use scry_plugin_chan::gui::app::CHAN_PLUGIN_ID;
    use scry_plugin_chan::model::settings::{SettingsMessage, SettingsNumericField};
    use scry_plugin_chan::model::settings::{AppSettings, PostCardWidthMode, TestSandbox};

    // 1. Existing JSON config files ("tight", "fixed", "expand") deserialize directly into scry_core::CardWidthMode
    for (wire, expected) in [
        ("tight", CardWidthMode::Tight),
        ("fixed", CardWidthMode::Fixed),
        ("expand", CardWidthMode::Expand),
    ] {
        let legacy_json = format!(
            r#"{{"post_card_width_mode":"{wire}","post_card_max_width":680.0}}"#
        );
        let parsed: AppSettings =
            serde_json::from_str(&legacy_json).expect("deserialize legacy chan settings json");
        let mode: CardWidthMode = parsed.post_card_width_mode;
        assert_eq!(mode, expected);
        assert_eq!(parsed.post_card_max_width, 680.0);
    }

    // 2. PostCardWidthMode is identical to scry_core::CardWidthMode across SettingsMessage & AppSettings
    let mut app = create_test_app();
    let _ = app.send(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(CardWidthMode::Fixed),
    ));
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: SettingsNumericField::PostCardMaxWidthPx,
        value: "680".to_string(),
    }));
    let active_mode: CardWidthMode = app.chan().settings.post_card_width_mode;
    assert_eq!(active_mode, PostCardWidthMode::Fixed);
    assert_eq!(app.chan().settings.post_card_max_width, 680.0);

    // 3. SettingsBundle export & import round-trips CardWidthMode and post_card_max_width cleanly
    let bundle_sandbox = TestSandbox::new("card_width_mode_bundle_roundtrip");
    let bundle_path = bundle_sandbox.join("settings-bundle.json");
    app.shell
        .settings_mut()
        .set_backup_path_draft(bundle_path.to_string_lossy().to_string());
    let _ = app
        .shell
        .apply_settings(|ctrl, router| ctrl.export_to_draft_path(router));

    let raw_bundle = std::fs::read_to_string(&bundle_path).expect("read settings bundle");
    let parsed_bundle = SettingsBundle::from_json_str(&raw_bundle).expect("parse settings bundle");
    assert_eq!(
        parsed_bundle.plugins[CHAN_PLUGIN_ID]["post_card_width_mode"].as_str(),
        Some("fixed")
    );

    let mut target_app = create_test_app();
    assert_eq!(
        target_app.chan().settings.post_card_width_mode,
        CardWidthMode::Tight
    );
    let _ = target_app.shell.import_all_settings_from_path(&bundle_path);
    assert_eq!(
        target_app.chan().settings.post_card_width_mode,
        CardWidthMode::Fixed
    );
    assert_eq!(target_app.chan().settings.post_card_max_width, 680.0);
}

#[test]
fn test_archive_view_uses_shared_virtual_stream_layout_cache_crisp_scaling_and_full_res_zoom() {
    use std::sync::{Arc, RwLock};

    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Operation;
    use iced::advanced::{Layout, Widget};
    use iced::{Rectangle, Size};
    use scry_core::{ImageScalingMode, MediaExpansionMode, VirtualStream};
    use scry_iced::scroll_ops::{WidgetPlacement, find_bounds};
    use scry_iced::{MeasuredLayoutCache, SettingsOutcome};
    use scry_plugin_chan::gui::components::archive_view::{
        ArchiveMessage, archive_card_cache_key, archive_thread_card_id,
    };
    use scry_plugin_chan::gui::components::post_card::{
        post_media_hscroll_id, post_media_id, post_media_zoom_id,
    };
    use scry_plugin_chan::gui::components::rich_comment::op_comment_container_id;
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::db::ArchivedThreadRecord;

    let mut renderer = iced::futures::executor::block_on(
        <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("tiny-skia"),
        ),
    )
    .expect("tiny-skia renderer");

    let mut app = create_test_app();
    let _ = app.set_focused_sidebar_visible(false);
    let storage_dir = app.chan().settings.storage_directory.clone();
    let store = ArchiveStore::new(&storage_dir);

    // Write a real 2400x900 high-frequency vertical-stripe PNG for archived OP #610000
    let op0_time = 1_700_000_000u64;
    let op0_tim = 1_700_000_000_000u64;
    let op0_dir = store.thread_dir("g", op0_time, 610_000);
    let mut stripe_img = image::RgbaImage::new(2400, 900);
    for (x, _y, px) in stripe_img.enumerate_pixels_mut() {
        let v = if (x / 4).is_multiple_of(2) { 255u8 } else { 0u8 };
        *px = image::Rgba([v, v, v, 255]);
    }
    let mut png_bytes = Vec::new();
    image::DynamicImage::ImageRgba8(stripe_img)
        .write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .unwrap();
    store
        .write_media_file(&op0_dir.join(format!("{op0_tim}.png")), &png_bytes)
        .unwrap();

    let mut thumb_bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        250,
        94,
        image::Rgba([90, 120, 180, 255]),
    ))
    .write_to(&mut std::io::Cursor::new(&mut thumb_bytes), image::ImageFormat::Png)
    .unwrap();
    store
        .write_media_file(
            &store
                .thread_thumbnails_dir("g", op0_time, 610_000)
                .join(format!("{op0_tim}s.jpg")),
            &thumb_bytes,
        )
        .unwrap();
    app.chan().repo.maintenance().invalidate_negative_caches();

    let long_op_comment = (1..=25)
        .map(|line| format!("Archive OP line {line} with searchable content"))
        .collect::<Vec<_>>()
        .join("<br>");

    let archive_tab = app.add_tab(None, "Local Archive", TabKind::archive(None));
    let _ = app.select_tab(archive_tab);

    let records: Vec<ArchivedThreadRecord> = (0..320u64)
        .map(|i| {
            let t_no = 610_000 + i;
            let op_time = 1_700_000_000 + i;
            let tim = 1_700_000_000_000 + i;
            ArchivedThreadRecord {
                board: if i % 2 == 0 {
                    "g".to_string()
                } else {
                    "v".to_string()
                },
                thread_no: t_no,
                op_time,
                last_modified: op_time,
                subject: Some(format!("Archived Thread #{t_no}")),
                comment: Some(if i == 0 {
                    long_op_comment.clone()
                } else {
                    format!("Short archived OP #{t_no}")
                }),
                author: Some("Anonymous".to_string()),
                tripcode: None,
                replies_count: 42,
                images_count: 12,
                is_closed: false,
                is_sticky: i == 0,
                is_dead: true,
                op_media_tim: Some(tim),
                op_media_filename: Some(format!("chart_{i}")),
                op_media_ext: Some(".png".to_string()),
                op_media_w: Some(if i == 0 { 2400 } else { 1280 }),
                op_media_h: Some(if i == 0 { 900 } else { 720 }),
                op_media_size: Some(256_000),
                op_media_md5: None,
                folder_path: store.thread_dir("g", op_time, t_no).to_string_lossy().to_string(),
                has_thumbnail: true,
                has_original_media: i == 0,
                is_fully_archived: i == 0,
                scanned_at: op_time,
                ..Default::default()
            }
        })
        .collect();

    app.chan().repo.maintenance().warm_archive_records_media(&records);
    let _ = app.send(Message::ArchiveThreadsLoaded {
        tab_id: archive_tab,
        result: Ok((records, vec!["g".to_string(), "v".to_string()])),
    });

    // 1. View cache owns scry's shared MeasuredLayoutCache while TabSession embeds VirtualStream
    let shared_cache_ref: Arc<RwLock<MeasuredLayoutCache>> =
        Arc::clone(&app.view_cache(archive_tab).measured_layout_cache);
    let vstream: &VirtualStream<_> = app.tab(archive_tab).stream();
    assert_eq!(vstream.focused_idx, 0);

    let win_size = Size::new(1280.0, 840.0);
    let viewport = Rectangle::with_size(win_size);
    let mut tree = iced::advanced::widget::Tree::empty();

    let resolve_id = |root: &mut iced::Element<'_, ShellMessage>,
                      tree: &mut iced::advanced::widget::Tree,
                      renderer: &iced::Renderer,
                      id: iced::widget::Id|
     -> Option<WidgetPlacement> {
        let tree_size = tree.size;
        let mut op = find_bounds(id);
        root.operate(
            tree,
            Layout::new(tree_size),
            &viewport,
            renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        match op.finish() {
            iced::advanced::widget::operation::Outcome::Some(p) => p,
            _ => None,
        }
    };

    // Initial layout pass: mounts top chunk, leaves distant #610150 unmounted, populates MeasuredLayoutCache
    {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        assert!(resolve_id(&mut root, &mut tree, &renderer, archive_thread_card_id(610_000)).is_some());
        assert!(
            resolve_id(&mut root, &mut tree, &renderer, archive_thread_card_id(610_150)).is_none(),
            "Offscreen archive card #610150 must be virtualized into spacers"
        );
        let key0 = archive_card_cache_key("g", 610_000);
        assert!(
            shared_cache_ref
                .read()
                .unwrap()
                .card_heights
                .contains_key(&key0),
            "KeyedVirtualColumn must record laid-out archive card dimensions into scry_iced::MeasuredLayoutCache"
        );
    }

    // 2. Single-digit-millisecond j/k step times across 320 archived threads
    let step_start = std::time::Instant::now();
    for step in 1..=6u64 {
        let _ = app.cmd(ChanCommand::NavigateNext);
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        assert!(resolve_id(&mut root, &mut tree, &renderer, archive_thread_card_id(610_000 + step)).is_some());
    }
    for step in (0..=5u64).rev() {
        let _ = app.cmd(ChanCommand::NavigatePrev);
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        assert!(resolve_id(&mut root, &mut tree, &renderer, archive_thread_card_id(610_000 + step)).is_some());
    }
    let avg_jk_ms = (step_start.elapsed().as_secs_f64() * 1000.0) / 12.0;
    assert!(
        avg_jk_ms < 10.0,
        "ArchiveView j/k step must run in single-digit milliseconds on 320 archived threads (got {avg_jk_ms:.2}ms/step)"
    );
    assert_eq!(app.tab(archive_tab).focused_idx(), 0);

    // 3. CollapsibleContainer caps tall OP comment by default and expands/collapses cleanly
    let collapsed_com_h = {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        resolve_id(&mut root, &mut tree, &renderer, op_comment_container_id(610_000))
            .expect("op comment container")
            .card_screen_bounds
            .height
    };
    assert!(
        collapsed_com_h <= 225.0,
        "Collapsed tall OP comment must clip via CollapsibleContainer (got {collapsed_com_h}px)"
    );
    let _ = app.send(Message::Archive(ArchiveMessage::ToggleExpandComment(610_000)));
    let expanded_com_h = {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        resolve_id(&mut root, &mut tree, &renderer, op_comment_container_id(610_000))
            .expect("expanded op comment container")
            .card_screen_bounds
            .height
    };
    assert!(expanded_com_h > collapsed_com_h + 150.0);
    let _ = app.send(Message::Archive(ArchiveMessage::ToggleExpandComment(610_000)));

    // 4. Crisp ImageScalingMode (TiledCpu & DirectGpu) + Fit <-> 1:1 FullResolution zoom on archived OP media
    let _ = app.cmd(ChanCommand::ToggleInlineExpand);
    assert_eq!(
        app.tab(archive_tab)
            .stream()
            .root_media_expansion_mode(610_000),
        MediaExpansionMode::Fit
    );

    // Verify sharp TiledCpu rendering & presence of [1:1] zoom button in Fit mode
    let fit_media_bounds = {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        assert!(
            resolve_id(&mut root, &mut tree, &renderer, post_media_zoom_id(&[610_000])).is_some(),
            "Oversized archived OP image in Fit mode must display [1:1] zoom button"
        );
        assert!(
            resolve_id(&mut root, &mut tree, &renderer, post_media_hscroll_id(&[610_000])).is_none(),
            "Fit mode must not wrap media in horizontal scroller"
        );
        let mb = resolve_id(&mut root, &mut tree, &renderer, post_media_id(&[610_000]))
            .expect("expanded media bounds")
            .card_screen_bounds;
        root.draw(
            &tree,
            &mut renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style {
                text_color: iced::Color::WHITE,
            },
            Layout::new(tree.size),
            iced::mouse::Cursor::Unavailable,
            &viewport,
        );
        let rgba = renderer.screenshot(Size::new(1280, 840), 1.0, iced::Color::BLACK);
        let shot = image::RgbaImage::from_raw(1280, 840, rgba).unwrap();
        let sample_y = (mb.y + mb.height * 0.5) as u32;
        let x_start = (mb.x + 40.0) as u32;
        let x_end = (mb.x + 240.0).min(1270.0) as u32;
        let mut min_l = 255u8;
        let mut max_l = 0u8;
        for x in x_start..x_end {
            let l = shot.get_pixel(x, sample_y).0[0];
            min_l = min_l.min(l);
            max_l = max_l.max(l);
        }
        assert!(
            max_l.saturating_sub(min_l) >= 180,
            "Archived OP expanded image must render crisply via ImageScalingMode::TiledCpu (min={min_l}, max={max_l})"
        );
        mb
    };

    // Live switch to DirectGpu also renders cleanly
    let _ = app.shell.apply_settings(|sc, _| {
        sc.set_image_scaling_mode(ImageScalingMode::DirectGpu);
        SettingsOutcome::none()
    });
    {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        root.draw(
            &tree,
            &mut renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style {
                text_color: iced::Color::WHITE,
            },
            Layout::new(tree.size),
            iced::mouse::Cursor::Unavailable,
            &viewport,
        );
        let _ = renderer.screenshot(Size::new(1280, 840), 1.0, iced::Color::BLACK);
    }

    // Toggle Fit -> 1:1 FullResolution via 'z' (ChanCommand::ToggleMediaZoom)
    let _ = app.cmd(ChanCommand::ToggleMediaZoom);
    assert_eq!(
        app.tab(archive_tab)
            .stream()
            .root_media_expansion_mode(610_000),
        MediaExpansionMode::FullResolution
    );
    {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        assert!(
            resolve_id(&mut root, &mut tree, &renderer, post_media_hscroll_id(&[610_000])).is_some(),
            "2400px-wide 1:1 archived OP image must wrap only its media slot in a horizontal scroller"
        );
        let card0 = resolve_id(&mut root, &mut tree, &renderer, archive_thread_card_id(610_000))
            .expect("1:1 archive card")
            .card_screen_bounds;
        let media0 = resolve_id(&mut root, &mut tree, &renderer, post_media_id(&[610_000]))
            .expect("1:1 archive media")
            .card_screen_bounds;
        assert!(
            card0.width <= 1280.0,
            "1:1 horizontal scroll must stay scoped inside the card without blowing out stream width ({})",
            card0.width
        );
        assert!(
            media0.height > fit_media_bounds.height + 300.0 && (media0.height - 912.0).abs() <= 2.0,
            "1:1 media height must equal 900px natural height + 12px horizontal scrollbar allowance, got {}",
            media0.height
        );
    }

    // Toggle 1:1 -> Fit via ArchiveMessage::ToggleZoomMedia, then back to 1:1, then normal click collapses to Thumbnail!
    let _ = app.send(Message::Archive(ArchiveMessage::ToggleZoomMedia(610_000)));
    assert_eq!(
        app.tab(archive_tab)
            .stream()
            .root_media_expansion_mode(610_000),
        MediaExpansionMode::Fit
    );
    let _ = app.send(Message::Archive(ArchiveMessage::ToggleZoomMedia(610_000)));
    assert_eq!(
        app.tab(archive_tab)
            .stream()
            .root_media_expansion_mode(610_000),
        MediaExpansionMode::FullResolution
    );
    let _ = app.send(Message::Archive(ArchiveMessage::ToggleExpandMedia(610_000)));
    assert_eq!(
        app.tab(archive_tab)
            .stream()
            .root_media_expansion_mode(610_000),
        MediaExpansionMode::Thumbnail
    );

    // 5. Enter / OpenSelected opens focused thread as active child tab; middle-click opens in background
    let _ = app.send(Message::Archive(ArchiveMessage::OpenThreadBackground {
        board_code: "g".to_string(),
        thread_no: 610_002,
        title: "/g/ - Archived Thread #610002".to_string(),
    }));
    assert_eq!(
        app.active_tab_id(),
        Some(archive_tab),
        "Middle-click OpenThreadBackground must keep Archive tab focused"
    );
    let _ = app.cmd(ChanCommand::OpenSelected);
    assert_ne!(
        app.active_tab_id(),
        Some(archive_tab),
        "Enter / OpenSelected on Archive tab must open focused archived thread as active child tab"
    );
}

#[tokio::test]
async fn test_chan_declarative_settings_sections_text_area_and_sandboxed_browse_parity() {
    use iced::Size;
    use iced::advanced::Widget as _;
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::tree::Tree;
    use iced::widget::text_editor::{Action, Edit, Motion};
    use scry_plugin_chan::gui::app::CHAN_PLUGIN_ID;

    let renderer = <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("tiny-skia"))
        .await
        .expect("headless renderer");

    let mut app = create_test_app();

    // 1. Verify ChanSettingsState is concrete (`ChanSettingsState`, no CommentContent generic)
    let _: &scry_plugin_chan::model::settings::ChanSettingsState = &app.chan().settings_state;

    // 2. Open both SettingsWindow and `scry://settings` across all 5 chan sections and verify identical non-empty layout
    let _ = app.open_settings(Some("chan:filters"));
    let settings_wid = app.settings_window_id().expect("settings window id");
    for sec in [
        "screenshots",
        "chan:general",
        "chan:auth",
        "chan:storage",
        "chan:external_archives",
        "chan:filters",
    ] {
        app.settings_mut().select_window_section(sec);
        {
            let mut win_el = app.view_window(settings_wid);
            let mut win_tree = Tree::empty();
            win_tree.diff(&mut win_el);
            win_el.layout(
                &mut win_tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(960.0, 720.0)),
            );
            assert!(win_tree.size.width > 400.0 && win_tree.size.height > 200.0);
        }

        let _ = app.open_settings_tab(Some(sec));
        {
            let mut tab_el = app.view();
            let mut tab_tree = Tree::empty();
            tab_tree.diff(&mut tab_el);
            tab_el.layout(
                &mut tab_tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(960.0, 720.0)),
            );
            assert!(tab_tree.size.width > 400.0 && tab_tree.size.height > 200.0);
        }
    }

    // 3. Hybrid Filter Editor: Quick-Add + ToggleFilterLine + RemoveFilterLine <-> synced 4chan X TextArea
    assert_eq!(app.chan().settings_state.active_filter_category, "comment");
    for msg in [
        SettingsMessage::FilterDraftActionSelected(
            scry_plugin_chan::model::filter::FilterAction::CollapseStub,
        ),
        SettingsMessage::FilterDraftPatternChanged("spoiler alert".to_string()),
        SettingsMessage::FilterDraftBoardsChanged("g, v".to_string()),
        SettingsMessage::AddDraftFilterRule,
    ] {
        let _ = app.send(Message::Settings(msg));
    }
    assert_eq!(
        app.chan().settings.post_filters.get("comment").map(String::as_str),
        Some("/spoiler alert/i; boards:g,v; stub;")
    );
    assert_eq!(
        app.router()
            .plugin_settings_text_area_text(CHAN_PLUGIN_ID, "chan_filter_comment")
            .as_deref(),
        Some("/spoiler alert/i; boards:g,v; stub;")
    );
    assert_eq!(app.chan().compiled_filters.len(), 1);

    let _ = app.send(Message::Settings(SettingsMessage::ToggleFilterLine {
        category: "comment".to_string(),
        line_index: 0,
        enabled: false,
    }));
    assert_eq!(
        app.router()
            .plugin_settings_text_area_text(CHAN_PLUGIN_ID, "chan_filter_comment")
            .as_deref(),
        Some("# /spoiler alert/i; boards:g,v; stub;")
    );
    assert_eq!(app.chan().compiled_filters.len(), 0);

    let _ = app.send(Message::Settings(SettingsMessage::RemoveFilterLine {
        category: "comment".to_string(),
        line_index: 0,
    }));
    assert_eq!(
        app.router()
            .plugin_settings_text_area_text(CHAN_PLUGIN_ID, "chan_filter_comment")
            .as_deref(),
        Some("")
    );

    // Direct multi-line 4chan X filter rule editing via declarative TextArea in `chan:filters`
    let _ = app.perform_plugin_settings_text_area_action(
        CHAN_PLUGIN_ID,
        "chan_filter_comment",
        Action::Edit(Edit::Paste(std::sync::Arc::new(
            "# comment header\n/spam/i; boards:g;".to_string(),
        ))),
    );
    let _ = app.perform_plugin_settings_text_area_action(
        CHAN_PLUGIN_ID,
        "chan_filter_comment",
        Action::Move(Motion::DocumentEnd),
    );
    let _ = app.perform_plugin_settings_text_area_action(
        CHAN_PLUGIN_ID,
        "chan_filter_comment",
        Action::Edit(Edit::Enter),
    );
    let _ = app.perform_plugin_settings_text_area_action(
        CHAN_PLUGIN_ID,
        "chan_filter_comment",
        Action::Edit(Edit::Paste(std::sync::Arc::new("/raid/i;".to_string()))),
    );
    assert_eq!(
        app.chan().settings.post_filters.get("comment").map(String::as_str),
        Some("# comment header\n/spam/i; boards:g;\n/raid/i;")
    );
    assert_eq!(app.chan().compiled_filters.len(), 2);

    // Toggle line_index 1 (`/spam/i; boards:g;`) from structured rule list while keeping `# comment header`
    let _ = app.send(Message::Settings(SettingsMessage::ToggleFilterLine {
        category: "comment".to_string(),
        line_index: 1,
        enabled: false,
    }));
    assert_eq!(
        app.router()
            .plugin_settings_text_area_text(CHAN_PLUGIN_ID, "chan_filter_comment")
            .as_deref(),
        Some("# comment header\n# /spam/i; boards:g;\n/raid/i;")
    );
    assert_eq!(app.chan().compiled_filters.len(), 1);

    // Clear category programmatically -> internal TextArea buffer re-syncs to empty string
    let _ = app.send(Message::Settings(SettingsMessage::ClearFilterCategory(
        "comment".to_string(),
    )));
    assert_eq!(
        app.router()
            .plugin_settings_text_area_text(CHAN_PLUGIN_ID, "chan_filter_comment")
            .as_deref(),
        Some("")
    );
    assert_eq!(app.chan().compiled_filters.len(), 0);

    // 3b. Customizable Archive Naming Templates in `chan:storage` live reconciliation + reset
    let _ = app.send(Message::Settings(
        SettingsMessage::ArchiveThreadFolderTemplateChanged(
            "{site}/{board}/{thread}-{title}".to_string(),
        ),
    ));
    let _ = app.send(Message::Settings(
        SettingsMessage::ArchiveMediaFilenameTemplateChanged("{post}_{orig}".to_string()),
    ));
    assert!(
        app.chan()
            .settings_state
            .is_archive_naming_config_dirty(&app.chan().settings)
    );
    let _ = app.send(Message::Settings(SettingsMessage::SaveArchiveNamingConfig));
    assert_eq!(
        app.chan()
            .repo
            .archive_naming_config()
            .effective_thread_folder_template(),
        "{site}/{board}/{thread}-{title}"
    );
    assert_eq!(
        app.chan()
            .repo
            .archive_naming_config()
            .effective_media_filename_template(),
        "{post}_{orig}"
    );
    let _ = app.send(Message::Settings(SettingsMessage::ResetArchiveNamingConfig));
    assert_eq!(
        app.chan()
            .repo
            .archive_naming_config()
            .effective_thread_folder_template(),
        "{site}/{board}/{YYYY-MM}/{thread}"
    );
    assert_eq!(
        app.chan()
            .repo
            .archive_naming_config()
            .effective_media_filename_template(),
        "{tim}"
    );

    // 4. Sandboxed PathRow Browse… triggers FileDialogRequest and resolves cleanly without changing path
    let storage_before = app.chan().settings.storage_directory.clone();
    let _ = app.trigger_plugin_settings_path_browse(
        CHAN_PLUGIN_ID,
        "storage",
        "Archives & Database Directory",
    );
    assert_eq!(app.chan().settings.storage_directory, storage_before);

    let shots_before = app.chan().settings.screenshots_directory.clone();
    let _ = app.trigger_plugin_settings_path_browse(
        CHAN_PLUGIN_ID,
        "screenshots",
        "Screenshots Directory",
    );
    assert_eq!(app.chan().settings.screenshots_directory, shots_before);
}

#[tokio::test]
async fn test_iced_external_archives_and_network_settings_section_renders_and_mutates_rate_limiter_live() {
    use iced::Size;
    use iced::advanced::Widget as _;
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::tree::Tree;
    use scry_runtime::PluginCore as _;

    let renderer = <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("tiny-skia"))
        .await
        .expect("headless renderer");

    let mut app = create_test_app();

    let sections = app.chan().settings_sections();
    assert_eq!(
        sections
            .iter()
            .map(|s| (s.id.as_str(), s.label.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("general", "Reading"),
            ("auth", "Session & Auth"),
            ("storage", "Archiving & Storage"),
            ("external_archives", "External Archives"),
            ("filters", "Filters"),
        ],
        "ChanPlugin must register aligned section labels while preserving stable section IDs"
    );

    let _ = app.open_settings(Some("chan:external_archives"));
    let settings_wid = app.settings_window_id().expect("settings window id");
    {
        let mut win_el = app.view_window(settings_wid);
        let mut win_tree = Tree::empty();
        win_tree.diff(&mut win_el);
        win_el.layout(
            &mut win_tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(960.0, 720.0)),
        );
        assert!(win_tree.size.width > 400.0 && win_tree.size.height > 200.0);
    }

    let _ = app.send(Message::Settings(SettingsMessage::ToggleEnforceRateLimits));
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: SettingsNumericField::ChanApiMinIntervalMs,
        value: "750".to_string(),
    }));
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: SettingsNumericField::ChanMediaMaxConcurrent,
        value: "9".to_string(),
    }));
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: SettingsNumericField::ArchiveApiMinIntervalMs,
        value: "1800".to_string(),
    }));
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: SettingsNumericField::ArchiveMediaMaxConcurrent,
        value: "5".to_string(),
    }));

    assert!(!app.chan().settings.enforce_rate_limits);
    assert_eq!(app.chan().settings.chan_api_min_interval_ms, 750);
    assert_eq!(app.chan().settings.chan_media_max_concurrent, 9);
    assert_eq!(app.chan().settings.archive_api_min_interval_ms, 1800);
    assert_eq!(app.chan().settings.archive_media_max_concurrent, 5);
    assert_eq!(
        app.chan().repo.rate_limit_config(),
        app.chan().settings.rate_limit_config(),
        "ChanClient rate limiter must reflect live Settings mutations in Iced shell"
    );

    // Re-layout scry://settings tab after mutations
    let _ = app.open_settings_tab(Some("chan:external_archives"));
    {
        let mut tab_el = app.view();
        let mut tab_tree = Tree::empty();
        tab_tree.diff(&mut tab_el);
        tab_el.layout(
            &mut tab_tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(960.0, 720.0)),
        );
        assert!(tab_tree.size.width > 400.0 && tab_tree.size.height > 200.0);
    }
}

#[tokio::test]
async fn test_iced_multi_site_registry_responsive_layout_and_crud_workflow() {
    use std::collections::HashMap;

    use iced::Size;
    use iced::advanced::Widget as _;
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::tree::Tree;
    use scry_iced::DARK_PALETTE;
    use scry_iced::settings_form::render_settings_section_spec;
    use scry_plugin_chan::model::api::{ChanDialect, SiteId};
    use scry_plugin_chan::model::settings::{
        AppSettings, ChanSettingsState, ScreenshotStorageMode, chan_settings_section_spec,
    };

    let renderer = <iced::Renderer as Headless>::new(renderer::Settings::default(), Some("tiny-skia"))
        .await
        .expect("headless renderer");

    // 1. Responsive layout pass at 380px & 760px across all 6 ChanSettingsSections
    let default_storage = std::path::PathBuf::from("/tmp/scry-chan-test-default/archives");
    let default_screenshots = std::path::PathBuf::from("/tmp/scry-chan-test-default/screenshots");
    let mut settings = AppSettings::default();
    settings.post_filters.insert(
        "comment".to_string(),
        "/spoiler/i; boards:g,v; stub;\n# disabled: /spam/i;\n".to_string(),
    );
    let mut state = ChanSettingsState::new(&settings);
    state.filter_draft_error = Some("Invalid filter regex: unclosed character class".to_string());
    let text_areas: HashMap<String, (String, iced::widget::text_editor::Content)> = HashMap::new();
    let fallback_editor = iced::widget::text_editor::Content::new();

    for storage_mode in [
        ScreenshotStorageMode::HardPath,
        ScreenshotStorageMode::RelativeToData,
    ] {
        settings.screenshot_storage_mode = storage_mode;
        for detail_w in [380.0_f32, 760.0_f32] {
            for section_id in [
                "general",
                "auth",
                "storage",
                "external_archives",
                "screenshots",
                "filters",
            ] {
                let spec = chan_settings_section_spec(
                    section_id,
                    &state,
                    &settings,
                    &default_storage,
                    &default_screenshots,
                );
                let mut root = render_settings_section_spec(
                    spec,
                    &text_areas,
                    &fallback_editor,
                    Size::new(detail_w, 640.0),
                    &DARK_PALETTE,
                );
                let mut tree = Tree::empty();
                tree.diff(&mut root);
                let limits = layout::Limits::new(Size::ZERO, Size::new(detail_w, f32::INFINITY));
                root.layout(&mut tree, &renderer, &limits);
                assert!(
                    tree.size.width <= detail_w + 0.5
                        && tree.size.height.is_finite()
                        && tree.size.height > 0.0,
                    "Plugin section '{section_id}' ({storage_mode:?}) at width {detail_w} overflowed: {:?}",
                    tree.size
                );
            }
        }
    }

    // 2. End-to-end Iced shell multi-site inspection, default_site switch, endpoint edit/reset, and custom site add/delete
    let mut app = create_test_app();
    let _ = app.open_settings(Some("chan:general"));
    let settings_wid = app.settings_window_id().expect("settings wid");

    // Inspect 8chan.moe, edit API base, save, then reset back to https://8chan.moe
    for msg in [
        SettingsMessage::SelectSite(SiteId::eight_chan_moe()),
        SettingsMessage::SiteApiBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SaveSiteConfig,
        SettingsMessage::SetDefaultSite(SiteId::eight_chan_moe()),
    ] {
        let _ = app.send(Message::Settings(msg));
    }
    assert_eq!(
        app.chan().settings.site_registry.default_site,
        SiteId::eight_chan_moe()
    );
    assert_eq!(app.chan().settings.default_site_config().api_base, "http://127.0.0.1:9");
    assert_eq!(app.chan().repo.site().api_base, "http://127.0.0.1:9");

    let _ = app.send(Message::Settings(SettingsMessage::ResetSiteConfig));
    assert_eq!(
        app.chan().settings.default_site_config().api_base,
        "https://8chan.moe"
    );

    // Add custom site, set as default, lay out SettingsWindow + scry://settings, then delete -> falls back to 4chan
    for msg in [
        SettingsMessage::NewSiteIdChanged("iced-custom".to_string()),
        SettingsMessage::NewSiteNameChanged("Iced Custom".to_string()),
        SettingsMessage::NewSiteDialectSelected(ChanDialect::LynxChan),
        SettingsMessage::NewSiteApiBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::AddCustomSite,
        SettingsMessage::SetDefaultSite(SiteId::parse("iced-custom").unwrap()),
    ] {
        let _ = app.send(Message::Settings(msg));
    }
    assert_eq!(app.chan().settings.site_registry.default_site, "iced-custom");

    let _ = app.open_settings_tab(Some("chan:general"));
    for mut el in [app.view_window(settings_wid), app.view()] {
        let mut tree = Tree::empty();
        tree.diff(&mut el);
        el.layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(960.0, 720.0)),
        );
        assert!(tree.size.width > 400.0 && tree.size.height > 200.0);
    }

    let _ = app.send(Message::Settings(SettingsMessage::DeleteSelectedCustomSite));
    assert!(app.chan().settings.site_registry.get("iced-custom").is_none());
    assert_eq!(
        app.chan().settings.site_registry.default_site,
        SiteId::four_chan()
    );
}




