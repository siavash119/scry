mod common;
use common::create_test_app;

use rschan::gui::app::Message;
use rschan::gui::components::board_view::BoardMessage;
use rschan::gui::components::sidebar::{RschanSidebarAction, SidebarMessage};
use rschan::gui::components::thread_view::ThreadViewMode;
use rschan::gui::components::PostStreamMessage;
use rschan::model::command::{parse_key_command, AppCommand};
use rschan::model::settings::AppSettings;
use rschan::model::tab::{ChanRoute, ChanTabKindExt, ChanTabTreeExt, TabKind, TabTree};
use iced::keyboard::key::{Code, Named};
use iced::keyboard::{Key, Modifiers};

#[test]
fn test_iced_app_search_filter_and_view_mode_toggle() {
    let mut app = create_test_app();
    let active_id = app.tab_tree.active_tab_id.unwrap();

    let _ = app.update(Message::Board(BoardMessage::FilterChanged("linux".to_string())));
    assert_eq!(app.tab_states[&active_id].search_filter, "linux");

    let _ = app.update(Message::PostStream(PostStreamMessage::FilterChanged("rust".to_string())));
    assert_eq!(app.tab_states[&active_id].search_filter, "rust");

    let _ = app.update(Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::Gallery)));
    assert_eq!(app.tab_states[&active_id].view_mode, ThreadViewMode::Gallery);

    let _ = app.update(Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::ImagesOnly)));
    assert_eq!(app.tab_states[&active_id].view_mode, ThreadViewMode::ImagesOnly);
}

#[test]
fn test_auto_thread_updater_toggle() {
    let mut app = create_test_app();
    let initial_setting = app.settings.auto_update_threads;

    let _ = app.update(Message::PostStream(PostStreamMessage::ToggleAutoUpdate));
    assert_eq!(app.settings.auto_update_threads, !initial_setting);

    let _ = app.update(Message::PostStream(PostStreamMessage::ToggleAutoUpdate));
    assert_eq!(app.settings.auto_update_threads, initial_setting);
}

#[test]
fn test_keyboard_command_shortcuts_all_functional() {
    use rschan::gui::app::key_press_input_from_iced;
    let empty_mod = Modifiers::empty();
    let ctrl_mod = Modifiers::CTRL;

    // Search and filter keybinds
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("/".into()), &Code::Slash, &empty_mod), false),
        Some(AppCommand::OpenSearch)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("f".into()), &Code::KeyF, &ctrl_mod), false),
        Some(AppCommand::FocusFilterInput)
    );

    // Vim navigation
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("j".into()), &Code::KeyJ, &empty_mod), false),
        Some(AppCommand::NavigateNext)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("k".into()), &Code::KeyK, &empty_mod), false),
        Some(AppCommand::NavigatePrev)
    );

    // Media controls
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character(" ".into()), &Code::Space, &empty_mod), false),
        Some(AppCommand::ToggleVideoPlayback)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("m".into()), &Code::KeyM, &empty_mod), false),
        Some(AppCommand::ToggleVideoMute)
    );

    // Tab renaming
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Named(Named::F2), &Code::F2, &empty_mod), false),
        Some(AppCommand::RenameActiveTab)
    );
}

#[test]
fn test_keyboard_commands_dispatch_in_iced_app() {
    let mut app = create_test_app();

    // 1. New Tab command (Ctrl+t)
    let _ = app.update(Message::CommandTriggered(AppCommand::NewTab));
    assert_eq!(app.tab_tree.nodes.len(), 2);

    // 2. Tab Navigation commands (Ctrl+Tab, Ctrl+Shift+Tab)
    let _ = app.update(Message::CommandTriggered(AppCommand::SelectNextTab));
    let _ = app.update(Message::CommandTriggered(AppCommand::SelectPrevTab));

    // 3. View toggling (i, v)
    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleImagesOnly));
    let active_id = app.tab_tree.active_tab_id.unwrap();
    assert_eq!(app.tab_states[&active_id].view_mode, ThreadViewMode::ImagesOnly);

    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleGallery));
    assert_eq!(app.tab_states[&active_id].view_mode, ThreadViewMode::Gallery);

    // 4. Sidebar toggle (Ctrl+b)
    let initial_sidebar = app.sidebar_visible;
    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleSidebar));
    assert_eq!(app.sidebar_visible, !initial_sidebar);

    // 5. Font scaling (Ctrl+=, Ctrl+-)
    let _ = app.update(Message::CommandTriggered(AppCommand::IncreaseFontSize));
    assert_eq!(app.settings.post_font_scale, 1.1);
    let _ = app.update(Message::CommandTriggered(AppCommand::ResetFontSize));
    assert_eq!(app.settings.post_font_scale, 1.0);

    // 5b. Focus filter posts input (Ctrl+f)
    app.is_search_open = true;
    let _ = app.update(Message::CommandTriggered(AppCommand::FocusFilterInput));
    assert!(!app.is_search_open, "Focusing filter posts input must close in-page search bar");

    // 6. Media expansion toggle (e, E)
    let _ = app.update(Message::PostStream(PostStreamMessage::ToggleExpandMedia(vec![999])));
    assert!(app.tab_states[&active_id].expanded_media.contains(&vec![999]));
    let _ = app.update(Message::PostStream(PostStreamMessage::ToggleExpandMedia(vec![999])));
    assert!(!app.tab_states[&active_id].expanded_media.contains(&vec![999]));

    // 7. Vim navigation (j, k, g, G) on board view
    let board_tab_id = app.tab_tree.root_tabs[0];
    app.tab_tree.select_tab(board_tab_id);
    app.tab_states.entry(board_tab_id).or_default().board_data = Some(rschan::model::api::index::IndexPage {
        threads: vec![
            rschan::model::api::index::PageThread { posts: vec![] },
            rschan::model::api::index::PageThread { posts: vec![] },
            rschan::model::api::index::PageThread { posts: vec![] },
        ],
    });

    assert_eq!(app.tab_states[&board_tab_id].focused_idx, 0);
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateNext));
    assert_eq!(app.tab_states[&board_tab_id].focused_idx, 1);
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateNext));
    assert_eq!(app.tab_states[&board_tab_id].focused_idx, 2);
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigatePrev));
    assert_eq!(app.tab_states[&board_tab_id].focused_idx, 1);
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateBottom));
    assert_eq!(app.tab_states[&board_tab_id].focused_idx, 2);
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateTop));
    assert_eq!(app.tab_states[&board_tab_id].focused_idx, 0);
}

#[test]
fn test_settings_save_and_reload() {
    let temp_dir = rschan::model::settings::TestSandbox::new("settings_reload");
    let config_file = temp_dir.join("settings.json");

    let settings = AppSettings {
        post_font_scale: 1.35,
        ..Default::default()
    };
    settings.save_to(&config_file).unwrap();

    let loaded = AppSettings::load_from(&config_file).unwrap();
    assert_eq!(loaded.post_font_scale, 1.35);
}

#[test]
fn test_jk_navigation_skips_hidden_posts_when_filtering_images_only() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // Thread structure:
    // Post 0: OP with image
    // Post 1: Text-only (no file)
    // Post 2: Text-only (no file)
    // Post 3: Reply with image
    // Post 4: Text-only (no file)
    // Post 5: Reply with image
    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post { no: 100, tim: Some(100), ext: Some(".jpg".to_string()), ..Default::default() },
            rschan::model::api::post::Post { no: 101, com: Some("Text 1".to_string()), ..Default::default() },
            rschan::model::api::post::Post { no: 102, com: Some("Text 2".to_string()), ..Default::default() },
            rschan::model::api::post::Post { no: 103, tim: Some(103), ext: Some(".png".to_string()), ..Default::default() },
            rschan::model::api::post::Post { no: 104, com: Some("Text 3".to_string()), ..Default::default() },
            rschan::model::api::post::Post { no: 105, tim: Some(105), ext: Some(".gif".to_string()), ..Default::default() },
        ],
    };

    app.tab_states.entry(t1).or_default().thread_data = Some(thread);
    app.tab_states.entry(t1).or_default().focused_idx = 0;

    // Toggle Images Only view mode
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleImagesOnly));
    assert_eq!(app.tab_states[&t1].view_mode, rschan::gui::components::thread_view::ThreadViewMode::ImagesOnly);

    // Press 'j' (NavigateNext): must skip post 1 and 2, jumping straight to visible post 3!
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    assert_eq!(app.tab_states[&t1].focused_idx, 3, "j must skip text posts and land on next image post (idx 3)");

    // Press 'j' again: must skip post 4, jumping straight to visible post 5!
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    assert_eq!(app.tab_states[&t1].focused_idx, 5, "j must skip text post and land on next image post (idx 5)");

    // Press 'k' (NavigatePrev): must skip post 4, jumping straight back to visible post 3!
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigatePrev));
    assert_eq!(app.tab_states[&t1].focused_idx, 3, "k must skip text post and land on previous image post (idx 3)");

    // Press 'k' again: jumps back to visible post 0!
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigatePrev));
    assert_eq!(app.tab_states[&t1].focused_idx, 0, "k must land on image post 0");
}

#[test]
fn test_in_page_bottom_search_bar_flow() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post {
                no: 100,
                resto: 0,
                sub: Some("Rust Programming".to_string()),
                com: Some("Hello World from post one".to_string()),
                name: "Anonymous".to_string(),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 101,
                resto: 100,
                com: Some("Learning Python today".to_string()),
                name: "Dev".to_string(),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 102,
                resto: 100,
                com: Some("RUST is very fast and safe".to_string()),
                name: "Ferris".to_string(),
                ..Default::default()
            },
        ],
    };
    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread);
    state.ensure_comment_contents();
    state.focused_idx = 0;

    // 1. Initially bottom search bar is closed
    assert!(!app.is_search_open);

    // 2. Pressing '/' opens bottom search bar and focuses input
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSearch));
    assert!(app.is_search_open);

    // 3. Typing in search bar does NOT filter posts; searches among visible posts (case-insensitive & regex supported)
    let _ = app.update(Message::SearchBar(rschan::gui::components::search_bar::SearchBarMessage::QueryChanged(
        "rust".to_string(),
    )));
    assert_eq!(app.tab_states[&t1].in_page_search_query, "rust");

    // All 3 posts remain visible in thread view
    let matches = app.tab_states[&t1].matching_visible_post_indices("g", &[]);
    assert_eq!(matches, vec![0, 2]); // Post 100 ("Rust Programming") and Post 102 ("RUST is very fast")

    // 4. Test regex support (e.g. `\d+`)
    let _ = app.update(Message::SearchBar(rschan::gui::components::search_bar::SearchBarMessage::QueryChanged(
        r"post \w+".to_string(),
    )));
    let regex_matches = app.tab_states[&t1].matching_visible_post_indices("g", &[]);
    assert_eq!(regex_matches, vec![0]); // Matches "post one"

    // 5. Back to "rust"
    let _ = app.update(Message::SearchBar(rschan::gui::components::search_bar::SearchBarMessage::QueryChanged(
        "rust".to_string(),
    )));

    // 6. Hitting 'Enter' (SearchBarMessage::Submit) navigates to first match relative to currently selected post,
    // puts focus onto the view (exits search text input), and keeps search bottom bar visible!
    app.tab_states.get_mut(&t1).unwrap().focused_idx = 0;
    let _ = app.update(Message::SearchBar(rschan::gui::components::search_bar::SearchBarMessage::Submit));
    assert_eq!(app.tab_states[&t1].focused_idx, 2);
    assert!(app.is_search_open, "Search bottom bar must remain visible after hitting Enter");

    // Next again wraps around to 0
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::FindNext));
    assert_eq!(app.tab_states[&t1].focused_idx, 0);

    // Pressing 'N' (FindPrev) goes backward to 2
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::FindPrev));
    assert_eq!(app.tab_states[&t1].focused_idx, 2);

    // 7. Enable "highlight matches"
    assert!(!app.tab_states[&t1].in_page_search_highlight);
    let _ = app.update(Message::SearchBar(rschan::gui::components::search_bar::SearchBarMessage::ToggleHighlight));
    assert!(app.tab_states[&t1].in_page_search_highlight);

    // Set scroll position before closing
    app.tab_states.get_mut(&t1).unwrap().scroll_y = 150.0;
    let scroll_before = app.tab_states[&t1].scroll_y;

    // Render view with search bar and match highlights
    let _ = app.view();

    // 8. Pressing 'esc' hides the bottom bar, removes highlighting of matches, and does NOT change scroll position
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::CloseOverlay));
    assert!(!app.is_search_open, "Search bar must be hidden on Esc");
    assert!(
        !app.tab_states[&t1].in_page_search_highlight,
        "Match highlighting must be removed on Esc"
    );
    assert_eq!(
        app.tab_states[&t1].scroll_y, scroll_before,
        "Esc must not change scroll position"
    );

    // Render view confirms normal clean view without bottom bar and with scroll preserved
    let _ = app.view();
    assert_eq!(app.tab_states[&t1].scroll_y, scroll_before);
}

#[test]
fn test_search_on_board_view() {
    let mut app = create_test_app();

    let b1 = app.tab_tree.add_tab(
        None,
        "/g/ - Board".to_string(),
        TabKind::board("g".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(b1);

    let index_page = rschan::model::api::index::IndexPage {
        threads: vec![
            rschan::model::api::index::PageThread {
                posts: vec![rschan::model::api::post::Post {
                    no: 500,
                    resto: 0,
                    sub: Some("ThinkPad General".to_string()),
                    com: Some("Discuss best laptops".to_string()),
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
            },
            rschan::model::api::index::PageThread {
                posts: vec![rschan::model::api::post::Post {
                    no: 600,
                    resto: 0,
                    sub: Some("Daily Programming Thread".to_string()),
                    com: Some("What are you building in Rust?".to_string()),
                    name: "Dev".to_string(),
                    ..Default::default()
                }],
            },
            rschan::model::api::index::PageThread {
                posts: vec![
                    rschan::model::api::post::Post {
                        no: 700,
                        resto: 0,
                        sub: Some("Linux Desktop Setup".to_string()),
                        com: Some("Show your rice".to_string()),
                        name: "Anon".to_string(),
                        ..Default::default()
                    },
                    rschan::model::api::post::Post {
                        no: 701,
                        resto: 700,
                        com: Some("I use a custom thinkpad kernel".to_string()),
                        name: "Hacker".to_string(),
                        ..Default::default()
                    },
                ],
            },
        ],
    };

    let state = app.tab_states.entry(b1).or_default();
    state.board_data = Some(index_page);
    state.focused_idx = 0;

    // 1. Press '/' to open in-page search on board view
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSearch));
    assert!(app.is_search_open);

    // 2. Type regex query: "thinkpad" (case-insensitive) matches thread 0 (OP sub) and thread 2 (reply com)
    let _ = app.update(Message::SearchBar(rschan::gui::components::search_bar::SearchBarMessage::QueryChanged(
        "thinkpad".to_string(),
    )));
    let matches = app.tab_states[&b1].matching_visible_post_indices("g", &[]);
    assert_eq!(matches, vec![0, 2], "Search on board view must find matches in OP and replies");

    // 3. Press Enter (Submit) navigates to first match relative to focused_idx 0 -> 2
    let _ = app.update(Message::SearchBar(rschan::gui::components::search_bar::SearchBarMessage::Submit));
    assert_eq!(app.tab_states[&b1].focused_idx, 2);
    assert!(app.is_search_open);

    // 4. Press 'n' (FindNext) wraps back to 0
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::FindNext));
    assert_eq!(app.tab_states[&b1].focused_idx, 0);

    // 5. Press 'N' (FindPrev) navigates back to 2
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::FindPrev));
    assert_eq!(app.tab_states[&b1].focused_idx, 2);

    // 6. Toggle highlight matches on board view
    let _ = app.update(Message::SearchBar(rschan::gui::components::search_bar::SearchBarMessage::ToggleHighlight));
    assert!(app.tab_states[&b1].in_page_search_highlight);

    // 7. Render view with search bar and match badges on board view
    let _ = app.view();

    // 8. Press 'esc' closes search bar and clears highlights
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::CloseOverlay));
    assert!(!app.is_search_open);
    assert!(!app.tab_states[&b1].in_page_search_highlight);

    let _ = app.view();
}

#[test]
fn test_arrows_and_page_up_down_scroll_view_not_change_tabs() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    let _t2 = app.tab_tree.add_tab(
        None,
        "/v/ - #20".to_string(),
        TabKind::thread("v".to_string(), 20, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // Initial state: t1 is active, scroll_y is 100.0
    app.tab_states.entry(t1).or_default().scroll_y = 100.0;

    // 1. Pressing Down Arrow (ScrollViewDown) scrolls view down and does NOT change tabs
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ScrollViewDown));
    assert_eq!(app.tab_tree.active_tab_id, Some(t1), "Down Arrow must not change tab");
    assert_eq!(app.tab_states[&t1].scroll_y, 180.0, "Down Arrow must scroll view down");

    // 2. Pressing Up Arrow (ScrollViewUp) scrolls view up and does NOT change tabs
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ScrollViewUp));
    assert_eq!(app.tab_tree.active_tab_id, Some(t1), "Up Arrow must not change tab");
    assert_eq!(app.tab_states[&t1].scroll_y, 100.0, "Up Arrow must scroll view up");

    // 3. Pressing Page Down (ScrollViewPageDown) scrolls by page and does NOT change tabs
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ScrollViewPageDown));
    assert_eq!(app.tab_tree.active_tab_id, Some(t1), "Page Down must not change tab");
    assert!(app.tab_states[&t1].scroll_y > 100.0, "Page Down must scroll view down");

    // 4. Pressing Page Up (ScrollViewPageUp) scrolls by page up and does NOT change tabs
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ScrollViewPageUp));
    assert_eq!(app.tab_tree.active_tab_id, Some(t1), "Page Up must not change tab");

    // 5. Verify keyboard parsing: ArrowUp / ArrowDown / PageUp / PageDown parse to scroll commands
    use iced::keyboard::key::{Code, Named};
    use iced::keyboard::{Key, Modifiers};
    use rschan::gui::app::key_press_input_from_iced;
    use rschan::model::command::{parse_key_command, AppCommand};

    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Named(Named::ArrowDown), &Code::ArrowDown, &Modifiers::empty()), false),
        Some(AppCommand::ScrollViewDown)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Named(Named::ArrowUp), &Code::ArrowUp, &Modifiers::empty()), false),
        Some(AppCommand::ScrollViewUp)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Named(Named::PageDown), &Code::PageDown, &Modifiers::empty()), false),
        Some(AppCommand::ScrollViewPageDown)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("d".into()), &Code::KeyD, &Modifiers::CTRL), false),
        Some(AppCommand::ScrollViewPageDown)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Named(Named::PageUp), &Code::PageUp, &Modifiers::empty()), false),
        Some(AppCommand::ScrollViewPageUp)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("u".into()), &Code::KeyU, &Modifiers::CTRL), false),
        Some(AppCommand::ScrollViewPageUp)
    );

    // 6. Ctrl+Tab still cycles tabs
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Named(Named::Tab), &Code::Tab, &Modifiers::CTRL), false),
        Some(AppCommand::SelectNextTab)
    );
}

#[test]
fn test_post_font_scaling_keybinds_and_view_rendering() {
    use rschan::model::command::AppCommand;
    use rschan::model::api::post::Post;
    use rschan::model::api::Thread;

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - 100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = Thread {
        posts: vec![
            Post {
                no: 100,
                resto: 0,
                name: "Anonymous".to_string(),
                sub: Some("Test Subject".to_string()),
                com: Some("Font scaling test comment\n>greentext line\n>>100".to_string()),
                ..Default::default()
            },
        ],
    };

    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread);
    state.ensure_comment_contents();

    // 1. Initial scale is 1.0
    assert_eq!(app.settings.post_font_scale, 1.0);
    let _ = app.view();

    // 2. Increase font scale via keybind (AppCommand::IncreaseFontSize)
    let _ = app.update(Message::CommandTriggered(AppCommand::IncreaseFontSize));
    assert_eq!(app.settings.post_font_scale, 1.1);
    let _ = app.view();

    // 3. Increase font scale further
    let _ = app.update(Message::CommandTriggered(AppCommand::IncreaseFontSize));
    let _ = app.update(Message::CommandTriggered(AppCommand::IncreaseFontSize));
    let _ = app.update(Message::CommandTriggered(AppCommand::IncreaseFontSize));
    let _ = app.update(Message::CommandTriggered(AppCommand::IncreaseFontSize));
    assert_eq!(app.settings.post_font_scale, 1.5);
    let _ = app.view();

    // 4. Decrease font scale via keybind (AppCommand::DecreaseFontSize)
    let _ = app.update(Message::CommandTriggered(AppCommand::DecreaseFontSize));
    assert_eq!(app.settings.post_font_scale, 1.4);
    let _ = app.view();

    // 5. Reset font scale via keybind (AppCommand::ResetFontSize)
    let _ = app.update(Message::CommandTriggered(AppCommand::ResetFontSize));
    assert_eq!(app.settings.post_font_scale, 1.0);
    let _ = app.view();

    // 6. Test font scaling messages from Settings UI
    use rschan::gui::components::settings_modal::SettingsMessage;
    let _ = app.update(Message::Settings(SettingsMessage::IncreaseFontSize));
    assert_eq!(app.settings.post_font_scale, 1.1);
    let _ = app.update(Message::Settings(SettingsMessage::DecreaseFontSize));
    assert_eq!(app.settings.post_font_scale, 1.0);
    let _ = app.update(Message::Settings(SettingsMessage::DecreaseFontSize));
    assert_eq!(app.settings.post_font_scale, 0.9);
    let _ = app.update(Message::Settings(SettingsMessage::ResetFontSize));
    assert_eq!(app.settings.post_font_scale, 1.0);
}

#[test]
fn test_ui_settings_modal_keybind_updates_in_app() {
    use iced::keyboard::key::{Code, Named};
    use iced::keyboard::{Key, Modifiers};
    use rschan::gui::components::settings_modal::SettingsMessage;
    use rschan::model::api::post::Post;
    use rschan::model::api::Thread;

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - Thread 100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = Thread {
        posts: vec![
            Post { no: 100, resto: 0, ..Default::default() },
            Post { no: 101, resto: 100, ..Default::default() },
            Post { no: 102, resto: 100, ..Default::default() },
        ],
    };

    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread);
    state.focused_idx = 0;

    // 1. Open settings modal and render view
    let _ = app.update(Message::Settings(SettingsMessage::Open));
    assert!(app.settings_modal.is_open);
    let _ = app.view();

    // 2. Typing commas works without being stripped in input state
    let _ = app.update(Message::Settings(SettingsMessage::UpdateActionKeybinds {
        action: "navigate_next".to_string(),
        keys_str: "Ctrl+j,".to_string(),
    }));
    assert_eq!(
        app.settings_modal.keybind_inputs.get("navigate_next").map(|s| s.as_str()),
        Some("Ctrl+j,"),
        "Comma in progress must not be stripped from UI text input"
    );

    // 3. User finishes typing "Ctrl+j, Down":
    let _ = app.update(Message::Settings(SettingsMessage::UpdateActionKeybinds {
        action: "navigate_next".to_string(),
        keys_str: "Ctrl+j, Down".to_string(),
    }));
    assert_eq!(
        app.settings.keybinds.get("navigate_next"),
        Some(&vec!["Ctrl+j".to_string(), "Down".to_string()])
    );

    // Close settings modal
    let _ = app.update(Message::Settings(SettingsMessage::Close));
    assert!(!app.settings_modal.is_open);

    // 4. Default key 'j' must NOT work anymore because navigate_next was rebound to "Ctrl+j, Down"
    let _ = app.update(Message::KeyPressed {
        key: Key::Character("j".into()),
        code: Code::KeyJ,
        modifiers: Modifiers::empty(),
        is_input_focused: false,
    });
    assert_eq!(app.tab_states[&t1].focused_idx, 0, "Old default 'j' must NOT navigate next when rebound");

    // 5. New keybind 'Ctrl+j' works and navigates to post 1
    let _ = app.update(Message::KeyPressed {
        key: Key::Character("j".into()),
        code: Code::KeyJ,
        modifiers: Modifiers::CTRL,
        is_input_focused: false,
    });
    assert_eq!(app.tab_states[&t1].focused_idx, 1, "'Ctrl+j' must trigger navigate_next");

    // 6. Second keybind "Down" ALSO works and navigates to post 2
    let _ = app.update(Message::KeyPressed {
        key: Key::Named(Named::ArrowDown),
        code: Code::ArrowDown,
        modifiers: Modifiers::empty(),
        is_input_focused: false,
    });
    assert_eq!(app.tab_states[&t1].focused_idx, 2, "Second keybind 'Down' must ALSO trigger navigate_next");

    // 7. Reset keybinds to defaults restores 'j' and scopes status message to Keybinds tab
    let _ = app.update(Message::Settings(SettingsMessage::TabSelected(
        rschan::gui::app::SettingsTab::Keybinds,
    )));
    let _ = app.update(Message::Settings(SettingsMessage::ResetKeybindsToDefault));
    assert_eq!(
        app.settings.keybinds.get("navigate_next"),
        Some(&vec!["j".to_string()])
    );
    assert_eq!(
        app.settings_modal
            .status_for_tab(rschan::gui::app::SettingsTab::Keybinds),
        Some("✓ Keybindings reset to defaults")
    );
    assert_eq!(
        app.settings_modal
            .status_for_tab(rschan::gui::app::SettingsTab::Auth),
        None
    );
    let _ = app.update(Message::Settings(SettingsMessage::TabSelected(
        rschan::gui::app::SettingsTab::Auth,
    )));
    assert_eq!(app.settings_modal.status_message, None);

    // 8. Custom keybindings for images only and gallery mode in thread view
    let _ = app.update(Message::Settings(SettingsMessage::UpdateActionKeybinds {
        action: "toggle_images_only".to_string(),
        keys_str: "Ctrl+i, y".to_string(),
    }));
    let _ = app.update(Message::Settings(SettingsMessage::UpdateActionKeybinds {
        action: "toggle_gallery".to_string(),
        keys_str: "Ctrl+g, g".to_string(),
    }));

    // Pressing 'y' toggles images only mode
    assert_eq!(app.tab_states[&t1].view_mode, rschan::gui::components::thread_view::ThreadViewMode::All);
    let _ = app.update(Message::KeyPressed {
        key: Key::Character("y".into()),
        code: Code::KeyY,
        modifiers: Modifiers::empty(),
        is_input_focused: false,
    });
    assert_eq!(app.tab_states[&t1].view_mode, rschan::gui::components::thread_view::ThreadViewMode::ImagesOnly);

    // Pressing 'Ctrl+g' toggles gallery mode
    let _ = app.update(Message::KeyPressed {
        key: Key::Character("g".into()),
        code: Code::KeyG,
        modifiers: Modifiers::CTRL,
        is_input_focused: false,
    });
    assert_eq!(app.tab_states[&t1].view_mode, rschan::gui::components::thread_view::ThreadViewMode::Gallery);

    // Old default 'i' must NOT toggle images only when rebound
    let _ = app.update(Message::KeyPressed {
        key: Key::Character("i".into()),
        code: Code::KeyI,
        modifiers: Modifiers::empty(),
        is_input_focused: false,
    });
    assert_eq!(app.tab_states[&t1].view_mode, rschan::gui::components::thread_view::ThreadViewMode::Gallery);
}

#[test]
fn test_refactored_toolbar_builder() {
    use rschan::gui::components::toolbar::{
        toolbar_button, toolbar_button_style, toolbar_disabled_button_style,
        toolbar_refresh_button, toolbar_toggle_button, toolbar_toggle_button_style, Toolbar,
    };
    use rschan::gui::theme::{DARK_PALETTE, LIGHT_PALETTE};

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
    let btn_idle: iced::Element<TestMsg> = toolbar_refresh_button(false, &DARK_PALETTE, TestMsg::Refresh);
    let btn_refreshing: iced::Element<TestMsg> = toolbar_refresh_button(true, &DARK_PALETTE, TestMsg::Refresh);
    let _ = btn_idle;
    let _ = btn_refreshing;

    // 3. Test standalone helper constructors
    let btn_regular: iced::Element<TestMsg> = toolbar_button("Click", &DARK_PALETTE, TestMsg::Action);
    let btn_active: iced::Element<TestMsg> = toolbar_toggle_button("Active", true, &DARK_PALETTE, TestMsg::Toggle);
    let btn_inactive: iced::Element<TestMsg> = toolbar_toggle_button("Inactive", false, &DARK_PALETTE, TestMsg::Toggle);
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
        let toggle_active = toolbar_toggle_button_style(palette, true, iced::widget::button::Status::Active);
        assert_eq!(toggle_active.background, Some(palette.accent.into()));
        assert_eq!(toggle_active.text_color, palette.text_primary);
        assert_eq!(toggle_active.border.color, palette.accent);

        let toggle_active_hover = toolbar_toggle_button_style(palette, true, iced::widget::button::Status::Hovered);
        assert_eq!(toggle_active_hover.background, Some(palette.accent_hover.into()));
        assert_eq!(toggle_active_hover.border.color, palette.accent_hover);

        // Toggle button style (inactive)
        let toggle_inactive = toolbar_toggle_button_style(palette, false, iced::widget::button::Status::Active);
        assert_eq!(toggle_inactive.background, Some(palette.bg_card.into()));
        assert_eq!(toggle_inactive.text_color, palette.text_secondary);
        assert_eq!(toggle_inactive.border.color, palette.border_color);

        let toggle_inactive_hover = toolbar_toggle_button_style(palette, false, iced::widget::button::Status::Hovered);
        assert_eq!(toggle_inactive_hover.background, Some(palette.bg_card_hover.into()));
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
    use rschan::gui::theme::{
        color_to_hex, hex_to_color, CustomColorsExt, DARK_PALETTE, LIGHT_PALETTE,
    };
    use rschan::model::settings::{AppSettings, CustomColors};

    // 1. Default settings resolves to DARK_PALETTE
    let mut settings = AppSettings::default();
    assert_eq!(settings.theme, "dark");
    assert_eq!(settings.resolve_palette(), DARK_PALETTE);

    // 2. Setting theme to "light" resolves to LIGHT_PALETTE
    settings.theme = "light".to_string();
    assert_eq!(settings.resolve_palette(), LIGHT_PALETTE);

    // 3. Hex parsing helpers
    let red_color = hex_to_color("#ff0000").expect("Valid hex");
    assert_eq!(color_to_hex(red_color), "#ff0000");

    // 4. Custom colors resolution
    settings.theme = "custom".to_string();
    let mut custom = CustomColors::from_palette(&DARK_PALETTE);
    custom.bg_base = "#123456".to_string();
    custom.accent = "#abcdef".to_string();
    settings.custom_colors = Some(custom);

    let resolved = settings.resolve_palette();
    assert_eq!(color_to_hex(resolved.bg_base), "#123456");
    assert_eq!(color_to_hex(resolved.accent), "#abcdef");
    assert_eq!(resolved.text_primary, DARK_PALETTE.text_primary);
}

#[test]
fn test_app_theme_switching_lifecycle() {
    use rschan::gui::app::Message;
    use rschan::gui::components::settings_modal::SettingsMessage;
    use rschan::gui::theme::{DARK_PALETTE, LIGHT_PALETTE};

    let mut app = create_test_app();
    assert_eq!(app.active_palette, DARK_PALETTE);

    // Switch to Light
    let _ = app.update(Message::Settings(SettingsMessage::ThemeSelected("light".to_string())));
    assert_eq!(app.settings.theme, "light");
    assert_eq!(app.active_palette, LIGHT_PALETTE);

    // Switch to Custom
    let _ = app.update(Message::Settings(SettingsMessage::ThemeSelected("custom".to_string())));
    assert_eq!(app.settings.theme, "custom");
    assert!(app.settings.custom_colors.is_some());

    // Modify a custom color
    let _ = app.update(Message::Settings(SettingsMessage::CustomColorInputChanged {
        field: "bg_base".to_string(),
        value: "#990000".to_string(),
    }));

    assert_eq!(
        app.settings.custom_colors.as_ref().unwrap().bg_base,
        "#990000"
    );
    assert_eq!(
        rschan::gui::theme::color_to_hex(app.active_palette.bg_base),
        "#990000"
    );

    // View renders cleanly with custom theme
    let _ = app.view();

    // Restore dark theme
    let _ = app.update(Message::Settings(SettingsMessage::ThemeSelected("dark".to_string())));
    assert_eq!(app.settings.theme, "dark");
}

#[test]
fn test_4chan_x_post_filters_integration() {
    use rschan::gui::components::settings_modal::SettingsMessage;
    let mut app = create_test_app();

    // 1. Add a 4chan X filter for comments on /g/
    let _ = app.update(Message::Settings(SettingsMessage::UpdatePostFilter {
        category: "comment".to_string(),
        filter_text: "/bitcoin|crypto/i; boards:g;".to_string(),
    }));

    assert_eq!(app.compiled_filters.len(), 1);

    let post_crypto = rschan::model::api::post::Post {
        no: 101,
        resto: 100,
        com: Some("Check out this new crypto token!".to_string()),
        ..Default::default()
    };

    let post_normal = rschan::model::api::post::Post {
        no: 102,
        resto: 100,
        com: Some("Normal discussion post".to_string()),
        ..Default::default()
    };

    // On /g/, crypto post should be hidden
    assert!(!rschan::gui::app::is_post_visible(
        &post_crypto,
        "g",
        rschan::gui::components::thread_view::ThreadViewMode::All,
        "",
        &app.compiled_filters,
    ));

    // Normal post is visible
    assert!(rschan::gui::app::is_post_visible(
        &post_normal,
        "g",
        rschan::gui::components::thread_view::ThreadViewMode::All,
        "",
        &app.compiled_filters,
    ));

    // On /biz/, crypto post is visible (because boards:g was specified)
    assert!(rschan::gui::app::is_post_visible(
        &post_crypto,
        "biz",
        rschan::gui::components::thread_view::ThreadViewMode::All,
        "",
        &app.compiled_filters,
    ));

    // 2. Add an op:only filter
    let _ = app.update(Message::Settings(SettingsMessage::UpdatePostFilter {
        category: "subject".to_string(),
        filter_text: "/general/i; op:only;".to_string(),
    }));

    let op_general = rschan::model::api::post::Post {
        no: 200,
        resto: 0,
        sub: Some("/v/ general".to_string()),
        ..Default::default()
    };

    let reply_general = rschan::model::api::post::Post {
        no: 201,
        resto: 200,
        sub: Some("/v/ general".to_string()),
        ..Default::default()
    };

    // OP matching /general/ is hidden
    assert!(!rschan::gui::app::is_post_visible(
        &op_general,
        "v",
        rschan::gui::components::thread_view::ThreadViewMode::All,
        "",
        &app.compiled_filters,
    ));

    // Reply matching /general/ is NOT hidden (op:only was specified)
    assert!(rschan::gui::app::is_post_visible(
        &reply_general,
        "v",
        rschan::gui::components::thread_view::ThreadViewMode::All,
        "",
        &app.compiled_filters,
    ));

    // 3. String matching for Unique ID
    let _ = app.update(Message::Settings(SettingsMessage::UpdatePostFilter {
        category: "id".to_string(),
        filter_text: "TrollId123; boards:pol;".to_string(),
    }));

    let post_troll = rschan::model::api::post::Post {
        no: 300,
        resto: 0,
        id: Some("TrollId123".to_string()),
        ..Default::default()
    };

    assert!(!rschan::gui::app::is_post_visible(
        &post_troll,
        "pol",
        rschan::gui::components::thread_view::ThreadViewMode::All,
        "",
        &app.compiled_filters,
    ));

    // Verify settings modal view renders cleanly with filter inputs
    app.settings_modal.is_open = true;
    let _ = app.view();
}

#[test]
fn test_settings_filter_tab_and_category_dropdown_navigation() {
    use rschan::gui::components::settings_modal::SettingsMessage;
    let mut app = create_test_app();
    app.settings_modal.is_open = true;

    // 1. Switch to Filters tab
    let _ = app.update(Message::Settings(SettingsMessage::TabSelected(rschan::gui::app::SettingsTab::Filters)));
    assert_eq!(app.settings_modal.active_tab, rschan::gui::app::SettingsTab::Filters);

    // 2. Select a category from the dropdown (e.g. "subject")
    let _ = app.update(Message::Settings(SettingsMessage::FilterCategorySelected("subject".to_string())));
    assert_eq!(app.settings_modal.active_filter_category, "subject");

    // 3. Enter multiple lines of filter rules (processed line-by-line)
    let multiline_rules = r#"
# General game threads filter
/general/i; boards:v,vg; op:only;
# Discussion threads
/hiring/i; boards:g;
"#;
    let _ = app.update(Message::Settings(SettingsMessage::UpdatePostFilter {
        category: "subject".to_string(),
        filter_text: multiline_rules.to_string(),
    }));

    // Both rules should be compiled line-by-line (comments ignored)
    assert_eq!(app.compiled_filters.len(), 2);

    let op_v = rschan::model::api::post::Post {
        no: 100,
        resto: 0,
        sub: Some("Indie Games General".to_string()),
        ..Default::default()
    };
    assert!(!rschan::gui::app::is_post_visible(
        &op_v,
        "v",
        rschan::gui::components::thread_view::ThreadViewMode::All,
        "",
        &app.compiled_filters,
    ));

    // Verify modal view renders without panic across all settings tabs
    for tab in [
        rschan::gui::app::SettingsTab::General,
        rschan::gui::app::SettingsTab::Auth,
        rschan::gui::app::SettingsTab::Storage,
        rschan::gui::app::SettingsTab::Theme,
        rschan::gui::app::SettingsTab::Keybinds,
        rschan::gui::app::SettingsTab::Filters,
    ] {
        let _ = app.update(Message::Settings(SettingsMessage::TabSelected(tab)));
        let _ = app.view();
    }

    // 4. Clear filter category and verify active rules are removed
    let _ = app.update(Message::Settings(SettingsMessage::ClearFilterCategory(
        "subject".to_string(),
    )));
    assert_eq!(app.compiled_filters.len(), 0);
    assert_eq!(
        app.settings_modal
            .status_for_tab(rschan::gui::app::SettingsTab::Filters),
        Some("✓ Cleared filter rules for 'subject'")
    );

    // 5. Verify Keybinds search filter and single-action reset
    let _ = app.update(Message::Settings(SettingsMessage::TabSelected(
        rschan::gui::app::SettingsTab::Keybinds,
    )));
    let _ = app.update(Message::Settings(SettingsMessage::KeybindSearchChanged(
        "screenshot".to_string(),
    )));
    assert_eq!(app.settings_modal.keybind_search_input, "screenshot");
    let _ = app.view();

    let _ = app.update(Message::Settings(SettingsMessage::UpdateActionKeybinds {
        action: "screenshot_thread".to_string(),
        keys_str: "Alt+Shift+s".to_string(),
    }));
    assert_eq!(
        app.settings.keybinds.get("screenshot_thread"),
        Some(&vec!["Alt+Shift+s".to_string()])
    );
    let _ = app.update(Message::Settings(SettingsMessage::ResetSingleActionKeybind(
        "screenshot_thread".to_string(),
    )));
    assert_eq!(
        app.settings.keybinds.get("screenshot_thread"),
        Some(&vec!["Ctrl+Shift+s".to_string()])
    );

    // 6. Verify Posting Defaults auto-save immediately on input change
    let _ = app.update(Message::Settings(SettingsMessage::DefaultNameChanged(
        "TripUser#pass".to_string(),
    )));
    assert_eq!(app.settings.default_post_name, "TripUser#pass");
    let _ = app.update(Message::Settings(SettingsMessage::DeletionPasswordChanged(
        "secret123".to_string(),
    )));
    assert_eq!(app.settings.deletion_password, "secret123");
}

#[test]
fn test_jk_navigation_skips_posts_filtered_by_user_settings() {
    use rschan::gui::components::settings_modal::SettingsMessage;
    let mut app = create_test_app();

    // 1. Thread tab on /g/
    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // 5 posts:
    // 0: OP ("Linux thread")
    // 1: Reply ("crypto spam") -> FILTERED
    // 2: Reply ("regular comment")
    // 3: Reply ("bitcoin scam") -> FILTERED
    // 4: Reply ("useful linux tip")
    let posts = vec![
        rschan::model::api::post::Post { no: 100, resto: 0, sub: Some("Linux thread".to_string()), com: Some("Welcome".to_string()), name: "Anon".to_string(), ..Default::default() },
        rschan::model::api::post::Post { no: 101, resto: 100, com: Some("crypto spam here".to_string()), name: "Anon".to_string(), ..Default::default() },
        rschan::model::api::post::Post { no: 102, resto: 100, com: Some("regular comment".to_string()), name: "Anon".to_string(), ..Default::default() },
        rschan::model::api::post::Post { no: 103, resto: 100, com: Some("buy bitcoin scam".to_string()), name: "Anon".to_string(), ..Default::default() },
        rschan::model::api::post::Post { no: 104, resto: 100, com: Some("useful linux tip".to_string()), name: "Anon".to_string(), ..Default::default() },
    ];

    let _ = app.update(Message::ThreadLoaded {
        tab_id: t1,
        result: Ok(rschan::model::api::Thread { posts }),
    });

    // 2. Add 4chan X filter for crypto / bitcoin
    let _ = app.update(Message::Settings(SettingsMessage::UpdatePostFilter {
        category: "comment".to_string(),
        filter_text: "/crypto|bitcoin/i; boards:g;".to_string(),
    }));

    // Initial focused post is 0
    assert_eq!(app.tab_states[&t1].focused_idx, 0);

    // 3. Press 'j' (NavigateNext): skips post 1 and lands directly on post 2!
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    assert_eq!(app.tab_states[&t1].focused_idx, 2, "Pressing 'j' must skip filtered post 1 and select post 2");

    // 4. Press 'j' (NavigateNext): skips post 3 and lands directly on post 4!
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    assert_eq!(app.tab_states[&t1].focused_idx, 4, "Pressing 'j' must skip filtered post 3 and select post 4");

    // 5. Press 'k' (NavigatePrev): skips post 3 and lands back on post 2!
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigatePrev));
    assert_eq!(app.tab_states[&t1].focused_idx, 2, "Pressing 'k' must skip filtered post 3 and select post 2");

    // 6. Press 'k' (NavigatePrev): skips post 1 and lands back on post 0!
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigatePrev));
    assert_eq!(app.tab_states[&t1].focused_idx, 0, "Pressing 'k' must skip filtered post 1 and select post 0");
}

#[test]
fn test_refresh_board_with_first_post_filtered_selects_first_visible_thread() {
    let mut app = create_test_app();

    let board_tab = app.tab_tree.add_tab(
        None,
        "/g/ - Board Index".to_string(),
        TabKind::View(ChanRoute::Board {
            board_code: "g".to_string(),
            page: 1,
            site: "4chan".to_string(),
        }),
    );
    app.tab_tree.select_tab(board_tab);

    let index_data = rschan::model::api::index::IndexPage {
        threads: vec![
            rschan::model::api::index::PageThread {
                posts: vec![rschan::model::api::post::Post {
                    no: 105076684,
                    resto: 0,
                    sub: Some("OP 1".to_string()),
                    com: Some("First post on board".to_string()),
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
            },
            rschan::model::api::index::PageThread {
                posts: vec![rschan::model::api::post::Post {
                    no: 105076685,
                    resto: 0,
                    sub: Some("OP 2".to_string()),
                    com: Some("Second post on board".to_string()),
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
            },
            rschan::model::api::index::PageThread {
                posts: vec![rschan::model::api::post::Post {
                    no: 105076686,
                    resto: 0,
                    sub: Some("OP 3".to_string()),
                    com: Some("Third post on board".to_string()),
                    name: "Anonymous".to_string(),
                    ..Default::default()
                }],
            },
        ],
    };

    // 1. Filter the first post by post number (/105076684/)
    use rschan::gui::components::settings_modal::SettingsMessage;
    let _ = app.update(Message::Settings(SettingsMessage::UpdatePostFilter {
        category: "postid".to_string(),
        filter_text: "/105076684/; boards:g;".to_string(),
    }));

    // 2. Load board index with the filtered thread 0
    let _ = app.update(Message::BoardLoaded {
        tab_id: board_tab,
        result: Ok(index_data.clone()),
    });

    // Thread 0 is filtered out, so the first visible thread (index 1) must be selected!
    assert_eq!(
        app.tab_states[&board_tab].focused_idx,
        1,
        "Filtered thread 0 must not be selected; index 1 must be selected"
    );

    // 3. Refreshing the board index view must preserve or select the first visible thread (index 1)
    let _ = app.update(Message::Board(BoardMessage::Refresh));
    let _ = app.update(Message::BoardLoaded {
        tab_id: board_tab,
        result: Ok(index_data),
    });

    assert_eq!(
        app.tab_states[&board_tab].focused_idx,
        1,
        "Refreshing board index page must not select filtered thread 0; index 1 must be selected"
    );

    // 4. Pressing OpenSelected must open thread 1 (#105076685), NOT the filtered thread 0
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSelected));
    let new_active_tab = app.tab_tree.get_active_tab().unwrap();
    if let TabKind::View(ChanRoute::Thread { thread_no, .. }) = &new_active_tab.kind {
        assert_eq!(*thread_no, 105076685, "OpenSelected must open the first visible thread");
    } else {
        panic!("Expected active tab to be the opened thread");
    }
}

#[test]
fn test_regex_filtering_across_views() {
    use rschan::gui::app::state::{is_catalog_thread_visible, is_post_visible, is_thread_visible, matches_filter};
    use rschan::model::api::catalog::CatalogThread;
    use rschan::model::api::post::Post;
    use rschan::model::api::index::PageThread;
    use rschan::gui::components::thread_view::ThreadViewMode;

    // 1. matches_filter unit validation:
    // Regex alternation
    assert!(matches_filter("rust|python", &["I love Rust programming", "other"]));
    assert!(matches_filter("rust|python", &["I love Python programming", "other"]));
    assert!(!matches_filter("rust|python", &["I love JavaScript", "other"]));

    // Regex case-insensitivity
    assert!(matches_filter("^rUsT", &["rust is fast"]));

    // Regex digits pattern
    assert!(matches_filter(r"#\d{3,5}", &["Post #1234 in thread"]));
    assert!(!matches_filter(r"#\d{5}", &["Post #1234 in thread"]));

    // Graceful fallback on invalid regex (e.g. unclosed bracket)
    assert!(matches_filter("[incomplete", &["This has [incomplete bracket"]));
    assert!(!matches_filter("[incomplete", &["This does not match"]));

    // 2. Thread / Container Post Visibility:
    let post = Post {
        no: 5001,
        com: Some("Discussing kernel memory safety in Rust".to_string()),
        sub: Some("Linux 6.12 Announcement".to_string()),
        name: "Linus".to_string(),
        ..Default::default()
    };

    assert!(is_post_visible(&post, "g", ThreadViewMode::All, r"kernel\s+memory", &[]));
    assert!(is_post_visible(&post, "g", ThreadViewMode::All, r"\b6\.\d+\b", &[]));
    assert!(is_post_visible(&post, "g", ThreadViewMode::All, r"linus|greg", &[]));
    assert!(!is_post_visible(&post, "g", ThreadViewMode::All, r"windows|bsd", &[]));

    // 3. Board Index Thread Visibility:
    let page_thread = PageThread {
        posts: vec![post.clone()],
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
    assert!(is_catalog_thread_visible(&cat_thread, "g", r"memory.*rust", &[]));
    assert!(!is_catalog_thread_visible(&cat_thread, "g", r"cpp.*legacy", &[]));

    // 5. Archive Record Visibility:
    let record = rschan::model::db::ArchivedThreadRecord {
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
    };
    let no_str = record.thread_no.to_string();
    assert!(matches_filter(r"linux|unix", &[
        &record.board,
        &no_str,
        record.subject.as_deref().unwrap_or_default(),
        record.comment.as_deref().unwrap_or_default(),
        record.author.as_deref().unwrap_or_default(),
    ]));
    assert!(!matches_filter(r"solaris|aix", &[
        &record.board,
        &no_str,
        record.subject.as_deref().unwrap_or_default(),
        record.comment.as_deref().unwrap_or_default(),
        record.author.as_deref().unwrap_or_default(),
    ]));
}

#[test]
fn test_text_input_fields_theme_styling() {
    use rschan::gui::theme::{text_input_style, DARK_PALETTE, LIGHT_PALETTE};
    use iced::widget::text_input::Status;
    use iced::Background;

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

    // Open settings and switch to Storage tab
    use rschan::gui::components::settings_modal::SettingsMessage;
    let _ = app.update(Message::Settings(SettingsMessage::Open));
    let _ = app.update(Message::Settings(SettingsMessage::TabSelected(rschan::gui::app::SettingsTab::Storage)));
    let _ = app.view();

    // Switch theme to Light and verify inputs render cleanly
    let _ = app.update(Message::Settings(SettingsMessage::ThemeSelected("light".to_string())));
    assert_eq!(app.settings.theme, "light");
    let _ = app.view();

    // Restore dark theme
    let _ = app.update(Message::Settings(SettingsMessage::ThemeSelected("dark".to_string())));
    assert_eq!(app.settings.theme, "dark");
}

#[test]
fn test_auto_archiving_and_loading_local_files() {
    use rschan::model::archive_store::ArchiveStore;

    let mut app = create_test_app();
    let temp_dir = app.settings.storage_directory.clone();
    let store = ArchiveStore::new(&temp_dir);

    // 1. Manually write an archived thread file
    let sample_thread_json = r#"{"posts":[{"no":888999,"time":1600000000,"name":"Anonymous","sub":"Local Archived Subject","com":"This is a saved thread."}]}"#;
    store.save_thread_json("g", 888999, sample_thread_json);

    // Verify it is on disk
    let loaded_content = store.load_thread_json("g", 888999).expect("Should load archived thread");
    assert!(loaded_content.contains("Local Archived Subject"));

    // 2. Open thread in App: because network will fail for dummy 888999, it automatically falls back to local archive!
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged("g/888999".to_string())));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    let active = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active.title, "/g/ - #888999");

    // 3. Verify list_archived_threads sees the thread
    let archived = store.list_archived_threads();
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].thread_no, 888999);
    assert_eq!(archived[0].board, "g");
    assert_eq!(archived[0].title, "Local Archived Subject");
}

#[test]
fn test_active_target_archive_dir_resolution() {
    use rschan::model::tab::TabKind;

    let mut app = create_test_app();
    let base_storage = app.settings.storage_directory.clone();

    // 1. Thread tab active: resolves to canonical {storage_dir}/{board}/{YYYY-MM}/{thread_no} folder
    let thread_tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - #110111460".to_string(),
        TabKind::thread("g".to_string(), 110111460, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(thread_tab_id);

    let thread_dir = app.active_target_archive_dir();
    assert_eq!(thread_dir, base_storage.join("g").join("2024-10").join("110111460"));

    // 2. Thread tab with slash-padded board code: /vt/
    let vt_thread_tab_id = app.tab_tree.add_tab(
        None,
        "/vt/ - #55555".to_string(),
        TabKind::thread("/vt/".to_string(), 55555, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(vt_thread_tab_id);
    assert_eq!(app.active_target_archive_dir(), base_storage.join("vt").join("2024-10").join("55555"));

    // 3. Board tab active: resolves to board archive folder
    let board_tab_id = app.tab_tree.add_tab(
        None,
        "/v/ - Board".to_string(),
        TabKind::board("v".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(board_tab_id);
    assert_eq!(app.active_target_archive_dir(), base_storage.join("v"));

    // 4. Blank tab or root tab: falls back to base storage directory
    let blank_tab_id = app.tab_tree.add_tab(
        None,
        "New Tab".to_string(),
        TabKind::Blank,
    );
    app.tab_tree.select_tab(blank_tab_id);
    assert_eq!(app.active_target_archive_dir(), base_storage);
}

#[test]
fn test_archive_view_rendering_and_filtering() {
    let mut app = create_test_app();
    let tab_id = app.tab_tree.add_tab(
        None,
        "Local Archive".to_string(),
        TabKind::View(ChanRoute::Archive { board_code: None }),
    );
    app.tab_tree.select_tab(tab_id);

    let records = vec![
        rschan::model::db::ArchivedThreadRecord {
            board: "g".to_string(),
            thread_no: 1111,
            op_time: 1700000000,
            last_modified: 1700001000,
            subject: Some("Daily Programming".to_string()),
            comment: Some("Welcome to the thread\nLine 2 of comment\n>greentext line".to_string()),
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
        },
        rschan::model::db::ArchivedThreadRecord {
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
        },
    ];

    let _ = app.update(Message::ArchiveThreadsLoaded {
        tab_id,
        result: Ok((records, vec!["g".to_string(), "v".to_string()])),
    });

    // Verify view renders with loaded threads
    let _view = app.view();
    drop(_view);

    // Verify filter changed
    use rschan::gui::components::archive_view::ArchiveMessage;
    let _ = app.update(Message::Archive(ArchiveMessage::FilterChanged("Retro".to_string())));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.search_filter, "Retro");

    // Verify toggle expand media
    let _ = app.update(Message::Archive(ArchiveMessage::ToggleExpandMedia(1111)));
    let state2 = app.tab_states.get(&tab_id).unwrap();
    assert!(state2.expanded_media.contains(&vec![1111]));

    let _ = app.update(Message::Archive(ArchiveMessage::ToggleExpandMedia(1111)));
    let state3 = app.tab_states.get(&tab_id).unwrap();
    assert!(!state3.expanded_media.contains(&vec![1111]));

    // Verify ToggleFullMediaOnly filters to only fully archived threads
    let _ = app.update(Message::Archive(ArchiveMessage::ToggleFullMediaOnly));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert!(state.archive_full_media_only);

    let _view_full = app.view();
    drop(_view_full);

    let _ = app.update(Message::Archive(ArchiveMessage::ToggleFullMediaOnly));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert!(!state.archive_full_media_only);
}

#[test]
fn test_archive_view_in_page_search_and_keyboard_expansion() {
    let mut app = create_test_app();
    let tab_id = app.tab_tree.add_tab(
        None,
        "Local Archive".to_string(),
        TabKind::View(ChanRoute::Archive { board_code: None }),
    );
    app.tab_tree.select_tab(tab_id);

    let records = vec![
        rschan::model::db::ArchivedThreadRecord {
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
        },
        rschan::model::db::ArchivedThreadRecord {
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
        },
    ];

    let _ = app.update(Message::ArchiveThreadsLoaded {
        tab_id,
        result: Ok((records, vec!["g".to_string(), "v".to_string()])),
    });

    // 1. In-page search via bottom search bar ('/')
    use rschan::gui::components::search_bar::SearchBarMessage;
    use rschan::model::command::AppCommand;

    let _ = app.update(Message::CommandTriggered(AppCommand::OpenSearch));
    assert!(app.is_search_open);

    let _ = app.update(Message::SearchBar(SearchBarMessage::QueryChanged("frameworks".to_string())));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.in_page_search_query, "frameworks");

    let matches = state.matching_visible_post_indices("", &app.compiled_filters);
    assert_eq!(matches, vec![0]);

    // View should render with highlight matches and match tags
    let _view = app.view();
    drop(_view);

    // Navigate to next search match ('n')
    let _ = app.update(Message::CommandTriggered(AppCommand::FindNext));
    assert_eq!(app.tab_states.get(&tab_id).unwrap().focused_idx, 0);

    // 2. Keyboard toggle expand media ('e')
    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleInlineExpand));
    let state_exp = app.tab_states.get(&tab_id).unwrap();
    assert!(state_exp.expanded_media.contains(&vec![3001]));

    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleInlineExpand));
    let state_unexp = app.tab_states.get(&tab_id).unwrap();
    assert!(!state_unexp.expanded_media.contains(&vec![3001]));
}

#[test]
fn test_archive_view_delete_thread_and_files() {
    let mut app = create_test_app();
    let temp_dir = app.settings.storage_directory.clone();
    let _ = std::fs::create_dir_all(&temp_dir);

    let thread_dir = temp_dir.join("g").join("2024-05").join("8888");
    std::fs::create_dir_all(&thread_dir).unwrap();
    std::fs::write(thread_dir.join("thread.json"), r#"{"posts":[{"no":8888,"time":1715000000,"name":"Anon","com":"Test"}]}"#).unwrap();

    // Upsert into db
    let db = rschan::model::db::ArchiveDatabase::open_or_create(&temp_dir).unwrap();
    let record = rschan::model::db::ArchivedThreadRecord {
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
        folder_path: "g/2024-05/8888".to_string(),
        has_thumbnail: false,
        has_original_media: false,
        is_fully_archived: false,
        scanned_at: 1715000000,
    };
    db.upsert_thread(&record).unwrap();
    drop(db);

    let tab_id = app.tab_tree.add_tab(
        None,
        "Local Archive".to_string(),
        TabKind::View(ChanRoute::Archive { board_code: None }),
    );
    app.tab_tree.select_tab(tab_id);
    app.tab_states.entry(tab_id).or_default().archive_threads = Some(vec![record]);

    assert!(thread_dir.exists());

    // Dispatch DeleteThread
    use rschan::gui::components::archive_view::ArchiveMessage;
    let _ = app.update(Message::Archive(ArchiveMessage::DeleteThread {
        board_code: "g".to_string(),
        thread_no: 8888,
    }));

    // Verify folder deleted from disk
    assert!(!thread_dir.exists());

    // Verify record deleted from database
    let db2 = rschan::model::db::ArchiveDatabase::open_or_create(&temp_dir).unwrap();
    assert!(db2.get_thread("g", 8888).unwrap().is_none());

    // Verify thread removed from active tab state
    let state = app.tab_states.get(&tab_id).unwrap();
    assert!(state.archive_threads.as_ref().unwrap().is_empty());
}

#[test]
fn test_archive_url_shorthand_and_navbar_routing() {
    let mut app = create_test_app();

    // 1. URL bar shorthand "archive"
    use rschan::gui::components::sidebar::SidebarMessage;
    app.sidebar_url_input = "archive".to_string();
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    let active = app.tab_tree.get_active_tab().unwrap();
    assert!(matches!(active.kind, TabKind::View(ChanRoute::Archive { board_code: None })));

    // 2. URL bar shorthand "/g/archive"
    app.sidebar_url_input = "/g/archive".to_string();
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    let active2 = app.tab_tree.get_active_tab().unwrap();
    assert!(matches!(&active2.kind, TabKind::View(ChanRoute::Archive { board_code: Some(b) }) if b == "g"));

    // 3. Navbar OpenArchive message
    let _ = app.update(Message::OpenArchive { board_code: Some("pol".to_string()) });
    let active3 = app.tab_tree.get_active_tab().unwrap();
    assert!(matches!(&active3.kind, TabKind::View(ChanRoute::Archive { board_code: Some(b) }) if b == "pol"));

    // 4. BoardView OpenArchive
    use rschan::gui::components::board_view::BoardMessage;
    let _ = app.update(Message::Board(BoardMessage::OpenArchive("v".to_string())));
    let active4 = app.tab_tree.get_active_tab().unwrap();
    let v_arch_1 = active4.id;
    assert!(matches!(&active4.kind, TabKind::View(ChanRoute::Archive { board_code: Some(b) }) if b == "v"));

    // 5. Duplicate archive view tabs are allowed via OpenArchive and URL bar
    let count_before = app.tab_tree.nodes.len();
    let _ = app.update(Message::Board(BoardMessage::OpenArchive("v".to_string())));
    assert_eq!(app.tab_tree.nodes.len(), count_before + 1);
    let active5 = app.tab_tree.get_active_tab().unwrap();
    assert_ne!(active5.id, v_arch_1);
    assert!(matches!(&active5.kind, TabKind::View(ChanRoute::Archive { board_code: Some(b) }) if b == "v"));

    app.sidebar_url_input = "/g/archive".to_string();
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(app.tab_tree.nodes.len(), count_before + 2);
}

#[test]
fn test_user_settings_storage_directory_workflow() {
    use iced::keyboard::key::Code;
    use iced::keyboard::{Key, Modifiers};
    use rschan::gui::components::settings_modal::SettingsMessage;
    use rschan::gui::components::sidebar::SidebarMessage;
    use rschan::model::command::{parse_key_command, AppCommand};
    use rschan::model::settings::AppSettings;

    // 1. Verify Ctrl+, keybind parses to OpenSettings
    use rschan::gui::app::key_press_input_from_iced;
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character(",".into()), &Code::Comma, &Modifiers::CTRL), false),
        Some(AppCommand::OpenSettings)
    );

    let mut app = create_test_app();
    assert!(!app.settings_modal.is_open);

    // 2. Open settings modal
    let _ = app.update(Message::Settings(SettingsMessage::Open));
    assert!(app.settings_modal.is_open);
    assert_eq!(
        app.settings_modal.storage_input,
        app.settings.storage_directory.to_string_lossy()
    );

    // 3. Render view confirms settings modal mounts cleanly on top of view
    let _ = app.view();

    // 4. Change storage directory input
    let custom_sandbox = rschan::model::settings::TestSandbox::lazy("custom_storage");
    let custom_dir = custom_sandbox.path().to_path_buf();
    let custom_str = custom_dir.to_string_lossy().to_string();

    let _ = app.update(Message::Settings(SettingsMessage::StorageInputChanged(custom_str.clone())));
    assert_eq!(app.settings_modal.storage_input, custom_str);

    // 5. Save storage directory
    let _ = app.update(Message::Settings(SettingsMessage::SaveStorageDirectory));
    assert_eq!(app.settings.storage_directory, custom_dir);
    assert!(app.settings_modal.status_message.as_ref().unwrap().contains("✓ Saved & Active"));
    assert!(std::fs::metadata(&custom_dir).is_ok(), "Directory must be created on disk");

    // 6. Switch to new Storage settings tab
    let _ = app.update(Message::Settings(SettingsMessage::TabSelected(rschan::gui::app::SettingsTab::Storage)));
    assert_eq!(app.settings_modal.active_tab, rschan::gui::app::SettingsTab::Storage);
    let _ = app.view();

    // 6b. Test custom config path workflow
    let custom_cfg_sandbox = rschan::model::settings::TestSandbox::new("custom_cfg");
    let custom_config = custom_cfg_sandbox.join("settings.json");
    let custom_cfg_str = custom_config.to_string_lossy().to_string();
    let _ = app.update(Message::Settings(SettingsMessage::ConfigInputChanged(custom_cfg_str.clone())));
    let _ = app.update(Message::Settings(SettingsMessage::SaveConfigPath));
    assert_eq!(app.settings.config_path, Some(custom_config.clone()));
    assert!(app.settings_modal.status_message.as_ref().unwrap().contains("✓ Config Path Saved"));
    let _ = app.update(Message::Settings(SettingsMessage::ResetConfigPathToDefault));
    assert_eq!(app.settings.config_path, None);
    assert!(app.settings_modal.status_message.as_ref().unwrap().contains("✓ Config Path Reset"));

    // 6c. Test custom session path workflow
    let custom_sess_sandbox = rschan::model::settings::TestSandbox::new("custom_sess");
    let custom_session = custom_sess_sandbox.join("session.json");
    let custom_sess_str = custom_session.to_string_lossy().to_string();
    let _ = app.update(Message::Settings(SettingsMessage::SessionInputChanged(custom_sess_str.clone())));
    let _ = app.update(Message::Settings(SettingsMessage::SaveSessionPath));
    assert_eq!(app.settings.session_path, Some(custom_session.clone()));
    assert!(app.settings_modal.status_message.as_ref().unwrap().contains("✓ Session Path Saved"));
    let _ = app.update(Message::Settings(SettingsMessage::ResetSessionPathToDefault));
    assert_eq!(app.settings.session_path, None);
    assert!(app.settings_modal.status_message.as_ref().unwrap().contains("✓ Session Path Reset"));

    // 6d. Reset storage directory to default
    let default_dir = AppSettings::default_storage_dir();
    let _ = app.update(Message::Settings(SettingsMessage::ResetStorageDirectoryToDefault));
    assert_eq!(app.settings.storage_directory, default_dir);
    assert!(app.settings_modal.status_message.as_ref().unwrap().contains("✓ Reset to Default"));

    // 6e. Test custom screenshots directory & mode workflow
    let custom_shots_sandbox = rschan::model::settings::TestSandbox::lazy("custom_shots");
    let custom_shots_dir = custom_shots_sandbox.path().to_path_buf();
    let custom_shots_str = custom_shots_dir.to_string_lossy().to_string();
    let _ = app.update(Message::Settings(SettingsMessage::ScreenshotsInputChanged(
        custom_shots_str.clone(),
    )));
    assert_eq!(app.settings_modal.screenshots_input, custom_shots_str);
    let _ = app.update(Message::Settings(SettingsMessage::SaveScreenshotsDirectory));
    assert_eq!(app.settings.screenshots_directory, custom_shots_dir);
    assert!(app
        .settings_modal
        .status_message
        .as_ref()
        .unwrap()
        .contains("✓ Screenshots Path Saved"));
    assert!(
        std::fs::metadata(&custom_shots_dir).is_ok(),
        "Screenshots directory must be created on disk"
    );
    let _ = app.update(Message::Settings(
        SettingsMessage::ScreenshotStorageModeSelected(
            rschan::model::settings::ScreenshotStorageMode::RelativeToData,
        ),
    ));
    assert_eq!(
        app.settings.screenshot_storage_mode,
        rschan::model::settings::ScreenshotStorageMode::RelativeToData
    );
    let _ = app.update(Message::Settings(
        SettingsMessage::ResetScreenshotsDirectoryToDefault,
    ));
    assert_eq!(
        app.settings.screenshots_directory,
        AppSettings::default_screenshots_dir()
    );

    // 7. Toggle preferences
    let orig_archive = app.settings.auto_archive;
    let _ = app.update(Message::Settings(SettingsMessage::ToggleAutoArchive));
    assert_eq!(app.settings.auto_archive, !orig_archive);

    let orig_update = app.settings.auto_update_threads;
    let _ = app.update(Message::Settings(SettingsMessage::ToggleAutoUpdate));
    assert_eq!(app.settings.auto_update_threads, !orig_update);

    // 8. Close settings modal via CloseSettings
    let _ = app.update(Message::Settings(SettingsMessage::Close));
    assert!(!app.settings_modal.is_open);

    // 9. Open via SidebarMessage::HeaderAction(RschanSidebarAction::OpenSettings) and dismiss via Esc (CloseOverlay)
    let _ = app.update(Message::Sidebar(SidebarMessage::HeaderAction(
        RschanSidebarAction::OpenSettings,
    )));
    assert!(app.settings_modal.is_open);
    let _ = app.update(Message::CommandTriggered(AppCommand::CloseOverlay));
    assert!(!app.settings_modal.is_open);

    // 10. Open via AppCommand::OpenSettings (Ctrl+,)
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenSettings));
    assert!(app.settings_modal.is_open);
    let _ = app.update(Message::Settings(SettingsMessage::Close));
    assert!(!app.settings_modal.is_open);
}

#[test]
fn test_cargo_test_never_modifies_user_live_config_or_session() {
    let app = create_test_app();
    let config_path = app.settings.config_path.as_ref().expect("Test app must have isolated config path");
    let session_path = app.settings.session_path.as_ref().expect("Test app must have isolated session path");

    // Must be in a temporary directory
    let temp = std::env::temp_dir();
    assert!(config_path.starts_with(&temp), "Config path must reside in temp_dir, not user directory");
    assert!(session_path.starts_with(&temp), "Session path must reside in temp_dir, not user directory");
    assert!(app.settings.storage_directory.starts_with(&temp), "Storage directory must reside in temp_dir");

    // Default paths under test must also be guarded in temp dir
    assert!(AppSettings::settings_file_path().starts_with(&temp));
    assert!(TabTree::session_file_path().starts_with(&temp));
    assert!(AppSettings::default_storage_dir().starts_with(&temp));
}

#[test]
fn test_background_thread_open_and_blink_in_archive_view() {
    let mut app = create_test_app();
    let archive_tab_id = app.tab_tree.add_tab(
        None,
        "Local Archive Explorer".to_string(),
        TabKind::View(ChanRoute::Archive { board_code: None }),
    );
    app.tab_tree.select_tab(archive_tab_id);

    let records = vec![
        rschan::model::db::ArchivedThreadRecord {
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
        },
        rschan::model::db::ArchivedThreadRecord {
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
        },
    ];
    app.tab_states.entry(archive_tab_id).or_default().archive_threads = Some(records);
    app.tab_states.entry(archive_tab_id).or_default().focused_idx = 0;

    // 1. Ctrl+g keybind in archive view: opens thread 3001 in background
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenThreadBackground));
    assert_eq!(app.tab_tree.active_tab_id, Some(archive_tab_id), "Active tab must not change");
    let thread_3001_id = app.tab_tree.nodes.iter().find_map(|(id, node)| match &node.kind {
        TabKind::View(ChanRoute::Thread { thread_no: 3001, .. }) => Some(*id),
        _ => None,
    }).expect("Thread 3001 must be opened as tab");
    assert_eq!(app.tab_tree.nodes.get(&thread_3001_id).unwrap().parent_id, Some(archive_tab_id));

    // Ctrl+g again: thread 3001 is already open -> tab blinks in tree!
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenThreadBackground));
    assert_eq!(app.tab_tree.active_tab_id, Some(archive_tab_id));
    assert!(app.tab_blink.is_some(), "Tab blink must be triggered");
    assert_eq!(app.tab_blink.as_ref().unwrap().tab_id, thread_3001_id);

    // Verify view renders with blinking highlight without panic
    let _view = app.view();
    drop(_view);

    // 2. Middle-click in archive view: opens thread 3002 in background
    app.tab_blink = None;
    let _ = app.update(Message::Archive(rschan::gui::components::archive_view::ArchiveMessage::OpenThreadBackground {
        board_code: "g".to_string(),
        thread_no: 3002,
        title: "/g/ - Thread 3002".to_string(),
    }));
    assert_eq!(app.tab_tree.active_tab_id, Some(archive_tab_id));
    let thread_3002_id = app.tab_tree.nodes.iter().find_map(|(id, node)| match &node.kind {
        TabKind::View(ChanRoute::Thread { thread_no: 3002, .. }) => Some(*id),
        _ => None,
    }).expect("Thread 3002 must be opened");

    // Middle-click again: blinks thread 3002!
    let _ = app.update(Message::Archive(rschan::gui::components::archive_view::ArchiveMessage::OpenThreadBackground {
        board_code: "g".to_string(),
        thread_no: 3002,
        title: "/g/ - Thread 3002".to_string(),
    }));
    assert_eq!(app.tab_blink.as_ref().unwrap().tab_id, thread_3002_id);

    // 3. Ctrl-click in archive view: OpenThread with CTRL modifier opens in background
    app.tab_blink = None;
    app.current_modifiers = iced::keyboard::Modifiers::CTRL;
    let _ = app.update(Message::Archive(rschan::gui::components::archive_view::ArchiveMessage::OpenThread {
        board_code: "g".to_string(),
        thread_no: 3003,
        title: "/g/ - Thread 3003".to_string(),
    }));
    assert_eq!(app.tab_tree.active_tab_id, Some(archive_tab_id));
    let thread_3003_id = app.tab_tree.nodes.iter().find_map(|(id, node)| match &node.kind {
        TabKind::View(ChanRoute::Thread { thread_no: 3003, .. }) => Some(*id),
        _ => None,
    }).expect("Thread 3003 must be opened via Ctrl-click");

    // Ctrl-click again: blinks thread 3003!
    let _ = app.update(Message::Archive(rschan::gui::components::archive_view::ArchiveMessage::OpenThread {
        board_code: "g".to_string(),
        thread_no: 3003,
        title: "/g/ - Thread 3003".to_string(),
    }));
    assert_eq!(app.tab_blink.as_ref().unwrap().tab_id, thread_3003_id);
}

#[test]
fn test_archive_view_configurable_keybinds() {
    let mut app = create_test_app();
    let board_tab_id = app.tab_tree.active_tab_id.unwrap();
    assert!(matches!(app.tab_tree.nodes[&board_tab_id].kind, TabKind::View(ChanRoute::Board { .. })));

    // 1. OpenArchive command opens the local archive tab
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenArchive));
    let archive_id = app.tab_tree.active_tab_id.expect("Must switch to archive tab");
    assert!(matches!(app.tab_tree.nodes[&archive_id].kind, TabKind::View(ChanRoute::Archive { .. })));

    // Initial archive opened from /g/ board has /g/ selected
    let initial_node = app.tab_tree.get_active_tab().unwrap();
    if let TabKind::View(ChanRoute::Archive { board_code }) = &initial_node.kind {
        assert_eq!(board_code.as_deref(), Some("g"), "Archive opened from /g/ should start on /g/");
    } else {
        panic!("Active tab must be Archive");
    }

    // Setup boards in state
    let state = app.tab_states.entry(archive_id).or_default();
    state.archive_boards = vec!["g".to_string(), "v".to_string()];
    state.archive_full_media_only = false;

    // 2. ArchiveToggleFullMedia command toggles full media filter
    let _ = app.update(Message::CommandTriggered(AppCommand::ArchiveToggleFullMedia));
    let state = app.tab_states.get(&archive_id).unwrap();
    assert!(state.archive_full_media_only, "Full media only must be toggled on");

    let _ = app.update(Message::CommandTriggered(AppCommand::ArchiveToggleFullMedia));
    let state = app.tab_states.get(&archive_id).unwrap();
    assert!(!state.archive_full_media_only, "Full media only must be toggled off");

    // 3. ArchiveCycleBoard ('B') expands and focuses the board dropdown selection
    assert!(!state.archive_board_picker_open);
    let _ = app.update(Message::CommandTriggered(AppCommand::ArchiveCycleBoard));
    let state = app.tab_states.get(&archive_id).unwrap();
    assert!(state.archive_board_picker_open, "'B' must expand the board dropdown");
    assert_eq!(state.archive_board_picker_idx, 1, "Should focus currently selected /g/ (index 1)");

    // Navigate to next board in dropdown ('j')
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateNext));
    let state = app.tab_states.get(&archive_id).unwrap();
    assert_eq!(state.archive_board_picker_idx, 2, "'j' should focus /v/ (index 2)");

    // Select focused board ('Enter')
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenSelected));
    let state = app.tab_states.get(&archive_id).unwrap();
    assert!(!state.archive_board_picker_open, "Selecting board must close dropdown");
    let active_node = app.tab_tree.get_active_tab().unwrap();
    if let TabKind::View(ChanRoute::Archive { board_code }) = &active_node.kind {
        assert_eq!(board_code.as_deref(), Some("v"), "Must select /v/");
    } else {
        panic!("Active tab must remain Archive");
    }

    // Expand dropdown again with 'B' and close with Escape
    let _ = app.update(Message::CommandTriggered(AppCommand::ArchiveCycleBoard));
    let state = app.tab_states.get(&archive_id).unwrap();
    assert!(state.archive_board_picker_open);
    let _ = app.update(Message::CommandTriggered(AppCommand::CloseOverlay));
    let state = app.tab_states.get(&archive_id).unwrap();
    assert!(!state.archive_board_picker_open, "Escape must close the board picker dropdown");

    // 4. ArchiveRescan triggers archive rescanning task
    let rescan_task = app.update(Message::CommandTriggered(AppCommand::ArchiveRescan));
    let _ = rescan_task;
}

#[test]
fn test_keyboard_only_mouseless_workflows_and_vim_keybinds() {
    use iced::keyboard::key::{Code, Named};
    use iced::keyboard::{Key, Modifiers};
    use rschan::gui::components::settings_modal::{SettingsMessage, SettingsTab};
    use rschan::model::command::{parse_key_command, AppCommand};
    use rschan::model::db::ArchivedThreadRecord;

    // 1. Verify Vim-aligned default keybindings
    use rschan::gui::app::key_press_input_from_iced;
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("h".into()), &Code::KeyH, &Modifiers::empty()), false),
        Some(AppCommand::CollapseActiveTab)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("l".into()), &Code::KeyL, &Modifiers::empty()), false),
        Some(AppCommand::ExpandActiveTab)
    );
    let alt_shift = Modifiers::ALT | Modifiers::SHIFT;
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("H".into()), &Code::KeyH, &alt_shift), false),
        Some(AppCommand::DecreaseIndent)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("L".into()), &Code::KeyL, &alt_shift), false),
        Some(AppCommand::IncreaseIndent)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("J".into()), &Code::KeyJ, &alt_shift), false),
        Some(AppCommand::MoveTabDown)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("K".into()), &Code::KeyK, &alt_shift), false),
        Some(AppCommand::MoveTabUp)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("x".into()), &Code::KeyX, &Modifiers::empty()), false),
        Some(AppCommand::CloseActiveTab)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("f".into()), &Code::KeyF, &Modifiers::empty()), false),
        Some(AppCommand::FocusFilterInput)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("V".into()), &Code::KeyV, &Modifiers::SHIFT), false),
        Some(AppCommand::ToggleCatalog)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("L".into()), &Code::KeyL, &Modifiers::SHIFT), false),
        Some(AppCommand::NextPage)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Character("H".into()), &Code::KeyH, &Modifiers::SHIFT), false),
        Some(AppCommand::PrevPage)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Named(Named::PageDown), &Code::PageDown, &Modifiers::CTRL), false),
        Some(AppCommand::SelectNextTab)
    );
    assert_eq!(
        parse_key_command(&key_press_input_from_iced(&Key::Named(Named::PageUp), &Code::PageUp, &Modifiers::CTRL), false),
        Some(AppCommand::SelectPrevTab)
    );

    // 2. ToggleCatalog ('V') switches Board <-> Catalog and Thread -> Board
    let mut app = create_test_app();
    let board_tab_id = app.tab_tree.active_tab_id.unwrap();
    assert!(matches!(app.tab_tree.get_active_tab().unwrap().kind, TabKind::View(ChanRoute::Board { .. })));

    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleCatalog));
    assert!(matches!(
        app.tab_tree.get_active_tab().unwrap().kind,
        TabKind::View(ChanRoute::Catalog { ref board_code, .. }) if board_code == "g"
    ));

    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleCatalog));
    assert!(matches!(
        app.tab_tree.get_active_tab().unwrap().kind,
        TabKind::View(ChanRoute::Board { ref board_code, .. }) if board_code == "g"
    ));

    let thread_tab_id = app.tab_tree.add_tab(
        Some(board_tab_id),
        "/g/ - Thread 900".to_string(),
        TabKind::thread("g".to_string(), 900, "Thread 900".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(thread_tab_id);
    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleCatalog));
    assert!(matches!(
        app.tab_tree.get_active_tab().unwrap().kind,
        TabKind::View(ChanRoute::Board { ref board_code, .. }) if board_code == "g"
    ));
    app.tab_tree.select_tab(thread_tab_id);

    // 3. SettingsModal keyboard navigation (Ctrl+Tab, Ctrl+Shift+Tab, Alt+1..6) and background isolation
    let _ = app.update(Message::Settings(SettingsMessage::Open));
    assert!(app.settings_modal.is_open);
    assert_eq!(app.settings_modal.active_tab, SettingsTab::General);

    // Pressing 'x' while SettingsModal is open must NOT close the background tab
    let tab_count_before = app.tab_tree.nodes.len();
    let _ = app.update(Message::KeyPressed {
        key: Key::Character("x".into()),
        code: Code::KeyX,
        modifiers: Modifiers::empty(),
        is_input_focused: false,
    });
    assert_eq!(app.tab_tree.nodes.len(), tab_count_before);

    // Ctrl+Tab cycles Settings tabs forward
    let _ = app.update(Message::KeyPressed {
        key: Key::Named(Named::Tab),
        code: Code::Tab,
        modifiers: Modifiers::CTRL,
        is_input_focused: false,
    });
    assert_eq!(app.settings_modal.active_tab, SettingsTab::Auth);

    // Alt+5 jumps directly to Keybinds tab
    let _ = app.update(Message::KeyPressed {
        key: Key::Character("5".into()),
        code: Code::Digit5,
        modifiers: Modifiers::ALT,
        is_input_focused: false,
    });
    assert_eq!(app.settings_modal.active_tab, SettingsTab::Keybinds);

    // Escape closes SettingsModal
    let _ = app.update(Message::KeyPressed {
        key: Key::Named(Named::Escape),
        code: Code::Escape,
        modifiers: Modifiers::empty(),
        is_input_focused: false,
    });
    assert!(!app.settings_modal.is_open);

    // 4. Quick Reply Alt+s / Alt+p / Alt+f / Alt+i keyboard toggles
    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleQuickReply));
    assert!(app.tab_states[&thread_tab_id].draft.is_open);
    assert!(!app.tab_states[&thread_tab_id].draft.spoiler);
    assert!(!app.tab_states[&thread_tab_id].draft.randomize_filename);
    assert!(app.quick_reply_window.pinned_tab_id.is_none());

    let _ = app.update(Message::KeyPressed {
        key: Key::Character("s".into()),
        code: Code::KeyS,
        modifiers: Modifiers::ALT,
        is_input_focused: true,
    });
    assert!(app.tab_states[&thread_tab_id].draft.options.contains("sage"));

    let _ = app.update(Message::KeyPressed {
        key: Key::Character("p".into()),
        code: Code::KeyP,
        modifiers: Modifiers::ALT,
        is_input_focused: true,
    });
    assert!(app.tab_states[&thread_tab_id].draft.spoiler);

    let _ = app.update(Message::KeyPressed {
        key: Key::Character("f".into()),
        code: Code::KeyF,
        modifiers: Modifiers::ALT,
        is_input_focused: true,
    });
    assert!(app.tab_states[&thread_tab_id].draft.randomize_filename);

    let _ = app.update(Message::KeyPressed {
        key: Key::Character("i".into()),
        code: Code::KeyI,
        modifiers: Modifiers::ALT,
        is_input_focused: true,
    });
    assert_eq!(app.quick_reply_window.pinned_tab_id, Some(thread_tab_id));

    // Close Quick Reply
    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleQuickReply));
    assert!(!app.tab_states[&thread_tab_id].draft.is_open);

    // 5. DeleteSelectedPost ('D' / 'Delete') in ArchiveView deletes the focused archived thread
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenArchive));
    let archive_id = app.tab_tree.active_tab_id.unwrap();
    app.tab_states.entry(archive_id).or_default().archive_threads = Some(vec![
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
        },
    ]);
    app.tab_states.entry(archive_id).or_default().focused_idx = 0;

    let _ = app.update(Message::CommandTriggered(AppCommand::DeleteSelectedPost));
    let remaining = app.tab_states[&archive_id].archive_threads.as_ref().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].thread_no, 4002);
}

#[test]
fn test_board_and_archive_op_comment_max_height_and_expansion() {
    use rschan::gui::components::archive_view::ArchiveMessage;
    use rschan::gui::components::rich_comment::compute_collapsible_comment_metrics;
    use rschan::gui::components::settings_modal::SettingsMessage;
    use rschan::model::api::index::{IndexPage, PageThread};
    use rschan::model::api::post::Post;
    use rschan::model::command::AppCommand;
    use rschan::model::db::ArchivedThreadRecord;

    let mut app = create_test_app();
    assert_eq!(app.settings.effective_op_comment_max_height(), 180.0);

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
    let board_tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - Index".to_string(),
        TabKind::board("g".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(board_tab_id);

    let long_html = (1..=30)
        .map(|i| format!("Line {} of a very long OP post comment in board index", i))
        .collect::<Vec<_>>()
        .join("<br>");

    {
        let state = app.tab_states.entry(board_tab_id).or_default();
        state.board_data = Some(IndexPage {
            threads: vec![
                PageThread {
                    posts: vec![Post {
                        no: 5001,
                        resto: 0,
                        com: Some("Short OP comment".to_string()),
                        ..Default::default()
                    }],
                },
                PageThread {
                    posts: vec![Post {
                        no: 5002,
                        resto: 0,
                        com: Some(long_html.clone()),
                        ..Default::default()
                    }],
                },
            ],
        });
        state.focused_idx = 1; // Focus the long OP post (#5002)
        state.ensure_comment_contents();
    }

    let _ = app.view();

    // Clicking "▼ Show Full Post" (BoardMessage::ToggleExpandComment) expands OP #5002
    let _ = app.update(Message::Board(BoardMessage::ToggleExpandComment(5002)));
    assert!(
        app.tab_states[&board_tab_id].is_comment_expanded(5002),
        "ToggleExpandComment must mark OP #5002 as expanded"
    );
    let _ = app.view();

    // Pressing 'c' (TogglePostNesting) in Board view toggles the focused OP comment back to collapsed
    let _ = app.update(Message::CommandTriggered(AppCommand::TogglePostNesting));
    assert!(
        !app.tab_states[&board_tab_id].is_comment_expanded(5002),
        "Pressing 'c' must collapse the focused OP comment"
    );

    // Pressing 'C' (ToggleSubNesting) in Board view expands all visible OP comments
    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleSubNesting));
    assert!(app.tab_states[&board_tab_id].is_comment_expanded(5001));
    assert!(app.tab_states[&board_tab_id].is_comment_expanded(5002));
    let _ = app.view();

    // Pressing Escape (CloseOverlay) collapses expanded OP comments
    let _ = app.update(Message::CommandTriggered(AppCommand::CloseOverlay));
    assert!(app.tab_states[&board_tab_id].expanded_comments.is_empty());

    // 3. Verify ArchiveView OP comment max height and expansion
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenArchive));
    let archive_id = app.tab_tree.active_tab_id.unwrap();
    {
        let arch_state = app.tab_states.entry(archive_id).or_default();
        arch_state.archive_threads = Some(vec![ArchivedThreadRecord {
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
        }]);
        arch_state.focused_idx = 0;
        arch_state.ensure_comment_contents();
    }

    let _ = app.view();
    let _ = app.update(Message::Archive(ArchiveMessage::ToggleExpandComment(6001)));
    assert!(app.tab_states[&archive_id].is_comment_expanded(6001));
    let _ = app.view();

    // Pressing 'c' in ArchiveView collapses focused OP comment
    let _ = app.update(Message::CommandTriggered(AppCommand::TogglePostNesting));
    assert!(!app.tab_states[&archive_id].is_comment_expanded(6001));

    // Pressing 'C' in ArchiveView expands all visible OP comments
    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleSubNesting));
    assert!(app.tab_states[&archive_id].is_comment_expanded(6001));

    // 4. Verify SettingsModal OP Post Max Height configuration
    let _ = app.update(Message::Settings(SettingsMessage::IncreaseOpCommentMaxHeight));
    assert_eq!(app.settings.effective_op_comment_max_height(), 200.0);
    let _ = app.update(Message::Settings(SettingsMessage::DecreaseOpCommentMaxHeight));
    assert_eq!(app.settings.effective_op_comment_max_height(), 180.0);
    let _ = app.update(Message::Settings(SettingsMessage::OpCommentMaxHeightInputChanged(
        "240".to_string(),
    )));
    assert_eq!(app.settings.effective_op_comment_max_height(), 240.0);
    let _ = app.update(Message::Settings(SettingsMessage::ResetOpCommentMaxHeight));
    assert_eq!(app.settings.effective_op_comment_max_height(), 180.0);
}

#[test]
fn test_collapse_overflow_and_nested_replies_keeps_comment_in_view() {
    use iced::widget::Id;
    use iced::Rectangle;
    use rschan::gui::app::Message;
    use rschan::gui::components::archive_view::ArchiveMessage;
    use rschan::gui::components::board_view::{BoardMessage, BOARD_SCROLLABLE_ID};
    use rschan::gui::components::thread_view::THREAD_SCROLLABLE_ID;
    use rschan::gui::components::PostStreamMessage;
    use rschan::gui::operation::{compute_collapse_scroll_delta, WidgetPlacement};
    use rschan::model::api::index::{IndexPage, PageThread};
    use rschan::model::api::post::{Post, QuoteTarget};
    use rschan::model::api::Thread;
    use rschan::model::command::AppCommand;
    use rschan::model::tab::TabKind;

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
    let board_tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - Technology".to_string(),
        TabKind::board("g".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(board_tab_id);
    {
        let state = app.tab_states.entry(board_tab_id).or_default();
        state.board_data = Some(IndexPage {
            threads: vec![PageThread {
                posts: vec![Post {
                    no: 7001,
                    resto: 0,
                    com: Some("Long OP comment".to_string()),
                    ..Default::default()
                }],
            }],
        });
        state.focused_idx = 0;
    }

    // Expanding sets pending_expand_check_path = Some(vec![7001]) to ensure expanded OP is in view
    let _ = app.update(Message::Board(BoardMessage::ToggleExpandComment(7001)));
    assert_eq!(
        app.tab_states[&board_tab_id].pending_expand_check_path,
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
    app.tab_states.get_mut(&board_tab_id).unwrap().scroll_y = 100.0;
    let _ = app.update(Message::ProcessPendingFrameLifecycle);
    let _ = app.update(Message::ExpandBoundsResolved {
        placement: Some(expanded_fits_below),
        scroller_id: Id::new(BOARD_SCROLLABLE_ID),
    });
    assert_eq!(
        app.tab_states[&board_tab_id].scroll_y,
        264.0,
        "Expanding OP comment that fits in one window must align bottom edge like 'b'"
    );

    // Collapsing via button sets pending_collapse_check_path = Some(vec![7001])
    let _ = app.update(Message::Board(BoardMessage::ToggleExpandComment(7001)));
    assert_eq!(
        app.tab_states[&board_tab_id].pending_collapse_check_path,
        Some(vec![7001])
    );

    // Simulate user having scrolled down to y = 600.0 before collapsing
    app.tab_states.get_mut(&board_tab_id).unwrap().scroll_y = 600.0;
    let _ = app.update(Message::ProcessPendingFrameLifecycle);
    assert_eq!(
        app.tab_states[&board_tab_id].pending_collapse_check_path,
        None,
        "ProcessPendingFrameLifecycle must consume pending_collapse_check_path"
    );

    let _ = app.update(Message::CollapseBoundsResolved {
        placement: Some(clipped_above),
        scroller_id: Id::new(BOARD_SCROLLABLE_ID),
    });
    assert_eq!(
        app.tab_states[&board_tab_id].scroll_y,
        200.0,
        "CollapseBoundsResolved must adjust scroll_y by -400.0 so the collapsed OP card is back in view"
    );

    // 3. Verify Thread nested reply expansion and collapse (root & sub-nested) sets pending_expand/collapse_check_path
    let thread_tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - Thread #8001".to_string(),
        TabKind::thread("g".to_string(), 8001, "Thread".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(thread_tab_id);
    {
        let state = app.tab_states.entry(thread_tab_id).or_default();
        state.thread_data = Some(Thread {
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
                    com: Some("<a href=\"#p8001\" class=\"quotelink\">&gt;&gt;8001</a> Reply 1".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 8003,
                    resto: 8001,
                    com: Some("<a href=\"#p8002\" class=\"quotelink\">&gt;&gt;8002</a> Reply 2".to_string()),
                    ..Default::default()
                },
            ],
        });
        state.focused_idx = 0;
    }

    // Press 'c' to nest replies under root #8001 -> sets pending_expand_check_path = Some(vec![8001])
    let _ = app.update(Message::CommandTriggered(AppCommand::TogglePostNesting));
    assert_eq!(
        app.tab_states[&thread_tab_id].nested_quotes,
        vec![(vec![8001], 8002)]
    );
    assert_eq!(
        app.tab_states[&thread_tab_id].pending_expand_check_path,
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
    app.tab_states.get_mut(&thread_tab_id).unwrap().scroll_y = 50.0;
    let _ = app.update(Message::ProcessPendingFrameLifecycle);
    let _ = app.update(Message::ExpandBoundsResolved {
        placement: Some(expanded_tall_below),
        scroller_id: Id::new(THREAD_SCROLLABLE_ID),
    });
    assert_eq!(
        app.tab_states[&thread_tab_id].scroll_y,
        290.0,
        "Expanding nested replies that make post taller than one window must align top edge like 't'"
    );

    // Focus nested reply [8001, 8002] and press 'C' to nest sub-reply #8003 -> sets pending_expand_check_path = Some(vec![8001, 8002])
    let _ = app.update(Message::PostStream(PostStreamMessage::NestedPostFocused(
        vec![8001, 8002],
    )));
    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleSubNesting));
    assert!(
        app.tab_states[&thread_tab_id]
            .nested_quotes
            .contains(&(vec![8001, 8002], 8003))
    );
    assert_eq!(
        app.tab_states[&thread_tab_id].pending_expand_check_path,
        Some(vec![8001, 8002])
    );

    // Focus deeper nested reply [8001, 8002, 8003] and unnest it via QuoteLeftClicked on parent [8001, 8002]
    let _ = app.update(Message::PostStream(PostStreamMessage::NestedPostFocused(
        vec![8001, 8002, 8003],
    )));
    let _ = app.update(Message::PostStream(PostStreamMessage::QuoteLeftClicked {
        path: vec![8001, 8002],
        target: QuoteTarget::Local(8003),
    }));
    assert_eq!(
        app.tab_states[&thread_tab_id].pending_collapse_check_path,
        Some(vec![8001, 8002]),
        "Collapsing a sub-nested reply must target the immediate parent nested card [8001, 8002]"
    );
    assert_eq!(
        app.tab_states[&thread_tab_id].focused_nested_path,
        Some(vec![8001, 8002]),
        "Focus inside a collapsed subtree must fall back to the parent nested card"
    );

    // Press 'c' to collapse root post #8001's nested replies
    let _ = app.update(Message::CommandTriggered(AppCommand::TogglePostNesting));
    assert!(app.tab_states[&thread_tab_id].nested_quotes.is_empty());
    assert_eq!(
        app.tab_states[&thread_tab_id].pending_collapse_check_path,
        Some(vec![8001]),
        "Collapsing root nested replies must target the root post card [8001]"
    );

    app.tab_states.get_mut(&thread_tab_id).unwrap().scroll_y = 750.0;
    let _ = app.update(Message::CollapseBoundsResolved {
        placement: Some(clipped_above),
        scroller_id: Id::new(THREAD_SCROLLABLE_ID),
    });
    assert_eq!(
        app.tab_states[&thread_tab_id].scroll_y,
        350.0,
        "Collapsing nested replies when root card is above viewport must scroll up to keep card in view"
    );

    // 4. Verify Archive comment expansion/collapse and 't'/'b' alignment targets
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenArchive));
    let arch_id = app.tab_tree.active_tab_id.unwrap();
    {
        let arch_state = app.tab_states.entry(arch_id).or_default();
        arch_state.archive_threads = Some(vec![rschan::model::db::ArchivedThreadRecord {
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
        }]);
        arch_state.focused_idx = 0;
        arch_state.expanded_comments.push(9001);
    }
    let _ = app.update(Message::Archive(ArchiveMessage::ToggleExpandComment(9001)));
    assert_eq!(
        app.tab_states[&arch_id].pending_collapse_check_path,
        Some(vec![9001])
    );

    let arch_kind = app.tab_tree.get_active_tab().unwrap().kind.clone();
    assert_eq!(
        app.tab_states[&arch_id].selected_scroll_target(&arch_kind, &[], true),
        rschan::model::session::NavTarget::AlignCard {
            item_no: 9001,
            nested_path: None,
            align_top: true,
        }
    );
    assert_eq!(
        app.tab_states[&arch_id].selected_scroll_target(&arch_kind, &[], false),
        rschan::model::session::NavTarget::AlignCard {
            item_no: 9001,
            nested_path: None,
            align_top: false,
        }
    );

    // 5. Verify Board Index J/K preview reply navigation, post actions, and t/b alignment
    app.tab_tree.select_tab(board_tab_id);
    {
        let state = app.tab_states.entry(board_tab_id).or_default();
        state.board_data = Some(IndexPage {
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
                },
                PageThread {
                    posts: vec![Post {
                        no: 7010,
                        resto: 0,
                        com: Some("OP 7010".to_string()),
                        ..Default::default()
                    }],
                },
            ],
        });
        state.focused_idx = 0;
        state.focused_nested_path = None;
    }

    let board_kind = app.tab_tree.get_active_tab().unwrap().kind.clone();
    // When OP is focused on Board:
    // - t/b (`selected_scroll_target`) targets the entire thread card (`nested_path: None` -> `thread_card_id(7001)`)
    // - B (`selected_post_body_scroll_target`) targets just the OP post body (`AlignPostBody` -> `board_op_card_id(7001)`)
    assert_eq!(
        app.tab_states[&board_tab_id].selected_scroll_target(&board_kind, &[], false),
        rschan::model::session::NavTarget::AlignCard {
            item_no: 7001,
            nested_path: None,
            align_top: false,
        }
    );
    assert_eq!(
        app.tab_states[&board_tab_id].selected_post_body_scroll_target(&board_kind, &[], false),
        rschan::model::session::NavTarget::AlignPostBody {
            item_no: 7001,
            nested_path: None,
            align_top: false,
        }
    );

    // Press J -> focuses first preview reply [7001, 7002]
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateNextNested));
    assert_eq!(
        app.tab_states[&board_tab_id].focused_nested_path,
        Some(vec![7001, 7002])
    );
    assert_eq!(
        app.tab_states[&board_tab_id]
            .focused_text_for_copy(&board_kind, &[])
            .as_deref(),
        Some("Preview reply 1")
    );
    // When preview reply is focused, t/b aligns that preview reply card [7001, 7002]
    assert_eq!(
        app.tab_states[&board_tab_id].selected_scroll_target(&board_kind, &[], true),
        rschan::model::session::NavTarget::AlignCard {
            item_no: 7001,
            nested_path: Some(vec![7001, 7002]),
            align_top: true,
        }
    );

    // Press J -> focuses second preview reply [7001, 7003]
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateNextNested));
    assert_eq!(
        app.tab_states[&board_tab_id].focused_nested_path,
        Some(vec![7001, 7003])
    );

    // Press K -> steps back to first preview reply [7001, 7002]
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigatePrevNested));
    assert_eq!(
        app.tab_states[&board_tab_id].focused_nested_path,
        Some(vec![7001, 7002])
    );

    // Press j -> steps to next thread #7010 and clears focused_nested_path
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateNext));
    assert_eq!(app.tab_states[&board_tab_id].focused_idx, 1);
    assert_eq!(app.tab_states[&board_tab_id].focused_nested_path, None);

    // 6. Verify Archive board picker (`B`) preserves scroll/selection until a new board is selected
    app.tab_tree.select_tab(arch_id);
    app.is_refreshing = false;
    {
        let arch_state = app.tab_states.entry(arch_id).or_default();
        arch_state.archive_boards = vec!["g".to_string(), "v".to_string()];
        arch_state.focused_idx = 0;
        arch_state.scroll_y = 420.0;
    }

    // Pressing `B` opens the board picker without changing threads, focused_idx, or scroll_y
    let _ = app.update(Message::CommandTriggered(AppCommand::ArchiveCycleBoard));
    assert!(app.tab_states[&arch_id].archive_board_picker_open);
    assert!(app.tab_states[&arch_id].archive_threads.is_some());
    assert_eq!(app.tab_states[&arch_id].scroll_y, 420.0);

    // Selecting the already-active board ("g") closes the picker without refreshing or scrolling
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenSelected));
    assert!(!app.tab_states[&arch_id].archive_board_picker_open);
    assert!(app.tab_states[&arch_id].archive_threads.is_some());
    assert_eq!(app.tab_states[&arch_id].scroll_y, 420.0);
    assert!(!app.is_refreshing);

    // Selecting a new board ("v") refreshes and resets scroll_y to 0.0
    let _ = app.update(Message::CommandTriggered(AppCommand::ArchiveCycleBoard));
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateNext));
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenSelected));
    assert!(!app.tab_states[&arch_id].archive_board_picker_open);
    assert!(app.tab_states[&arch_id].archive_threads.is_none());
    assert_eq!(app.tab_states[&arch_id].scroll_y, 0.0);
    assert!(app.is_refreshing);
}

#[test]
fn test_settings_dedicated_window_lifecycle_and_resize_persistence() {
    use rschan::gui::components::settings_modal::SettingsMessage;

    let mut app = create_test_app();
    let (main_id, _) = iced::window::open(iced::window::Settings::default());
    app.main_window_id = Some(main_id);

    // 1. Opening settings in daemon mode (main_window_id is Some) spawns a dedicated OS window
    let _ = app.update(Message::Settings(SettingsMessage::Open));
    assert!(app.settings_modal.is_open);
    let settings_win_id = app
        .settings_window_id
        .expect("Settings should spawn a dedicated window when main_window_id is present");
    assert_eq!(app.window_title(settings_win_id), "rschan — Settings");

    // 2. Render both the main window and the dedicated settings window
    let _ = app.view();
    let _ = app.view_window(settings_win_id);

    // 3. Resizing the dedicated settings window updates and persists settings_window_width/height
    let _ = app.update(Message::WindowResized {
        window_id: Some(settings_win_id),
        width: 960.0,
        height: 720.0,
    });
    assert_eq!(app.settings_window_width, 960.0);
    assert_eq!(app.settings_window_height, 720.0);
    assert_eq!(app.settings.settings_window_width, 960.0);
    assert_eq!(app.settings.settings_window_height, 720.0);

    // 4. Closing via OS window close cleans up settings_window_id and closes settings_modal
    let _ = app.update(Message::WindowClosed(settings_win_id));
    assert!(app.settings_window_id.is_none());
    assert!(!app.settings_modal.is_open);

    // 5. Re-open and close via Escape (CloseOverlay)
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenSettings));
    assert!(app.settings_modal.is_open);
    assert!(app.settings_window_id.is_some());
    let _ = app.update(Message::CommandTriggered(AppCommand::CloseOverlay));
    assert!(app.settings_window_id.is_none());
    assert!(!app.settings_modal.is_open);
}
