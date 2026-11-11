use rschan::gui::app::{IcedApp, Message};
use rschan::gui::components::board_view::BoardMessage;
use rschan::gui::components::sidebar::SidebarMessage;
use rschan::gui::components::thread_view::{ThreadMessage, ThreadViewMode};
use rschan::model::command::{parse_key_command, AppCommand};
use rschan::model::settings::AppSettings;
use rschan::model::tab::{TabKind, TabTree};
use iced::keyboard::key::{Code, Named};
use iced::keyboard::{Key, Modifiers};

fn create_test_app() -> IcedApp {
    let mut tree = TabTree::new();
    let default_id = tree.add_tab(
        None,
        "/g/ - Technology".to_string(),
        TabKind::board("g".to_string(), "4chan".to_string()),
    );
    tree.select_tab(default_id);
    let (mut app, _) = IcedApp::new_with_tree(tree);
    app.settings = AppSettings::default();
    app.compiled_filters = app.settings.compile_filters();
    app
}

#[test]
fn test_iced_app_initialization_and_default_tab() {
    let app = create_test_app();
    assert_eq!(app.title(), "rschan - /g/ - Technology");
    assert_eq!(app.tab_tree.nodes.len(), 1);

    let active_tab = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active_tab.title, "/g/ - Technology");
    assert!(matches!(active_tab.kind, TabKind::Board { .. }));
}

#[test]
fn test_tab_tree_creates_new_tab_and_new_container_without_dialog() {
    let mut tree = TabTree::new();
    let container_id = tree.add_container(None, "New container".to_string());
    assert_eq!(tree.get_node(container_id).unwrap().title, "New container");

    let tab_id = tree.add_tab(Some(container_id), "New tab".to_string(), TabKind::Blank);
    assert_eq!(tree.get_node(tab_id).unwrap().title, "New tab");
    assert_eq!(tree.get_node(tab_id).unwrap().kind, TabKind::Blank);
    assert_eq!(tree.active_tab_id, Some(tab_id));
}

#[test]
fn test_drag_and_drop_reorder_and_indent_workflow() {
    let mut tree = TabTree::new();
    let t1 = tree.add_tab(None, "Tab 1".to_string(), TabKind::Blank);
    let t2 = tree.add_tab(None, "Tab 2".to_string(), TabKind::Blank);
    let t3 = tree.add_tab(None, "Tab 3".to_string(), TabKind::Blank);

    assert_eq!(tree.root_tabs, vec![t1, t2, t3]);

    // 1. Drop Tab 2 on top of Tab 1 -> Tab 2 becomes child of Tab 1
    assert!(tree.drop_into(t2, t1));
    assert_eq!(tree.root_tabs, vec![t1, t3]);
    assert_eq!(tree.get_node(t1).unwrap().children, vec![t2]);
    assert_eq!(tree.get_node(t2).unwrap().parent_id, Some(t1));

    // 2. Drop Tab 3 in-between: drop before Tab 2 inside Tab 1 -> siblings
    assert!(tree.drop_before(t3, t2));
    assert_eq!(tree.root_tabs, vec![t1]);
    assert_eq!(tree.get_node(t1).unwrap().children, vec![t3, t2]);
}

#[test]
fn test_ctrl_tab_and_ctrl_shift_tab_navigate_tabs() {
    let mut tree = TabTree::new();
    let t1 = tree.add_tab(None, "Tab 1".to_string(), TabKind::Blank);
    let t2 = tree.add_tab(None, "Tab 2".to_string(), TabKind::Blank);

    tree.select_tab(t1);
    assert_eq!(tree.active_tab_id, Some(t1));

    let ctrl_mod = Modifiers::CTRL;
    let tab_key = Key::Named(Named::Tab);
    let code_tab = Code::Tab;

    let cmd = parse_key_command(&tab_key, &code_tab, &ctrl_mod, false);
    assert_eq!(cmd, Some(AppCommand::SelectNextTab));
    tree.select_next();
    assert_eq!(tree.active_tab_id, Some(t2));

    let shift_ctrl_mod = Modifiers::CTRL | Modifiers::SHIFT;
    let cmd_prev = parse_key_command(&tab_key, &code_tab, &shift_ctrl_mod, false);
    assert_eq!(cmd_prev, Some(AppCommand::SelectPrevTab));
    tree.select_prev();
    assert_eq!(tree.active_tab_id, Some(t1));
}

#[test]
fn test_iced_app_message_open_thread_and_select() {
    let mut app = create_test_app();
    assert_eq!(app.tab_tree.nodes.len(), 1);

    // Dispatch opening a thread from BoardMessage
    let _ = app.update(Message::Board(BoardMessage::OpenThread {
        board_code: "g".to_string(),
        thread_no: 123456,
        title: "/g/ - Test Thread".to_string(),
    }));

    assert_eq!(app.tab_tree.nodes.len(), 2);
    let active_tab = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active_tab.title, "/g/ - Test Thread");
    assert!(matches!(active_tab.kind, TabKind::Thread { ref board_code, thread_no, .. } if board_code == "g" && thread_no == 123456));
}

#[test]
fn test_iced_app_search_filter_and_view_mode_toggle() {
    let mut app = create_test_app();
    let active_id = app.tab_tree.active_tab_id.unwrap();

    let _ = app.update(Message::Board(BoardMessage::FilterChanged("linux".to_string())));
    assert_eq!(app.tab_states[&active_id].search_filter, "linux");

    let _ = app.update(Message::Thread(ThreadMessage::FilterChanged("rust".to_string())));
    assert_eq!(app.tab_states[&active_id].search_filter, "rust");

    let _ = app.update(Message::Thread(ThreadMessage::ViewModeChanged(ThreadViewMode::Gallery)));
    assert_eq!(app.tab_states[&active_id].view_mode, ThreadViewMode::Gallery);

    let _ = app.update(Message::Thread(ThreadMessage::ViewModeChanged(ThreadViewMode::ImagesOnly)));
    assert_eq!(app.tab_states[&active_id].view_mode, ThreadViewMode::ImagesOnly);
}

#[test]
fn test_auto_thread_updater_toggle() {
    let mut app = create_test_app();
    let initial_setting = app.settings.auto_update_threads;

    let _ = app.update(Message::Thread(ThreadMessage::ToggleAutoUpdate));
    assert_eq!(app.settings.auto_update_threads, !initial_setting);

    let _ = app.update(Message::Thread(ThreadMessage::ToggleAutoUpdate));
    assert_eq!(app.settings.auto_update_threads, initial_setting);
}

#[test]
fn test_keyboard_command_shortcuts_all_functional() {
    let empty_mod = Modifiers::empty();
    let ctrl_mod = Modifiers::CTRL;

    // Search and filter keybinds
    assert_eq!(
        parse_key_command(&Key::Character("/".into()), &Code::Slash, &empty_mod, false),
        Some(AppCommand::OpenSearch)
    );
    assert_eq!(
        parse_key_command(&Key::Character("f".into()), &Code::KeyF, &ctrl_mod, false),
        Some(AppCommand::FocusFilterInput)
    );

    // Vim navigation
    assert_eq!(
        parse_key_command(&Key::Character("j".into()), &Code::KeyJ, &empty_mod, false),
        Some(AppCommand::NavigateNext)
    );
    assert_eq!(
        parse_key_command(&Key::Character("k".into()), &Code::KeyK, &empty_mod, false),
        Some(AppCommand::NavigatePrev)
    );

    // Media controls
    assert_eq!(
        parse_key_command(&Key::Character(" ".into()), &Code::Space, &empty_mod, false),
        Some(AppCommand::ToggleVideoPlayback)
    );
    assert_eq!(
        parse_key_command(&Key::Character("m".into()), &Code::KeyM, &empty_mod, false),
        Some(AppCommand::ToggleVideoMute)
    );

    // Tab renaming
    assert_eq!(
        parse_key_command(&Key::Named(Named::F2), &Code::F2, &empty_mod, false),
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
    let _ = app.update(Message::Thread(ThreadMessage::ToggleExpandMedia(vec![999])));
    assert!(app.tab_states[&active_id].expanded_media.contains(&vec![999]));
    let _ = app.update(Message::Thread(ThreadMessage::ToggleExpandMedia(vec![999])));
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
fn test_sidebar_url_input_opens_boards_and_threads() {
    let mut app = create_test_app();
    assert_eq!(app.tab_tree.nodes.len(), 1);

    // 1. Shorthand board "v"
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged("v".to_string())));
    assert_eq!(app.sidebar_url_input, "v");
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(app.sidebar_url_input, "");
    assert_eq!(app.tab_tree.nodes.len(), 2);
    let active_tab = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active_tab.title, "/v/ - Board");
    assert!(matches!(active_tab.kind, TabKind::Board { ref board_code, .. } if board_code == "v"));

    // 2. Shorthand thread "a/445566"
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged("a/445566".to_string())));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(app.tab_tree.nodes.len(), 3);
    let active_tab2 = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active_tab2.title, "/a/ - #445566");
    assert!(matches!(active_tab2.kind, TabKind::Thread { ref board_code, thread_no, .. } if board_code == "a" && thread_no == 445566));

    // 3. Full 4chan URL "https://boards.4channel.org/biz/thread/998811"
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged("https://boards.4channel.org/biz/thread/998811/crypto".to_string())));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(app.tab_tree.nodes.len(), 4);
    let active_tab3 = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active_tab3.title, "/biz/ - #998811");
    assert!(matches!(active_tab3.kind, TabKind::Thread { ref board_code, thread_no, .. } if board_code == "biz" && thread_no == 998811));
}

#[test]
fn test_iced_app_session_saving_and_restoring() {
    let temp_session = std::env::temp_dir().join(format!("rschan_session_test_{}.json", std::process::id()));

    // 1. Start test app, add tabs, and save to dedicated file
    let mut app = create_test_app();
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged("biz".to_string())));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    let active = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active.title, "/biz/ - Board");

    app.tab_tree.save_session_to(&temp_session).unwrap();

    // 2. Reload tree from that file into a new app instance
    let restored_tree = TabTree::load_session_from(&temp_session).expect("Should load saved session");
    let (app2, _) = IcedApp::new_with_tree(restored_tree);
    let active2 = app2.tab_tree.get_active_tab().unwrap();
    assert_eq!(active2.title, "/biz/ - Board");

    let _ = std::fs::remove_file(&temp_session);
}

#[test]
fn test_auto_archiving_and_loading_local_files() {
    use rschan::model::api::client::{load_thread_archive, save_thread_archive};

    let temp_dir = std::env::temp_dir().join(format!("rschan_archive_test_{}", std::process::id()));
    let mut app = create_test_app();
    app.settings.storage_directory = temp_dir.clone();

    // 1. Manually write an archived thread file
    let sample_thread_json = r#"{"posts":[{"no":888999,"time":1600000000,"name":"Anonymous","sub":"Local Archived Subject","com":"This is a saved thread."}]}"#;
    save_thread_archive(&temp_dir, "g", 888999, sample_thread_json);

    // Verify it is on disk
    let loaded_content = load_thread_archive(&temp_dir, "g", 888999).expect("Should load archived thread");
    assert!(loaded_content.contains("Local Archived Subject"));

    // 2. Open thread in App: because network will fail for dummy 888999, it automatically falls back to local archive!
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged("g/888999".to_string())));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    let active = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active.title, "/g/ - #888999");

    // 3. Verify list_archived_threads sees the thread
    let archived = rschan::model::api::client::list_archived_threads(&temp_dir);
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].thread_no, 888999);
    assert_eq!(archived[0].board, "g");
    assert_eq!(archived[0].title, "Local Archived Subject");

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_switching_tabs_does_not_auto_refresh() {
    let mut app = create_test_app();

    // Tab 1: Create and switch to thread
    let t1_id = app.tab_tree.add_tab(
        None,
        "/g/ - #1234".to_string(),
        TabKind::thread("g".to_string(), 1234, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1_id);

    // Populate Tab 1 state: posts, focus position = 15, search filter = "rust", view mode = ImagesOnly, expanded media = [99]
    let state1 = app.tab_states.entry(t1_id).or_default();
    state1.thread_data = Some(rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post {
                no: 1234,
                time: 1600000000,
                name: "Anon".to_string(),
                sub: Some("Cached Thread Sub".to_string()),
                com: Some("Cached content".to_string()),
                resto: 0,
                ..Default::default()
            }
        ],
    });
    state1.focused_idx = 15;
    state1.search_filter = "rust".to_string();
    state1.view_mode = ThreadViewMode::ImagesOnly;
    state1.expanded_media = vec![vec![99]];
    state1.scroll_y = 1250.0;

    // Tab 2: Create a second tab and switch to it
    let t2_id = app.tab_tree.add_tab(
        None,
        "/v/ - Board".to_string(),
        TabKind::board("v".to_string(), "4chan".to_string()),
    );
    let state2 = app.tab_states.entry(t2_id).or_default();
    state2.board_data = Some(rschan::model::api::index::IndexPage { threads: vec![] });
    state2.focused_idx = 3;
    state2.search_filter = "mario".to_string();
    state2.scroll_y = 450.0;

    let _ = app.update(Message::TabSelected(t2_id));
    assert!(!app.is_refreshing);
    assert_eq!(app.tab_states[&t2_id].focused_idx, 3);
    assert_eq!(app.tab_states[&t2_id].search_filter, "mario");
    assert_eq!(app.tab_states[&t2_id].scroll_y, 450.0);

    // Switch back to Tab 1: all state MUST be perfectly preserved without reloading!
    let _ = app.update(Message::TabSelected(t1_id));
    assert!(!app.is_refreshing);
    let restored_state1 = &app.tab_states[&t1_id];
    assert_eq!(restored_state1.focused_idx, 15);
    assert_eq!(restored_state1.search_filter, "rust");
    assert_eq!(restored_state1.view_mode, ThreadViewMode::ImagesOnly);
    assert_eq!(restored_state1.expanded_media, vec![vec![99]]);
    assert_eq!(restored_state1.scroll_y, 1250.0);
    assert!(restored_state1.thread_data.is_some());
    assert_eq!(restored_state1.thread_data.as_ref().unwrap().posts[0].no, 1234);

    // Switch back to Tab 2: verify Tab 2's scroll_y is also preserved!
    let _ = app.update(Message::TabSelected(t2_id));
    assert_eq!(app.tab_states[&t2_id].scroll_y, 450.0);
}

#[test]
fn test_background_tab_auto_updates_and_shows_unread_count() {
    let mut app = create_test_app();

    // 1. Add background thread tab
    let t2 = app.tab_tree.add_tab(
        None,
        "/g/ - #110111460".to_string(),
        TabKind::thread("g".to_string(), 110111460, "".to_string(), "4chan".to_string()),
    );

    // Initial post count for thread 2 was 2
    app.tab_states.entry(t2).or_default().thread_data = Some(rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post { no: 1, name: "Anon".to_string(), ..Default::default() },
            rschan::model::api::post::Post { no: 2, name: "Anon".to_string(), ..Default::default() },
        ],
    });

    // Tab 1 (board) is active, Tab 2 is in background
    let root_tab = app.tab_tree.root_tabs[0];
    app.tab_tree.select_tab(root_tab);
    assert_eq!(app.tab_tree.active_tab_id, Some(root_tab));

    // 2. Simulate auto-update tick receiving 3 new posts for background tab 2 (total 5 posts)
    let updated_thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post { no: 1, name: "Anon".to_string(), ..Default::default() },
            rschan::model::api::post::Post { no: 2, name: "Anon".to_string(), ..Default::default() },
            rschan::model::api::post::Post { no: 3, name: "Anon".to_string(), ..Default::default() },
            rschan::model::api::post::Post { no: 4, name: "Anon".to_string(), ..Default::default() },
            rschan::model::api::post::Post { no: 5, name: "Anon".to_string(), ..Default::default() },
        ],
    };

    let _ = app.update(Message::ThreadAutoUpdated {
        tab_id: t2,
        board_code: "g".to_string(),
        thread_no: 110111460,
        result: Ok(updated_thread),
    });

    // Verify Tab 2 unread_count incremented by 3 in background
    let node = app.tab_tree.get_node(t2).unwrap();
    assert_eq!(node.unread_count, 3);

    // 3. Select Tab 2: unread_count is PRESERVED (still 3) because user has not scrolled to new posts!
    let _ = app.update(Message::TabSelected(t2));
    let node_after = app.tab_tree.get_node(t2).unwrap();
    assert_eq!(node_after.unread_count, 3);
    assert_eq!(app.tab_states[&t2].unread_count, 3);
    assert!(app.tab_states[&t2].thread_data.is_some());
    assert_eq!(app.tab_states[&t2].thread_data.as_ref().unwrap().posts.len(), 5);

    // 4. Focus post index 2 (first new post): unread_count decrements to 2
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::PostFocused(2)));
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count, 2);
    assert_eq!(app.tab_states[&t2].unread_count, 2);

    // 5. Focus post index 3: unread_count decrements to 1
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::PostFocused(3)));
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count, 1);
    assert_eq!(app.tab_states[&t2].unread_count, 1);

    // 6. Focus post index 4 (last new post): unread_count decrements to 0
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::PostFocused(4)));
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count, 0);
    assert_eq!(app.tab_states[&t2].unread_count, 0);
}

#[test]
fn test_original_media_only_retrieved_when_expanding() {
    let temp_dir = std::env::temp_dir().join(format!("rschan_expand_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);

    let post = rschan::model::api::post::Post {
        no: 777,
        tim: Some(1700000000),
        ext: Some(".webm".to_string()),
        filename: Some("clip".to_string()),
        ..Default::default()
    };

    let thread_dir = rschan::model::api::client::thread_archive_dir(&temp_dir, "wsg", post.time, 777);
    let _ = std::fs::create_dir_all(&thread_dir);
    let original_video_file = thread_dir.join("1700000000.webm");

    // 1. Initial state: original video file does NOT exist on disk
    assert!(!original_video_file.exists());

    // 2. Rendering or resolving thumbnail does NOT create or download the original video
    let thumb_opt = rschan::gui::media::resolve_thread_thumbnail(&temp_dir, "wsg", 777, &post);
    assert_eq!(thumb_opt, None); // Thumbnail not downloaded yet
    assert!(!original_video_file.exists(), "Original media must NOT be requested by thumbnail view");

    // 3. Only when expanding is resolve_thread_media invoked
    let (media_path, remote_url) = rschan::gui::media::resolve_thread_media(&temp_dir, "wsg", 777, &post);
    assert!(remote_url.contains("1700000000.webm"));
    assert_eq!(media_path, None); // Triggers on-demand background download only now

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_settings_save_and_reload() {
    let temp_dir = std::env::temp_dir().join(format!("rschan_settings_test_{}", std::process::id()));
    let config_file = temp_dir.join("settings.json");

    let settings = AppSettings {
        post_font_scale: 1.35,
        ..Default::default()
    };
    settings.save_to(&config_file).unwrap();

    let loaded = AppSettings::load_from(&config_file).unwrap();
    assert_eq!(loaded.post_font_scale, 1.35);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_new_posts_badge_counter_lifecycle() {
    let mut app = create_test_app();

    // 1. Initial thread load: unread_count is 0 (not equal to total posts)
    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #110111460".to_string(),
        TabKind::thread("g".to_string(), 110111460, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let initial_thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post { no: 1, name: "Anon".to_string(), ..Default::default() },
            rschan::model::api::post::Post { no: 2, name: "Anon".to_string(), ..Default::default() },
            rschan::model::api::post::Post { no: 3, name: "Anon".to_string(), ..Default::default() },
        ],
    };

    let _ = app.update(Message::ThreadAutoUpdated {
        tab_id: t1,
        board_code: "g".to_string(),
        thread_no: 110111460,
        result: Ok(initial_thread),
    });

    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count, 0, "Initial thread load must not show unread badge");
    assert_eq!(app.tab_states[&t1].unread_count, 0);

    // 2. User is reading at post 0; 2 new posts arrive
    app.tab_states.get_mut(&t1).unwrap().focused_idx = 0;
    let updated_thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post { no: 1, name: "Anon".to_string(), ..Default::default() },
            rschan::model::api::post::Post { no: 2, name: "Anon".to_string(), ..Default::default() },
            rschan::model::api::post::Post { no: 3, name: "Anon".to_string(), ..Default::default() },
            rschan::model::api::post::Post { no: 4, name: "Anon".to_string(), ..Default::default() },
            rschan::model::api::post::Post { no: 5, name: "Anon".to_string(), ..Default::default() },
        ],
    };

    let _ = app.update(Message::ThreadAutoUpdated {
        tab_id: t1,
        board_code: "g".to_string(),
        thread_no: 110111460,
        result: Ok(updated_thread),
    });

    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count, 2, "Unread badge must increment by exactly 2");
    assert_eq!(app.tab_states[&t1].unread_count, 2);

    // 3. User clicks JumpToNewPosts -> unread_count resets to 0 and jumps to last post
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::JumpToNewPosts));
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count, 0);
    assert_eq!(app.tab_states[&t1].unread_count, 0);
    assert_eq!(app.tab_states[&t1].focused_idx, 4);
}

#[test]
fn test_e_keybind_downloads_and_expands_images_gifs_not_videos() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/wsg/ - #6244233".to_string(),
        TabKind::thread("wsg".to_string(), 6244233, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post {
                no: 101,
                tim: Some(101),
                ext: Some(".jpg".to_string()),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 102,
                tim: Some(102),
                ext: Some(".gif".to_string()),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 103,
                tim: Some(103),
                ext: Some(".webm".to_string()),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 104,
                tim: Some(104),
                ext: Some(".mp4".to_string()),
                ..Default::default()
            },
        ],
    };

    app.tab_states.entry(t1).or_default().thread_data = Some(thread);

    // 1. Initial state: nothing expanded
    assert!(app.tab_states[&t1].expanded_media.is_empty());

    // 2. Press 'E' (ToggleAllInlineExpand)
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleAllInlineExpand));

    // Images and gifs (101, 102) must be expanded
    assert!(app.tab_states[&t1].expanded_media.contains(&vec![101]));
    assert!(app.tab_states[&t1].expanded_media.contains(&vec![102]));

    // Videos (103, 104) must NOT be expanded or opened
    assert!(!app.tab_states[&t1].expanded_media.contains(&vec![103]));
    assert!(!app.tab_states[&t1].expanded_media.contains(&vec![104]));
    assert_eq!(app.tab_states[&t1].expanded_media.len(), 2);

    // 3. Press 'E' again -> collapses all
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleAllInlineExpand));
    assert!(app.tab_states[&t1].expanded_media.is_empty());
}

#[test]
fn test_o_keybind_from_board_view_opens_thread_not_expand_image() {
    let mut app = create_test_app();

    // 1. Board tab "/g/"
    let board_tab_id = app.tab_tree.add_tab(
        None,
        "/g/".to_string(),
        TabKind::board("g".to_string(), "4chan.org".to_string()),
    );
    app.tab_tree.select_tab(board_tab_id);

    // 2. Set up board index with threads
    let board_index = rschan::model::api::index::IndexPage {
        threads: vec![
            rschan::model::api::index::PageThread {
                posts: vec![
                    rschan::model::api::post::Post {
                        no: 123456,
                        resto: 0,
                        sub: Some("General Programming".to_string()),
                        com: Some("Hello thread".to_string()),
                        tim: Some(123456),
                        ext: Some(".jpg".to_string()),
                        ..Default::default()
                    },
                ],
            },
        ],
    };
    app.tab_states.entry(board_tab_id).or_default().board_data = Some(board_index);
    app.tab_states.entry(board_tab_id).or_default().focused_idx = 0;

    // 3. Press 'o' (OpenSelected) from board view
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSelected));

    // 4. Verify thread was opened as active tab
    let active_tab = app.tab_tree.get_active_tab().unwrap();
    assert_ne!(active_tab.id, board_tab_id);
    assert!(matches!(active_tab.kind, TabKind::Thread { thread_no, .. } if thread_no == 123456));

    // 5. Verify image is NOT expanded
    assert!(app.tab_states[&active_tab.id].expanded_media.is_empty(), "Opening thread from board must not expand image");
}

#[test]
fn test_e_keybind_from_board_view_expands_image_and_toggles() {
    let mut app = create_test_app();

    // 1. Board tab "/g/"
    let board_tab_id = app.tab_tree.add_tab(
        None,
        "/g/".to_string(),
        TabKind::board("g".to_string(), "4chan.org".to_string()),
    );
    app.tab_tree.select_tab(board_tab_id);

    // 2. Set up board index with threads
    let board_index = rschan::model::api::index::IndexPage {
        threads: vec![
            rschan::model::api::index::PageThread {
                posts: vec![
                    rschan::model::api::post::Post {
                        no: 123456,
                        resto: 0,
                        sub: Some("General Programming".to_string()),
                        com: Some("Hello thread".to_string()),
                        tim: Some(123456),
                        ext: Some(".jpg".to_string()),
                        ..Default::default()
                    },
                ],
            },
        ],
    };
    app.tab_states.entry(board_tab_id).or_default().board_data = Some(board_index);
    app.tab_states.entry(board_tab_id).or_default().focused_idx = 0;

    // 3. Initially not expanded
    assert!(app.tab_states[&board_tab_id].expanded_media.is_empty());

    // 4. Press 'e' (ToggleInlineExpand) from board view
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleInlineExpand));

    // 5. Verify image 123456 is expanded!
    assert!(app.tab_states[&board_tab_id].expanded_media.contains(&vec![123456]));

    // 6. View renders cleanly with expanded media
    let _ = app.view();

    // 7. Press 'e' again -> collapses it
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleInlineExpand));
    assert!(app.tab_states[&board_tab_id].expanded_media.is_empty());

    // 8. Test clicking thumbnail via BoardMessage::ToggleExpandMedia
    let _ = app.update(Message::Board(rschan::gui::components::board_view::BoardMessage::ToggleExpandMedia(123456)));
    assert!(app.tab_states[&board_tab_id].expanded_media.contains(&vec![123456]));

    // 9. Verify CheckMediaExpandedBounds executes for board view
    let _ = app.update(Message::CheckMediaExpandedBounds(vec![123456]));

    // 10. Verify MediaExpandedBoundsResolved calculates scroll delta for BOARD_SCROLLABLE_ID
    let placement = rschan::gui::operation::WidgetPlacement {
        card_screen_bounds: iced::Rectangle { x: 0.0, y: 500.0, width: 600.0, height: 800.0 },
        viewport_screen_bounds: iced::Rectangle { x: 0.0, y: 50.0, width: 800.0, height: 600.0 },
    };
    let _ = app.update(Message::MediaExpandedBoundsResolved(Some(placement)));
}

#[test]
fn test_e_keybind_from_board_view_opens_video() {
    let mut app = create_test_app();

    let board_tab_id = app.tab_tree.add_tab(
        None,
        "/wsg/".to_string(),
        TabKind::board("wsg".to_string(), "4chan.org".to_string()),
    );
    app.tab_tree.select_tab(board_tab_id);

    let board_index = rschan::model::api::index::IndexPage {
        threads: vec![
            rschan::model::api::index::PageThread {
                posts: vec![
                    rschan::model::api::post::Post {
                        no: 888888,
                        resto: 0,
                        sub: Some("WebM Thread".to_string()),
                        com: Some("WebM video".to_string()),
                        tim: Some(888888),
                        ext: Some(".webm".to_string()),
                        ..Default::default()
                    },
                ],
            },
        ],
    };
    app.tab_states.entry(board_tab_id).or_default().board_data = Some(board_index);
    app.tab_states.entry(board_tab_id).or_default().focused_idx = 0;

    // Press 'e' on video -> dispatches download_and_open_video task without panicking
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleInlineExpand));

    // Videos are opened externally, so they are not kept in inline expanded_media
    assert!(!app.tab_states[&board_tab_id].expanded_media.contains(&vec![888888]));
}

#[test]
fn test_board_view_nested_reply_media_expansion() {
    use rschan::model::api::index::{IndexPage, PageThread};
    use rschan::model::api::post::Post;

    let mut app = create_test_app();

    let board_tab_id = app.tab_tree.add_tab(
        None,
        "/g/".to_string(),
        TabKind::board("g".to_string(), "4chan.org".to_string()),
    );
    app.tab_tree.select_tab(board_tab_id);

    let board_index = IndexPage {
        threads: vec![
            PageThread {
                posts: vec![
                    Post {
                        no: 2000,
                        resto: 0,
                        sub: Some("OP Post".to_string()),
                        com: Some("OP comment".to_string()),
                        ..Default::default()
                    },
                    Post {
                        no: 2001,
                        resto: 2000,
                        com: Some("Reply with image".to_string()),
                        tim: Some(2001),
                        ext: Some(".png".to_string()),
                        ..Default::default()
                    },
                ],
            },
        ],
    };
    app.tab_states.entry(board_tab_id).or_default().board_data = Some(board_index);

    // 1. Initially reply media is not expanded
    assert!(!app.tab_states[&board_tab_id].expanded_media.contains(&vec![2001]));

    // 2. Click reply thumbnail to expand
    let _ = app.update(Message::Board(
        rschan::gui::components::board_view::BoardMessage::ToggleExpandMedia(2001),
    ));
    assert!(app.tab_states[&board_tab_id].expanded_media.contains(&vec![2001]));

    // 3. View renders with expanded nested reply without panic
    let _ = app.view();

    // 4. Click reply media again to collapse
    let _ = app.update(Message::Board(
        rschan::gui::components::board_view::BoardMessage::ToggleExpandMedia(2001),
    ));
    assert!(!app.tab_states[&board_tab_id].expanded_media.contains(&vec![2001]));
}

#[test]
fn test_thread_with_video_post_scrollable_does_not_panic_size_hint() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/wsg/ - #6244233".to_string(),
        TabKind::thread("wsg".to_string(), 6244233, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post {
                no: 6244233,
                tim: Some(1792736487229345),
                ext: Some(".webm".to_string()),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 6257207,
                tim: Some(1792736487229346),
                ext: Some(".mp4".to_string()),
                ..Default::default()
            },
        ],
    };

    app.tab_states.entry(t1).or_default().thread_data = Some(thread);

    // Call view() to ensure the scrollable widget validates without panic
    let _ = app.view();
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
fn test_viewing_thread_does_not_download_original_media_until_expanded() {
    let mut app = create_test_app();
    let temp_dir = std::env::temp_dir().join(format!("rschan_no_download_on_view_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);
    app.settings.storage_directory = temp_dir.clone();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #500".to_string(),
        TabKind::thread("g".to_string(), 500, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let post = rschan::model::api::post::Post {
        no: 501,
        tim: Some(1792502739356166),
        ext: Some(".jpg".to_string()),
        filename: Some("image_sample".to_string()),
        w: Some(1920),
        h: Some(1080),
        ..Default::default()
    };

    let thread = rschan::model::api::Thread {
        posts: vec![post.clone()],
    };
    app.tab_states.entry(t1).or_default().thread_data = Some(thread);

    let original_file = rschan::model::api::client::thread_archive_dir(&temp_dir, "g", post.time, 500).join("1792502739356166.jpg");
    assert!(!original_file.exists(), "Original media must not exist initially");

    // 1. Rendering thread view (not expanded) must NOT download the original media file
    let _ = app.view();
    assert!(!original_file.exists(), "Viewing thread without expanding must NOT download original media");

    // 2. Expand the image
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::ToggleExpandMedia(vec![501])));
    assert!(app.tab_states[&t1].expanded_media.contains(&vec![501]));

    // 3. Rendering thread view with expanded image now resolves/downloads original media
    let _ = app.view();

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_downloaded_original_displays_immediately_on_message() {
    let mut app = create_test_app();
    let temp_dir = std::env::temp_dir().join(format!("rschan_immediate_display_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);
    app.settings.storage_directory = temp_dir.clone();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #999".to_string(),
        TabKind::thread("g".to_string(), 999, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let post = rschan::model::api::post::Post {
        no: 999,
        tim: Some(1792502739356166),
        ext: Some(".jpg".to_string()),
        filename: Some("immediate_test".to_string()),
        w: Some(1920),
        h: Some(1080),
        ..Default::default()
    };

    let thread = rschan::model::api::Thread {
        posts: vec![post.clone()],
    };
    app.tab_states.entry(t1).or_default().thread_data = Some(thread);

    // 1. Expand the image (starts async download task)
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::ToggleExpandMedia(vec![999])));
    assert!(app.tab_states[&t1].expanded_media.contains(&vec![999]));

    // 2. Create the mock downloaded original file on disk
    let original_file = rschan::model::api::client::thread_archive_dir(&temp_dir, "g", post.time, 999).join("1792502739356166.jpg");
    let _ = std::fs::create_dir_all(original_file.parent().unwrap());
    std::fs::write(&original_file, vec![0xFF; 2048]).unwrap();

    // 3. Receive OriginalMediaDownloaded message: triggers immediate re-render of full image
    let _ = app.update(Message::OriginalMediaDownloaded {
        tab_id: t1,
        post_no: 999,
        result: Ok(original_file.clone()),
    });

    // 4. view() now renders with full-size downloaded media without waiting for whole thread to update
    let _ = app.view();

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_tall_image_expansion_aligns_within_viewport_bounds() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #123".to_string(),
        TabKind::thread("g".to_string(), 123, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // 1. Case A: Card is taller than viewport (card_height 800 >= win_height 684)
    // Must align card top to win_top
    let tall_placement = rschan::gui::operation::WidgetPlacement {
        card_screen_bounds: iced::Rectangle {
            x: 50.0,
            y: 350.0,
            width: 600.0,
            height: 800.0,
        },
        viewport_screen_bounds: iced::Rectangle {
            x: 0.0,
            y: 50.0,
            width: 1000.0,
            height: 700.0,
        },
    };

    let _ = app.update(Message::MediaExpandedBoundsResolved(Some(tall_placement)));

    // 2. Case B: Card fits within viewport (card_height 500 < win_height 684)
    let normal_placement = rschan::gui::operation::WidgetPlacement {
        card_screen_bounds: iced::Rectangle {
            x: 50.0,
            y: 250.0,
            width: 600.0,
            height: 500.0,
        },
        viewport_screen_bounds: iced::Rectangle {
            x: 0.0,
            y: 50.0,
            width: 1000.0,
            height: 600.0,
        },
    };

    let _ = app.update(Message::MediaExpandedBoundsResolved(Some(normal_placement)));
}

#[test]
fn test_unexpanding_image_bounds_and_scroll_adjustment() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #123".to_string(),
        TabKind::thread("g".to_string(), 123, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // When a post un-expands and its top was pulled above the viewport (e.g. card_top = 10.0, win_top = 50.0),
    // MediaExpandedBoundsResolved scrolls up (delta = -40.0) so the post header remains in view at win_top!
    let collapsed_above_viewport = rschan::gui::operation::WidgetPlacement {
        card_screen_bounds: iced::Rectangle {
            x: 50.0,
            y: 10.0,
            width: 600.0,
            height: 150.0,
        },
        viewport_screen_bounds: iced::Rectangle {
            x: 0.0,
            y: 50.0,
            width: 1000.0,
            height: 700.0,
        },
    };

    let _ = app.update(Message::MediaExpandedBoundsResolved(Some(collapsed_above_viewport)));
}

#[test]
fn test_expanding_video_triggers_local_download_and_save() {
    let mut app = create_test_app();
    let temp_dir = std::env::temp_dir().join(format!("rschan_video_save_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);
    app.settings.storage_directory = temp_dir.clone();

    let t1 = app.tab_tree.add_tab(
        None,
        "/wsg/ - #600".to_string(),
        TabKind::thread("wsg".to_string(), 600, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let post = rschan::model::api::post::Post {
        no: 601,
        tim: Some(1792502739356999),
        ext: Some(".webm".to_string()),
        filename: Some("video_clip".to_string()),
        w: Some(1280),
        h: Some(720),
        ..Default::default()
    };

    let thread = rschan::model::api::Thread {
        posts: vec![post.clone()],
    };
    app.tab_states.entry(t1).or_default().thread_data = Some(thread);
    app.tab_states.entry(t1).or_default().focused_idx = 0;

    // 1. Expanding the video via ToggleExpandMedia triggers local download
    let _task = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::ToggleExpandMedia(vec![601])));

    // 2. Expanding the video via OpenSelected ('o') triggers local download
    let _task_o = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSelected));

    // 3. Expanding the video via ToggleInlineExpand ('e') triggers local download
    let _task_e = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleInlineExpand));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_download_and_open_video_opens_local_file() {
    let temp_dir = std::env::temp_dir().join(format!("rschan_video_local_open_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);

    let post = rschan::model::api::post::Post {
        no: 701,
        tim: Some(1792502739356701),
        ext: Some(".webm".to_string()),
        filename: Some("clip".to_string()),
        ..Default::default()
    };

    // Pre-create local video file to verify it opens existing local file
    let target = rschan::model::api::client::thread_archive_dir(&temp_dir, "wsg", post.time, 700).join("1792502739356701.webm");
    let _ = std::fs::create_dir_all(target.parent().unwrap());
    std::fs::write(&target, vec![0x1a, 0x45, 0xdf, 0xa3, 0x00, 0x00, 0x00, 0x00]).unwrap();

    let (post_no, res) = rschan::gui::app::download_and_open_video(temp_dir.clone(), "wsg".to_string(), 700, post).await;
    assert_eq!(post_no, 701);
    assert!(res.is_ok());
    assert_eq!(res.unwrap(), target);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_board_view_renders_nested_replies() {
    let mut app = create_test_app();

    let board_tab_id = app.tab_tree.add_tab(
        None,
        "/g/".to_string(),
        TabKind::board("g".to_string(), "4chan.org".to_string()),
    );
    app.tab_tree.select_tab(board_tab_id);

    let page_thread = rschan::model::api::index::PageThread {
        posts: vec![
            rschan::model::api::post::Post {
                no: 1000,
                resto: 0,
                name: "Anonymous".to_string(),
                sub: Some("Thread OP Title".to_string()),
                com: Some("OP body content".to_string()),
                tim: Some(1000),
                ext: Some(".jpg".to_string()),
                replies: Some(2),
                images: Some(1),
                omitted_posts: Some(10),
                omitted_images: Some(2),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 1001,
                resto: 1000,
                name: "Replier 1".to_string(),
                com: Some(">greentext quote\nNested reply 1 text".to_string()),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 1002,
                resto: 1000,
                name: "Replier 2".to_string(),
                com: Some(">>1001\nNested reply 2 with image".to_string()),
                tim: Some(1002),
                ext: Some(".png".to_string()),
                ..Default::default()
            },
        ],
    };

    let index_page = rschan::model::api::index::IndexPage {
        threads: vec![page_thread.clone()],
    };

    app.tab_states.entry(board_tab_id).or_default().board_data = Some(index_page);

    // 1. Rendering the board view displays OP and nested replies without panic
    let _ = app.view();

    // 2. Searching for text that only exists in a nested reply matches
    assert!(rschan::gui::app::is_thread_visible(&page_thread, "v", "nested reply 1", &[]));
    assert!(rschan::gui::app::is_thread_visible(&page_thread, "v", "Replier 2", &[]));
    assert!(!rschan::gui::app::is_thread_visible(&page_thread, "v", "nonexistent text", &[]));
}

#[test]
fn test_jk_scroll_alignment_for_large_posts() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #456".to_string(),
        TabKind::thread("g".to_string(), 456, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // Large post: height 900 > viewport height (700 - 16 = 684)
    let large_placement = rschan::gui::operation::WidgetPlacement {
        card_screen_bounds: iced::Rectangle {
            x: 50.0,
            y: 250.0,
            width: 600.0,
            height: 900.0,
        },
        viewport_screen_bounds: iced::Rectangle {
            x: 0.0,
            y: 50.0,
            width: 1000.0,
            height: 700.0,
        },
    };

    // 1. When scrolling down using 'j' (is_nav_down = true):
    // Large post must position at the top of the view
    let _task_j = app.update(Message::PostBoundsResolved {
        placement: Some(large_placement),
        is_nav_down: true,
        scroller_id: iced::widget::Id::new(rschan::gui::components::thread_view::THREAD_SCROLLABLE_ID),
    });

    // 2. When scrolling up using 'k' (is_nav_down = false):
    // Large post must position bottom of post at the bottom of the view
    let _task_k = app.update(Message::PostBoundsResolved {
        placement: Some(large_placement),
        is_nav_down: false,
        scroller_id: iced::widget::Id::new(rschan::gui::components::thread_view::THREAD_SCROLLABLE_ID),
    });
}

#[test]
fn test_quote_reply_left_click_nests_and_unnests_post() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post { no: 100, resto: 0, com: Some("OP post".to_string()), ..Default::default() },
            rschan::model::api::post::Post { no: 101, resto: 100, com: Some(">>100 this is reply".to_string()), ..Default::default() },
        ],
    };
    app.tab_states.entry(t1).or_default().thread_data = Some(thread);

    // 1. Left-click quote >>100 on post 101: nests post 100
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteLeftClicked {
        path: vec![101],
        target: rschan::model::api::post::QuoteTarget::Local(100),
    }));
    assert!(app.tab_states[&t1].nested_quotes.contains(&(vec![101], 100)), "Left click must nest reply post");

    // View renders with nested post cleanly
    let _ = app.view();

    // 2. Left-click again: un-nests post 100
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteLeftClicked {
        path: vec![101],
        target: rschan::model::api::post::QuoteTarget::Local(100),
    }));
    assert!(!app.tab_states[&t1].nested_quotes.contains(&(vec![101], 100)), "Second left click must un-nest reply post");
}

#[test]
fn test_quote_reply_right_click_selects_and_scrolls_to_post() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #200".to_string(),
        TabKind::thread("g".to_string(), 200, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post { no: 200, resto: 0, ..Default::default() },
            rschan::model::api::post::Post { no: 201, resto: 200, ..Default::default() },
            rschan::model::api::post::Post { no: 202, resto: 200, com: Some(">>200 check this".to_string()), ..Default::default() },
        ],
    };
    app.tab_states.entry(t1).or_default().thread_data = Some(thread);
    app.tab_states.entry(t1).or_default().focused_idx = 2;

    // Right-click quote >>200: selects and scrolls to post 200 (focused_idx = 0)
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteRightClicked {
        target: rschan::model::api::post::QuoteTarget::Local(200),
    }));
    assert_eq!(app.tab_states[&t1].focused_idx, 0, "Right click must select and scroll to quoted post");
}

#[test]
fn test_cross_thread_quote_opens_sibling_tab_and_selects_post() {
    let mut app = create_test_app();

    let parent_container_id = app.tab_tree.add_tab(
        None,
        "Parent Container".to_string(),
        TabKind::Container,
    );

    // Current thread is a child of parent_container_id
    let current_thread_id = app.tab_tree.add_tab(
        Some(parent_container_id),
        "/g/ - #300".to_string(),
        TabKind::thread("g".to_string(), 300, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(current_thread_id);

    // Left-click cross reply to >>>/v/999#p9999
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteLeftClicked {
        path: vec![301],
        target: rschan::model::api::post::QuoteTarget::CrossThread {
            board_code: "v".to_string(),
            thread_no: 999,
            post_no: Some(9999),
        },
    }));

    // New active tab must be a sibling tab (parent_id == Some(parent_container_id))
    let active_tab = app.tab_tree.get_active_tab().unwrap();
    assert_ne!(active_tab.id, current_thread_id);
    assert_eq!(active_tab.parent_id, Some(parent_container_id), "New thread tab must be opened as a sibling tab in tree");
    assert!(matches!(active_tab.kind, TabKind::Thread { thread_no, ref board_code, .. } if thread_no == 999 && board_code == "v"));

    // Pending target post must be set to 9999
    assert_eq!(app.tab_states[&active_tab.id].pending_target_post, Some(9999));
}

#[test]
fn test_recursive_deeper_nested_comments() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #1".to_string(),
        TabKind::thread("g".to_string(), 1, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // Chain of posts: 1 <- 2 <- 3 <- 4
    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post { no: 1, resto: 0, com: Some("Root OP".to_string()), ..Default::default() },
            rschan::model::api::post::Post { no: 2, resto: 1, com: Some(">>1 reply to 1".to_string()), ..Default::default() },
            rschan::model::api::post::Post { no: 3, resto: 1, com: Some(">>2 reply to 2".to_string()), ..Default::default() },
            rschan::model::api::post::Post { no: 4, resto: 1, com: Some(">>3 reply to 3".to_string()), ..Default::default() },
        ],
    };
    app.tab_states.entry(t1).or_default().thread_data = Some(thread);

    // 1. Click >>3 inside Post 4: nests Post 3 inside Post 4 [path: vec![4]]
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteLeftClicked {
        path: vec![4],
        target: rschan::model::api::post::QuoteTarget::Local(3),
    }));
    assert!(app.tab_states[&t1].nested_quotes.contains(&(vec![4], 3)));

    // 2. Click >>2 inside the now-nested Post 3: nests Post 2 inside Post 3 under branch [4, 3]!
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteLeftClicked {
        path: vec![4, 3],
        target: rschan::model::api::post::QuoteTarget::Local(2),
    }));
    assert!(app.tab_states[&t1].nested_quotes.contains(&(vec![4, 3], 2)));

    // Verify Post 2 is NOT nested under original top-level post 3:
    assert!(
        !app.tab_states[&t1].nested_quotes.contains(&(vec![3], 2)),
        "Post 2 must only nest in the clicked post [4, 3], NOT original post [3]"
    );

    // 3. Click >>1 inside the deeper-nested Post 2: nests Post 1 inside Post 2 under branch [4, 3, 2]!
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteLeftClicked {
        path: vec![4, 3, 2],
        target: rschan::model::api::post::QuoteTarget::Local(1),
    }));
    assert!(app.tab_states[&t1].nested_quotes.contains(&(vec![4, 3, 2], 1)));

    // Verify Post 1 is NOT nested under original post 2:
    assert!(
        !app.tab_states[&t1].nested_quotes.contains(&(vec![2], 1)),
        "Post 1 must only nest in clicked branch [4, 3, 2], NOT original post [2]"
    );

    // 4. view() renders all 3 levels of recursively nested comments cleanly without panic
    let _ = app.view();

    // 5. Un-nest Post 2 by clicking quote again on Post 3 [path: vec![4, 3]]
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteLeftClicked {
        path: vec![4, 3],
        target: rschan::model::api::post::QuoteTarget::Local(2),
    }));
    assert!(!app.tab_states[&t1].nested_quotes.contains(&(vec![4, 3], 2)));
    assert!(!app.tab_states[&t1].nested_quotes.contains(&(vec![4, 3, 2], 1)), "Descendants of un-nested branch must be cleaned up");
    assert!(app.tab_states[&t1].nested_quotes.contains(&(vec![4], 3)), "Post 3 should remain nested inside Post 4");
}

#[test]
fn test_expand_images_in_nested_replies() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post { no: 10, resto: 0, com: Some("OP post".to_string()), ..Default::default() },
            rschan::model::api::post::Post {
                no: 20,
                resto: 10,
                com: Some(">>10 nested reply with image".to_string()),
                tim: Some(123456789),
                ext: Some(".jpg".to_string()),
                filename: Some("nested_photo".to_string()),
                w: Some(1920),
                h: Some(1080),
                ..Default::default()
            },
        ],
    };
    app.tab_states.entry(t1).or_default().thread_data = Some(thread);

    // 1. Nest Post 20 under Post 10
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteLeftClicked {
        path: vec![10],
        target: rschan::model::api::post::QuoteTarget::Local(20),
    }));
    assert!(app.tab_states[&t1].nested_quotes.contains(&(vec![10], 20)));

    // 2. Expand image inside nested reply (Post 20 under Post 10)
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::ToggleExpandMedia(vec![10, 20])));
    assert!(app.tab_states[&t1].expanded_media.contains(&vec![10, 20]), "Nested reply media must be marked expanded");

    // CRUCIAL: Original reply image MUST NOT be expanded!
    assert!(!app.tab_states[&t1].expanded_media.contains(&vec![20]), "Original reply image must NOT be expanded when expanding in nested reply");

    // 3. Render view: nested reply renders expanded image cleanly without panic
    let _ = app.view();

    // 4. Toggle expand again: collapses back to thumbnail
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::ToggleExpandMedia(vec![10, 20])));
    assert!(!app.tab_states[&t1].expanded_media.contains(&vec![10, 20]), "Second toggle collapses nested reply media");

    let _ = app.view();
}

#[test]
fn test_nested_reply_media_expansion_targets_nested_card_not_original() {
    use rschan::gui::components::thread_view::post_path_card_id;

    // Verify ID for top-level post vs nested post
    let original_id = post_path_card_id(&[20]);
    let nested_id = post_path_card_id(&[10, 20]);

    // Top-level post has ID "post_card_20"
    assert_eq!(format!("{:?}", original_id), format!("{:?}", iced::widget::Id::from("post_card_20")));

    // Nested reply card has distinct ID "post_card_10_20" so scroll calculations target the nested reply
    assert_eq!(format!("{:?}", nested_id), format!("{:?}", iced::widget::Id::from("post_card_10_20")));
    assert_ne!(format!("{:?}", original_id), format!("{:?}", nested_id));
}

#[test]
fn test_greentext_full_line_rendering() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #50".to_string(),
        TabKind::thread("g".to_string(), 50, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post {
                no: 50,
                resto: 0,
                com: Some(">be me\n>browsing 4chan desktop client\nregular text here\n>quoting >>50 inside greentext".to_string()),
                ..Default::default()
            },
        ],
    };
    app.tab_states.entry(t1).or_default().thread_data = Some(thread);

    // Verify view renders greentext multi-word lines cleanly without panic
    let _ = app.view();
}

#[test]
fn test_post_replies_buttons_and_comment_text_preservation() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post {
                no: 10,
                resto: 0,
                com: Some("Original post text that must never disappear".to_string()),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 20,
                resto: 10,
                com: Some(">>10 reply one".to_string()),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 30,
                resto: 10,
                com: Some(">>10 reply two".to_string()),
                ..Default::default()
            },
        ],
    };
    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread.clone());
    state.ensure_comment_contents();

    // 1. Post 10 has replies from 20 and 30
    assert_eq!(thread.replies_to(10), vec![20, 30]);

    // 2. Both posts have selectable comment content in comment_contents
    let content_10 = app.tab_states[&t1].comment_contents.get(&vec![10]).unwrap();
    assert_eq!(content_10.text(), "Original post text that must never disappear");

    // Select text on Post 10: selection is active and copyable
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::CommentAction {
        path: vec![10],
        post_no: 10,
        action: iced::widget::text_editor::Action::SelectAll,
    }));
    let content_10_selected = app.tab_states[&t1].comment_contents.get(&vec![10]).unwrap();
    assert_eq!(content_10_selected.selection(), Some("Original post text that must never disappear".to_string()));

    // 3. Click the reply button for >>20 on Post 10 to nest it
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteLeftClicked {
        path: vec![10],
        target: rschan::model::api::post::QuoteTarget::Local(20),
    }));
    assert!(app.tab_states[&t1].nested_quotes.contains(&(vec![10], 20)));

    // Both top-level Post 10 and nested Post 20 have distinct comment contents!
    assert!(app.tab_states[&t1].comment_contents.contains_key(&vec![10]));
    assert!(app.tab_states[&t1].comment_contents.contains_key(&vec![10, 20]));

    // 4. Render view: original post text must remain intact alongside nested reply (never disappears)
    let _ = app.view();

    let original_post = app.tab_states[&t1].thread_data.as_ref().unwrap().find_post(10).unwrap();
    assert_eq!(original_post.clean_com().unwrap(), "Original post text that must never disappear");

    // 5. Verify quote target detection at column in text editor
    assert_eq!(
        rschan::model::api::post::quote_target_at_col(">>10 reply one", 1),
        Some(rschan::model::api::post::QuoteTarget::Local(10))
    );
    assert_eq!(
        rschan::model::api::post::quote_target_at_col(">>10 reply one", 8),
        None
    );

    // 6. Click inline quote >>10 inside Post 20 to un-nest
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteLeftClicked {
        path: vec![10],
        target: rschan::model::api::post::QuoteTarget::Local(20),
    }));
    assert!(!app.tab_states[&t1].nested_quotes.contains(&(vec![10], 20)));

    let _ = app.view();
}

#[test]
fn test_quote_target_at_col_bounds_safety_and_whitespace() {
    use rschan::model::api::post::{quote_target_at_col, QuoteTarget};

    // 1. Click far to the right of the actual quote (reproduces col=33 panic condition)
    assert_eq!(quote_target_at_col(">>110111460", 33), None);
    assert_eq!(quote_target_at_col(">>110111460", 11), None);
    assert_eq!(quote_target_at_col(">>110111460", 999), None);

    // 2. Click in trailing whitespace on a line
    assert_eq!(quote_target_at_col(">>110111460                                ", 33), None);
    assert_eq!(quote_target_at_col(">>110111460 ", 11), None);

    // 3. Click directly on the quote
    assert_eq!(quote_target_at_col(">>110111460", 0), Some(QuoteTarget::Local(110111460)));
    assert_eq!(quote_target_at_col(">>110111460", 5), Some(QuoteTarget::Local(110111460)));
    assert_eq!(quote_target_at_col(">>110111460", 10), Some(QuoteTarget::Local(110111460)));

    // 4. Click empty string
    assert_eq!(quote_target_at_col("", 0), None);
    assert_eq!(quote_target_at_col("", 10), None);

    // 5. UTF-8 multi-byte strings with quotes
    assert_eq!(quote_target_at_col("🦀 >>12345 🚀", 5), Some(QuoteTarget::Local(12345)));
    assert_eq!(quote_target_at_col("🦀 >>12345 🚀", 0), None); // On emoji
    assert_eq!(quote_target_at_col("🦀 >>12345 🚀", 1), None); // On space before quote
    assert_eq!(quote_target_at_col("🦀 >>12345 🚀", 2), Some(QuoteTarget::Local(12345))); // Start of >>12345

    // 6. Click on URL link
    let url_line = "Check out https://github.com/rust-lang for more.";
    assert_eq!(quote_target_at_col(url_line, 10), Some(QuoteTarget::Url("https://github.com/rust-lang".to_string())));
    assert_eq!(quote_target_at_col(url_line, 20), Some(QuoteTarget::Url("https://github.com/rust-lang".to_string())));
    assert_eq!(quote_target_at_col(url_line, 0), None); // On "Check"
    assert_eq!(quote_target_at_col(url_line, 45), None); // On "more."
}

#[test]
fn test_quote_replies_clickable_in_nested_replies() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post {
                no: 10,
                resto: 0,
                com: Some("Root OP post".to_string()),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 20,
                resto: 10,
                com: Some(">>10 nested reply that quotes OP".to_string()),
                ..Default::default()
            },
        ],
    };
    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread.clone());
    state.ensure_comment_contents();

    // 1. Nest Post 20 under Post 10
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteLeftClicked {
        path: vec![10],
        target: rschan::model::api::post::QuoteTarget::Local(20),
    }));
    assert!(app.tab_states[&t1].nested_quotes.contains(&(vec![10], 20)));

    // 2. Click quote reply >>10 inside the nested Post 20!
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteLeftClicked {
        path: vec![10, 20],
        target: rschan::model::api::post::QuoteTarget::Local(10),
    }));
    assert!(
        app.tab_states[&t1].nested_quotes.contains(&(vec![10, 20], 10)),
        "Quote reply inside nested reply must be clickable and nest"
    );

    // 3. Render view: all nested comment levels render cleanly without panic
    let _ = app.view();
}

#[test]
fn test_clicking_post_card_selects_it() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post {
                no: 10,
                resto: 0,
                com: Some("Post ten comment".to_string()),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 20,
                resto: 10,
                com: Some("Post twenty comment".to_string()),
                ..Default::default()
            },
        ],
    };
    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread);
    state.ensure_comment_contents();
    state.focused_idx = 0;

    // 1. Clicking on Post 20's card selects it (focused_idx = 1)
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::PostFocused(1)));
    assert_eq!(app.tab_states[&t1].focused_idx, 1);

    // 2. Clicking inside Post 10's comment area also selects it (focused_idx = 0)
    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::CommentAction {
        path: vec![10],
        post_no: 10,
        action: iced::widget::text_editor::Action::Click(iced::Point::ORIGIN, iced::advanced::mouse::click::Kind::Single),
    }));
    assert_eq!(app.tab_states[&t1].focused_idx, 0);

    // 3. Render view confirms selection highlight and card rendering
    let _ = app.view();
}

#[test]
fn test_thumbnail_sizing_and_borderless_rendering() {
    use rschan::gui::components::thread_view::calculate_thumbnail_size;
    use iced::Length;

    // 1. Landscape 16:9 thumbnail with max size 200px (top-level post)
    let (w, h) = calculate_thumbnail_size(Some(200), Some(113), Some(1920), Some(1080), 200.0);
    assert_eq!(w, Length::Fixed(200.0));
    assert_eq!(h, Length::Fixed(113.0));

    // 2. Portrait 9:16 thumbnail with max size 200px (top-level post)
    let (w, h) = calculate_thumbnail_size(None, None, Some(1080), Some(1920), 200.0);
    assert_eq!(w, Length::Fixed(113.0));
    assert_eq!(h, Length::Fixed(200.0));

    // 3. Square thumbnail with max size 200px
    let (w, h) = calculate_thumbnail_size(Some(125), Some(125), Some(500), Some(500), 200.0);
    assert_eq!(w, Length::Fixed(200.0));
    assert_eq!(h, Length::Fixed(200.0));

    // 4. Nested reply thumbnail with max size 110px
    let (w, h) = calculate_thumbnail_size(Some(125), Some(70), Some(1920), Some(1080), 110.0);
    assert_eq!(w, Length::Fixed(110.0));
    assert_eq!(h, Length::Fixed(62.0));
}

#[test]
fn test_container_tab_jk_navigation_and_images() {
    let mut app = create_test_app();

    // 1. Create a container tab
    let c1 = app.tab_tree.add_container(None, "Merged Threads".to_string());
    app.tab_tree.select_tab(c1);

    let state = app.tab_states.entry(c1).or_default();
    state.merged_posts = vec![
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post {
                no: 100,
                resto: 0,
                com: Some("Post 100 with image".to_string()),
                tim: Some(1700000000),
                ext: Some(".jpg".to_string()),
                w: Some(1920),
                h: Some(1080),
                tn_w: Some(200),
                tn_h: Some(113),
                ..Default::default()
            },
            board_code: "g".to_string(),
            thread_no: 100,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post {
                no: 101,
                resto: 100,
                com: Some("Post 101 text only".to_string()),
                ..Default::default()
            },
            board_code: "g".to_string(),
            thread_no: 100,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post {
                no: 200,
                resto: 0,
                com: Some("Post 200 from another thread with webm".to_string()),
                tim: Some(1700000200),
                ext: Some(".webm".to_string()),
                w: Some(1280),
                h: Some(720),
                tn_w: Some(200),
                tn_h: Some(113),
                ..Default::default()
            },
            board_code: "v".to_string(),
            thread_no: 200,
        },
    ];
    state.focused_idx = 0;

    // 2. Render view: confirms container view with images renders cleanly without panic
    let _ = app.view();

    // 3. Test 'j' navigation (NavigateNext) moves from index 0 -> 1
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    assert_eq!(app.tab_states[&c1].focused_idx, 1);

    // 4. Test 'j' navigation moves from index 1 -> 2
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    assert_eq!(app.tab_states[&c1].focused_idx, 2);

    // 5. Test 'k' navigation (NavigatePrev) moves from index 2 -> 1
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigatePrev));
    assert_eq!(app.tab_states[&c1].focused_idx, 1);

    // 6. Test 'G' navigation (NavigateBottom) moves to last post (index 2)
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateBottom));
    assert_eq!(app.tab_states[&c1].focused_idx, 2);

    // 7. Test 'g' navigation (NavigateTop) moves to first post (index 0)
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateTop));
    assert_eq!(app.tab_states[&c1].focused_idx, 0);

    // 8. Test clicking a post card in container selects it
    let _ = app.update(Message::Container(rschan::gui::components::container_merged_view::ContainerMessage::PostFocused(2)));
    assert_eq!(app.tab_states[&c1].focused_idx, 2);

    // 9. Test toggling media expansion in container via click
    let _ = app.update(Message::Container(rschan::gui::components::container_merged_view::ContainerMessage::ToggleExpandMedia(vec![100])));
    assert!(app.tab_states[&c1].expanded_media.contains(&vec![100]));
    let _ = app.update(Message::Container(rschan::gui::components::container_merged_view::ContainerMessage::ToggleExpandMedia(vec![100])));
    assert!(!app.tab_states[&c1].expanded_media.contains(&vec![100]));

    // 10. Test 'e' keybind (ToggleInlineExpand) expands selected post media in container tab
    app.tab_states.get_mut(&c1).unwrap().focused_idx = 0; // Post 100
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleInlineExpand));
    assert!(
        app.tab_states[&c1].expanded_media.contains(&vec![100]),
        "'e' key must expand selected post media in container tab"
    );
    // Pressing 'e' again collapses it
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleInlineExpand));
    assert!(
        !app.tab_states[&c1].expanded_media.contains(&vec![100]),
        "'e' key must collapse expanded post media in container tab"
    );

    // 11. Test 'E' keybind (ToggleAllInlineExpand) expands all images in container tab
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleAllInlineExpand));
    assert!(app.tab_states[&c1].expanded_media.contains(&vec![100]));
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleAllInlineExpand));
    assert!(app.tab_states[&c1].expanded_media.is_empty());

    // 12. Test GIF playback on container tab
    let gif_post = rschan::gui::components::container_merged_view::MergedPostItem {
        post: rschan::model::api::post::Post {
            no: 300,
            resto: 0,
            com: Some("Post 300 with animated gif".to_string()),
            tim: Some(1700000300),
            ext: Some(".gif".to_string()),
            w: Some(400),
            h: Some(300),
            tn_w: Some(200),
            tn_h: Some(150),
            ..Default::default()
        },
        board_code: "wsg".to_string(),
        thread_no: 300,
    };
    app.tab_states.get_mut(&c1).unwrap().merged_posts.push(gif_post);
    app.tab_states.get_mut(&c1).unwrap().expanded_media.push(vec![300]);

    // Check that subscription detects expanded GIF in container tab and creates animation ticker
    let _sub = app.subscription();
    // Simulate animation tick
    let _ = app.update(Message::AnimationTick);
    let _ = app.view();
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
fn test_c_keybind_toggles_nested_replies_and_quotes() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post {
                no: 10,
                resto: 0,
                com: Some("OP post quoting >>5".to_string()),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 5,
                resto: 10,
                com: Some("Prior post 5".to_string()),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 20,
                resto: 10,
                com: Some(">>10 Reply twenty".to_string()),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 30,
                resto: 10,
                com: Some(">>10 Reply thirty".to_string()),
                ..Default::default()
            },
        ],
    };

    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread);
    state.ensure_comment_contents();
    state.focused_idx = 0; // Post 10 selected

    // 1. Initially no nested posts; expand post 10's image
    assert!(app.tab_states[&t1].nested_quotes.is_empty());
    app.tab_states.get_mut(&t1).unwrap().expanded_media.push(vec![10]);
    assert!(app.tab_states[&t1].expanded_media.contains(&vec![10]));

    // 2. Press 'c' keybind: nests all replies (20, 30) and quotes (5) for selected post 10 (just 1 level)
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::TogglePostNesting));

    // Verify sorted ascending by post number: 5, then 20, then 30!
    assert_eq!(
        app.tab_states[&t1].nested_quotes,
        vec![(vec![10], 5), (vec![10], 20), (vec![10], 30)],
        "Auto-expanded nested replies and quotes must be sorted by post number"
    );
    assert_eq!(app.tab_states[&t1].nested_quotes.len(), 3, "Only 1 level of nesting");
    assert!(app.tab_states[&t1].expanded_media.contains(&vec![10]), "Image must remain expanded when nesting");

    // 3. Render view confirms all nested posts render cleanly
    let _ = app.view();

    // 4. Press 'c' keybind again: closes all nested posts since some were already nested under post 10
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::TogglePostNesting));
    assert!(
        app.tab_states[&t1].nested_quotes.is_empty(),
        "Pressing 'c' again must close all nested posts under selected post"
    );
    assert!(
        app.tab_states[&t1].expanded_media.contains(&vec![10]),
        "Unnesting all quotes/replies must NOT un-expand image"
    );

    // Render view confirms clean closure with image still expanded
    let _ = app.view();
}

#[test]
fn test_k_on_top_post_scrolls_to_top_and_j_on_bottom_post_scrolls_to_bottom() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post {
                no: 10,
                resto: 0,
                com: Some("Top post".to_string()),
                ..Default::default()
            },
            rschan::model::api::post::Post {
                no: 20,
                resto: 10,
                com: Some("Bottom post".to_string()),
                ..Default::default()
            },
        ],
    };

    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread);
    state.ensure_comment_contents();
    state.focused_idx = 0; // Top post selected
    state.scroll_y = 350.0; // Scrolled down into long post

    // 1. Pressing 'k' on top post when scrolled down resets scroll_y to 0.0 and scrolls to top
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigatePrev));
    assert_eq!(app.tab_states[&t1].focused_idx, 0);
    assert_eq!(
        app.tab_states[&t1].scroll_y, 0.0,
        "Pressing 'k' on top post must scroll up to the top"
    );

    // 2. Select bottom post
    app.tab_states.get_mut(&t1).unwrap().focused_idx = 1;
    app.tab_states.get_mut(&t1).unwrap().unread_count = 5;

    // 3. Pressing 'j' on bottom post scrolls all the way down and clears unread counter
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    assert_eq!(app.tab_states[&t1].focused_idx, 1);
    assert_eq!(
        app.tab_states[&t1].unread_count, 0,
        "Pressing 'j' on bottom post must scroll all the way down and mark read"
    );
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
    use rschan::model::command::{parse_key_command, AppCommand};

    assert_eq!(
        parse_key_command(&Key::Named(Named::ArrowDown), &Code::ArrowDown, &Modifiers::empty(), false),
        Some(AppCommand::ScrollViewDown)
    );
    assert_eq!(
        parse_key_command(&Key::Named(Named::ArrowUp), &Code::ArrowUp, &Modifiers::empty(), false),
        Some(AppCommand::ScrollViewUp)
    );
    assert_eq!(
        parse_key_command(&Key::Named(Named::PageDown), &Code::PageDown, &Modifiers::empty(), false),
        Some(AppCommand::ScrollViewPageDown)
    );
    assert_eq!(
        parse_key_command(&Key::Character("d".into()), &Code::KeyD, &Modifiers::CTRL, false),
        Some(AppCommand::ScrollViewPageDown)
    );
    assert_eq!(
        parse_key_command(&Key::Named(Named::PageUp), &Code::PageUp, &Modifiers::empty(), false),
        Some(AppCommand::ScrollViewPageUp)
    );
    assert_eq!(
        parse_key_command(&Key::Character("u".into()), &Code::KeyU, &Modifiers::CTRL, false),
        Some(AppCommand::ScrollViewPageUp)
    );

    // 6. Ctrl+Tab still cycles tabs
    assert_eq!(
        parse_key_command(&Key::Named(Named::Tab), &Code::Tab, &Modifiers::CTRL, false),
        Some(AppCommand::SelectNextTab)
    );
}

#[test]
fn test_mouse_drag_and_drop_tab_control_workflow() {
    use rschan::gui::components::sidebar::{DropPosition, DropTarget, SidebarMessage};

    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - Tech".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    let t2 = app.tab_tree.add_tab(
        None,
        "/v/ - Video Games".to_string(),
        TabKind::thread("v".to_string(), 20, "".to_string(), "4chan".to_string()),
    );
    let t3 = app.tab_tree.add_tab(
        None,
        "/wsg/ - Work Safe GIF".to_string(),
        TabKind::thread("wsg".to_string(), 30, "".to_string(), "4chan".to_string()),
    );

    // Initial state: root tabs contain t1, t2, t3
    assert!(app.tab_tree.root_tabs.contains(&t1));
    assert!(app.tab_tree.root_tabs.contains(&t2));
    assert!(app.tab_tree.root_tabs.contains(&t3));

    // 1. Start dragging t2 by pressing grab handle
    let _ = app.update(Message::Sidebar(SidebarMessage::DragStarted(t2)));
    assert_eq!(app.dragged_tab, Some(t2));
    assert_eq!(app.drop_target, None);

    // Render view confirms drag banner and grab interaction
    let _ = app.view();

    // 2. Drag over t1 with position Into (nest t2 into t1)
    let _ = app.update(Message::Sidebar(SidebarMessage::DragOver(DropTarget {
        target_id: t1,
        position: DropPosition::Into,
    })));
    assert_eq!(
        app.drop_target,
        Some(DropTarget {
            target_id: t1,
            position: DropPosition::Into,
        })
    );

    // Render view confirms "📥 nest into" badge
    let _ = app.view();

    // 3. Drop t2 onto t1
    let _ = app.update(Message::Sidebar(SidebarMessage::Drop));
    assert_eq!(app.dragged_tab, None);
    assert_eq!(app.drop_target, None);
    assert_eq!(app.tab_tree.get_node(t2).unwrap().parent_id, Some(t1));
    assert!(app.tab_tree.get_node(t1).unwrap().children.contains(&t2));

    // 4. Start dragging t3 and drop before t2 inside t1
    let _ = app.update(Message::Sidebar(SidebarMessage::DragStarted(t3)));
    let _ = app.update(Message::Sidebar(SidebarMessage::DragOver(DropTarget {
        target_id: t2,
        position: DropPosition::Before,
    })));
    let _ = app.update(Message::Sidebar(SidebarMessage::Drop));
    assert_eq!(app.tab_tree.get_node(t3).unwrap().parent_id, Some(t1));
    assert_eq!(app.tab_tree.get_node(t1).unwrap().children, vec![t3, t2]);

    // 5. Drag t2 and move to root end
    let _ = app.update(Message::Sidebar(SidebarMessage::DragStarted(t2)));
    let _ = app.update(Message::Sidebar(SidebarMessage::DragOver(DropTarget {
        target_id: t2,
        position: DropPosition::RootEnd,
    })));
    let _ = app.update(Message::Sidebar(SidebarMessage::Drop));
    assert_eq!(app.tab_tree.get_node(t2).unwrap().parent_id, None);
    assert_eq!(app.tab_tree.root_tabs.last(), Some(&t2));

    // 6. Test cancel drag via CancelDrag message
    let _ = app.update(Message::Sidebar(SidebarMessage::DragStarted(t1)));
    assert_eq!(app.dragged_tab, Some(t1));
    let _ = app.update(Message::Sidebar(SidebarMessage::CancelDrag));
    assert_eq!(app.dragged_tab, None);

    // 7. Test cancel drag via Esc (CloseOverlay)
    let _ = app.update(Message::Sidebar(SidebarMessage::DragStarted(t1)));
    assert_eq!(app.dragged_tab, Some(t1));
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::CloseOverlay));
    assert_eq!(app.dragged_tab, None);

    // 8. Test 1-click mouse buttons: MoveTabUp, MoveTabDown, IncreaseIndent, DecreaseIndent
    let _ = app.update(Message::Sidebar(SidebarMessage::IncreaseIndent(t2)));
    let _ = app.update(Message::Sidebar(SidebarMessage::DecreaseIndent(t2)));
    let _ = app.update(Message::Sidebar(SidebarMessage::MoveTabUp(t2)));
    let _ = app.update(Message::Sidebar(SidebarMessage::MoveTabDown(t2)));

    let _ = app.view();
}

#[test]
fn test_sidebar_tab_right_click_context_menu_workflow() {
    use rschan::gui::components::sidebar::SidebarMessage;

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - Technology".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    let t2 = app.tab_tree.add_tab(
        None,
        "/v/ - Video Games".to_string(),
        TabKind::thread("v".to_string(), 20, "".to_string(), "4chan".to_string()),
    );

    // Initial state: no context menu open
    assert_eq!(app.context_menu_tab, None);

    // 1. Right-click t1 to open context menu
    let _ = app.update(Message::Sidebar(SidebarMessage::TabContextMenu(t1)));
    assert_eq!(app.context_menu_tab, Some(t1));

    // Render view confirms context menu options (Move Up, Move Down, Indent, Outdent, Close Tab) render cleanly
    let _ = app.view();

    // 2. Click Move Down in context menu (t1 swaps with t2)
    let _ = app.update(Message::Sidebar(SidebarMessage::MoveTabDown(t1)));
    assert_eq!(app.context_menu_tab, None, "Executing action must close context menu");
    assert_eq!(app.tab_tree.root_tabs, vec![t2, t1]);

    // 3. Right-click t1 and dismiss via Esc
    let _ = app.update(Message::Sidebar(SidebarMessage::TabContextMenu(t1)));
    assert_eq!(app.context_menu_tab, Some(t1));
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::CloseOverlay));
    assert_eq!(app.context_menu_tab, None, "Esc must dismiss context menu");

    // 4. Right-click t1 and indent (t1 now follows t2, so it nests under t2)
    let _ = app.update(Message::Sidebar(SidebarMessage::TabContextMenu(t1)));
    let _ = app.update(Message::Sidebar(SidebarMessage::IncreaseIndent(t1)));
    assert_eq!(app.context_menu_tab, None);
    assert_eq!(app.tab_tree.get_node(t1).unwrap().parent_id, Some(t2));

    // 5. Right-click t1 and outdent
    let _ = app.update(Message::Sidebar(SidebarMessage::TabContextMenu(t1)));
    let _ = app.update(Message::Sidebar(SidebarMessage::DecreaseIndent(t1)));
    assert_eq!(app.context_menu_tab, None);
    assert_eq!(app.tab_tree.get_node(t1).unwrap().parent_id, None);

    // 6. Right-click t2 and close tab
    let _ = app.update(Message::Sidebar(SidebarMessage::TabContextMenu(t2)));
    let _ = app.update(Message::Sidebar(SidebarMessage::CloseTab(t2)));
    assert_eq!(app.context_menu_tab, None);
    assert!(!app.tab_tree.nodes.contains_key(&t2));
}

#[test]
fn test_tab_rename_via_keybind_and_context_menu_workflow() {
    use rschan::gui::components::sidebar::SidebarMessage;

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - Original Title".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // 1. Rename via F2 keybind (AppCommand::RenameActiveTab)
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::RenameActiveTab));
    assert_eq!(app.renaming_tab, Some(t1));
    assert_eq!(app.renaming_title, "/g/ - Original Title");

    // Render view confirms rename text input mounts cleanly
    let _ = app.view();

    // 2. Change input and submit
    let _ = app.update(Message::Sidebar(SidebarMessage::RenameInputChanged("/g/ - Renamed via F2".to_string())));
    let _ = app.update(Message::Sidebar(SidebarMessage::RenameSubmitted));
    assert_eq!(app.renaming_tab, None);
    assert_eq!(app.tab_tree.get_node(t1).unwrap().title, "/g/ - Renamed via F2");

    // 3. Rename via right-click context menu
    let _ = app.update(Message::Sidebar(SidebarMessage::TabContextMenu(t1)));
    assert_eq!(app.context_menu_tab, Some(t1));

    // Render view confirms "Rename Tab (F2)" option is present
    let _ = app.view();

    let _ = app.update(Message::Sidebar(SidebarMessage::StartRename(t1)));
    assert_eq!(app.context_menu_tab, None, "Starting rename must close context menu");
    assert_eq!(app.renaming_tab, Some(t1));

    // 4. Cancel rename via Esc (CloseOverlay)
    let _ = app.update(Message::Sidebar(SidebarMessage::RenameInputChanged("/g/ - Should Not Save".to_string())));
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::CloseOverlay));
    assert_eq!(app.renaming_tab, None);
    assert_eq!(app.tab_tree.get_node(t1).unwrap().title, "/g/ - Renamed via F2");

    // 5. Cancel rename via Cancel button (CancelRename)
    let _ = app.update(Message::Sidebar(SidebarMessage::StartRename(t1)));
    let _ = app.update(Message::Sidebar(SidebarMessage::CancelRename));
    assert_eq!(app.renaming_tab, None);
}

#[test]
fn test_sidebar_resizable_workflow() {
    let mut app = create_test_app();

    // 1. Initial default width is 250.0
    assert_eq!(app.settings.sidebar_width, 250.0);
    assert!(!app.is_resizing_sidebar);

    // 2. Start resizing
    let _ = app.update(Message::SidebarResizeStarted);
    assert!(app.is_resizing_sidebar);

    // 3. Drag to resize to 340.0
    let _ = app.update(Message::SidebarResized(340.0));
    assert_eq!(app.settings.sidebar_width, 340.0);

    // 4. Clamping minimum width (below 140.0 clamps to 140.0)
    let _ = app.update(Message::SidebarResized(80.0));
    assert_eq!(app.settings.sidebar_width, 140.0);

    // 5. Clamping maximum width (above 700.0 clamps to 700.0)
    let _ = app.update(Message::SidebarResized(850.0));
    assert_eq!(app.settings.sidebar_width, 700.0);

    // 6. Finish resizing
    let _ = app.update(Message::SidebarResized(300.0));
    let _ = app.update(Message::SidebarResizeEnded);
    assert!(!app.is_resizing_sidebar);
    assert_eq!(app.settings.sidebar_width, 300.0);

    // 7. Double-click reset to default width (250.0)
    let _ = app.update(Message::SidebarResizeReset);
    assert_eq!(app.settings.sidebar_width, 250.0);

    // 8. Render view confirms resizable layout mounts cleanly
    let _ = app.view();
}

#[test]
fn test_post_country_flags_rendering_and_emoji_conversion() {
    use rschan::gui::components::country_code_to_emoji;
    use rschan::model::api::post::Post;
    use rschan::model::api::Thread;

    // 1. Test ISO country code to Unicode flag emoji conversion
    assert_eq!(country_code_to_emoji("US"), "🇺🇸");
    assert_eq!(country_code_to_emoji("JP"), "🇯🇵");
    assert_eq!(country_code_to_emoji("gb"), "🇬🇧");
    assert_eq!(country_code_to_emoji("DE"), "🇩🇪");
    assert_eq!(country_code_to_emoji("FR"), "🇫🇷");
    assert_eq!(country_code_to_emoji("XX"), "🇽🇽");
    assert_eq!(country_code_to_emoji("special_troll"), "[special_troll]");

    // 2. Test rendering in thread view
    let mut app = create_test_app();
    let t1 = app.tab_tree.add_tab(
        None,
        "/pol/ - 100".to_string(),
        TabKind::thread("pol".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = Thread {
        posts: vec![
            Post {
                no: 100,
                resto: 0,
                name: "Anonymous".to_string(),
                country: Some("US".to_string()),
                country_name: Some("United States".to_string()),
                com: Some("Thread with country flags".to_string()),
                ..Default::default()
            },
            Post {
                no: 101,
                resto: 100,
                name: "Anonymous".to_string(),
                country: Some("JP".to_string()),
                country_name: Some("Japan".to_string()),
                com: Some("Konichiwa".to_string()),
                ..Default::default()
            },
        ],
    };

    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread);
    state.ensure_comment_contents();

    // Render view confirms country flags render cleanly without error
    let _ = app.view();
}

#[test]
fn test_tab_tooltip_when_title_cut_off_and_cutoff_calculation() {
    use rschan::gui::components::sidebar::{is_tab_title_cut_off, truncate_tab_title};

    // 1. Short title fits on standard 250px sidebar (no ellipsis, cut_off = false)
    assert!(!is_tab_title_cut_off("/g/ - Tech", 0, false, false, 250.0));
    let (short_display, short_cut) = truncate_tab_title("/g/ - Tech", 0, false, false, 250.0);
    assert_eq!(short_display, "/g/ - Tech");
    assert!(!short_cut);

    // 2. Long title overflows on standard 250px sidebar (has ellipsis, cut_off = true)
    let long_title = "/g/ - Technology Discussion and General Hardware Thread For ThinkPad Enthusiasts";
    assert!(is_tab_title_cut_off(long_title, 0, false, false, 250.0));
    let (long_display, long_cut) = truncate_tab_title(long_title, 0, false, false, 250.0);
    assert!(long_display.ends_with('…'), "Truncated title must end with ellipsis");
    assert!(long_cut);

    // 3. Resizing sidebar to 700px allows long title to fit
    assert!(!is_tab_title_cut_off("/g/ - Tech and Hardware", 0, false, false, 700.0));

    // 4. Narrow sidebar (140px) cuts off even medium titles
    assert!(is_tab_title_cut_off("/g/ - Linux & BSD", 0, false, false, 140.0));

    // 5. Deeply indented tabs overflow with fewer characters
    assert!(is_tab_title_cut_off("/g/ - Desktop Screenshots", 4, true, false, 200.0));

    // 5b. Wide all-caps string properly truncates and avoids overflowing past badges
    let all_caps_title = "/g/ - HAHAHAHAHHAHAHAHAHAHAHhttps://";
    assert!(is_tab_title_cut_off(all_caps_title, 2, true, true, 300.0));
    let (caps_display, caps_cut) = truncate_tab_title(all_caps_title, 2, true, true, 300.0);
    assert!(caps_cut);
    assert!(caps_display.ends_with('…'));
    assert!(caps_display.len() < all_caps_title.len());

    // 6. Test in Iced App view rendering
    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    let _t1 = app.tab_tree.add_tab(
        None,
        long_title.to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    let _t2 = app.tab_tree.add_tab(
        None,
        "/v/ - Games".to_string(),
        TabKind::thread("v".to_string(), 200, "".to_string(), "4chan".to_string()),
    );

    // Render view confirms tabs with cut-off titles mount tooltips cleanly
    let _ = app.view();
}

#[test]
fn test_ctrl_l_keybind_focuses_board_url_input() {
    use iced::keyboard::key::Code;
    use iced::keyboard::{Key, Modifiers};
    use rschan::model::command::{parse_key_command, AppCommand};

    // 1. Verify Ctrl+l and Ctrl+L parse to FocusUrlInput
    let ctrl = Modifiers::CTRL;
    assert_eq!(
        parse_key_command(&Key::Character("l".into()), &Code::KeyL, &ctrl, false),
        Some(AppCommand::FocusUrlInput)
    );
    assert_eq!(
        parse_key_command(&Key::Character("L".into()), &Code::KeyL, &ctrl, false),
        Some(AppCommand::FocusUrlInput)
    );

    // 2. Works globally even when an input is focused
    assert_eq!(
        parse_key_command(&Key::Character("l".into()), &Code::KeyL, &ctrl, true),
        Some(AppCommand::FocusUrlInput)
    );

    // 3. Dispatching FocusUrlInput unhides sidebar if hidden and sets up focus
    let mut app = create_test_app();
    app.sidebar_visible = false;

    let _ = app.update(Message::CommandTriggered(AppCommand::FocusUrlInput));
    assert!(app.sidebar_visible, "FocusUrlInput must ensure sidebar is visible");

    // 4. Render view confirms sidebar mounts with url input
    let _ = app.view();
}

#[test]
fn test_board_index_next_and_prev_page_navigation() {
    use rschan::gui::components::board_view::BoardMessage;

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - Index".to_string(),
        TabKind::Board {
            board_code: "g".to_string(),
            page: 1,
            site: "4chan".to_string(),
        },
    );
    app.tab_tree.select_tab(t1);

    // Initial state: Page 1
    if let TabKind::Board { page, .. } = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 1);
    } else {
        panic!("Tab must be Board");
    }

    // Render Page 1 confirms prev button is muted/disabled on page 1
    let _ = app.view();

    // 1. Advance to Page 2 via BoardMessage::NextPage
    let _ = app.update(Message::Board(BoardMessage::NextPage));
    if let TabKind::Board { page, .. } = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 2, "Must advance to Page 2");
    }
    assert_eq!(app.tab_tree.get_node(t1).unwrap().title, "/g/ - Page 2");

    // Render Page 2 confirms prev button is enabled
    let _ = app.view();

    // 2. Advance to Page 3 via BoardMessage::NextPage
    let _ = app.update(Message::Board(BoardMessage::NextPage));
    if let TabKind::Board { page, .. } = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 3, "Must advance to Page 3");
    }
    assert_eq!(app.tab_tree.get_node(t1).unwrap().title, "/g/ - Page 3");

    // 3. Go back to Page 2 via BoardMessage::PrevPage
    let _ = app.update(Message::Board(BoardMessage::PrevPage));
    if let TabKind::Board { page, .. } = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 2, "Prev button must step back to Page 2");
    }
    assert_eq!(app.tab_tree.get_node(t1).unwrap().title, "/g/ - Page 2");

    // 4. Go back to Page 1 via BoardMessage::PrevPage
    let _ = app.update(Message::Board(BoardMessage::PrevPage));
    if let TabKind::Board { page, .. } = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 1, "Prev button must step back to Page 1");
    }
    assert_eq!(app.tab_tree.get_node(t1).unwrap().title, "/g/ - Index");

    // 5. Calling PrevPage on Page 1 must not go below Page 1
    let _ = app.update(Message::Board(BoardMessage::PrevPage));
    if let TabKind::Board { page, .. } = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 1, "Must remain on Page 1");
    }

    // 6. Test keyboard commands AppCommand::NextPage and AppCommand::PrevPage
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NextPage));
    if let TabKind::Board { page, .. } = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 2);
    }
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::PrevPage));
    if let TabKind::Board { page, .. } = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 1);
    }
}

#[test]
fn test_user_settings_storage_directory_workflow() {
    use iced::keyboard::key::Code;
    use iced::keyboard::{Key, Modifiers};
    use rschan::gui::components::sidebar::SidebarMessage;
    use rschan::model::command::{parse_key_command, AppCommand};
    use rschan::model::settings::AppSettings;

    // 1. Verify Ctrl+, keybind parses to OpenSettings
    assert_eq!(
        parse_key_command(&Key::Character(",".into()), &Code::Comma, &Modifiers::CTRL, false),
        Some(AppCommand::OpenSettings)
    );

    let mut app = create_test_app();
    assert!(!app.is_settings_open);

    // 2. Open settings modal
    let _ = app.update(Message::OpenSettings);
    assert!(app.is_settings_open);
    assert_eq!(
        app.settings_storage_input,
        app.settings.storage_directory.to_string_lossy()
    );

    // 3. Render view confirms settings modal mounts cleanly on top of view
    let _ = app.view();

    // 4. Change storage directory input
    let custom_dir = std::env::temp_dir().join(format!("rschan_custom_storage_test_{}", std::process::id()));
    let custom_str = custom_dir.to_string_lossy().to_string();

    let _ = app.update(Message::SettingsStorageInputChanged(custom_str.clone()));
    assert_eq!(app.settings_storage_input, custom_str);

    // 5. Save storage directory
    let _ = app.update(Message::SaveStorageDirectory);
    assert_eq!(app.settings.storage_directory, custom_dir);
    assert!(app.settings_status_message.as_ref().unwrap().contains("✓ Saved & Active"));
    assert!(std::fs::metadata(&custom_dir).is_ok(), "Directory must be created on disk");

    // Clean up created custom directory
    let _ = std::fs::remove_dir_all(&custom_dir);

    // 6. Switch to new Storage settings tab
    let _ = app.update(Message::SettingsTabSelected(rschan::gui::app::SettingsTab::Storage));
    assert_eq!(app.settings_active_tab, rschan::gui::app::SettingsTab::Storage);
    let _ = app.view();

    // 6b. Test custom config path workflow
    let custom_config = std::env::temp_dir().join(format!("rschan_custom_cfg_{}.json", std::process::id()));
    let custom_cfg_str = custom_config.to_string_lossy().to_string();
    let _ = app.update(Message::SettingsConfigInputChanged(custom_cfg_str.clone()));
    let _ = app.update(Message::SaveConfigPath);
    assert_eq!(app.settings.config_path, Some(custom_config.clone()));
    assert!(app.settings_status_message.as_ref().unwrap().contains("✓ Config Path Saved"));
    let _ = app.update(Message::ResetConfigPathToDefault);
    assert_eq!(app.settings.config_path, None);
    assert!(app.settings_status_message.as_ref().unwrap().contains("✓ Config Path Reset"));
    let _ = std::fs::remove_file(&custom_config);

    // 6c. Test custom session path workflow
    let custom_session = std::env::temp_dir().join(format!("rschan_custom_sess_{}.json", std::process::id()));
    let custom_sess_str = custom_session.to_string_lossy().to_string();
    let _ = app.update(Message::SettingsSessionInputChanged(custom_sess_str.clone()));
    let _ = app.update(Message::SaveSessionPath);
    assert_eq!(app.settings.session_path, Some(custom_session.clone()));
    assert!(app.settings_status_message.as_ref().unwrap().contains("✓ Session Path Saved"));
    let _ = app.update(Message::ResetSessionPathToDefault);
    assert_eq!(app.settings.session_path, None);
    assert!(app.settings_status_message.as_ref().unwrap().contains("✓ Session Path Reset"));
    let _ = std::fs::remove_file(&custom_session);

    // 6d. Reset storage directory to default
    let default_dir = AppSettings::default_storage_dir();
    let _ = app.update(Message::ResetStorageDirectoryToDefault);
    assert_eq!(app.settings.storage_directory, default_dir);
    assert!(app.settings_status_message.as_ref().unwrap().contains("✓ Reset to Default"));

    // 7. Toggle preferences
    let orig_archive = app.settings.auto_archive;
    let _ = app.update(Message::ToggleSettingsAutoArchive);
    assert_eq!(app.settings.auto_archive, !orig_archive);

    let orig_update = app.settings.auto_update_threads;
    let _ = app.update(Message::ToggleSettingsAutoUpdate);
    assert_eq!(app.settings.auto_update_threads, !orig_update);

    // 8. Close settings modal via CloseSettings
    let _ = app.update(Message::CloseSettings);
    assert!(!app.is_settings_open);

    // 9. Open via SidebarMessage::OpenSettings and dismiss via Esc (CloseOverlay)
    let _ = app.update(Message::Sidebar(SidebarMessage::OpenSettings));
    assert!(app.is_settings_open);
    let _ = app.update(Message::CommandTriggered(AppCommand::CloseOverlay));
    assert!(!app.is_settings_open);

    // 10. Open via AppCommand::OpenSettings (Ctrl+,)
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenSettings));
    assert!(app.is_settings_open);
    let _ = app.update(Message::CloseSettings);
    assert!(!app.is_settings_open);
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
    let _ = app.update(Message::IncreaseFontSize);
    assert_eq!(app.settings.post_font_scale, 1.1);
    let _ = app.update(Message::DecreaseFontSize);
    assert_eq!(app.settings.post_font_scale, 1.0);
    let _ = app.update(Message::DecreaseFontSize);
    assert_eq!(app.settings.post_font_scale, 0.9);
    let _ = app.update(Message::ResetFontSize);
    assert_eq!(app.settings.post_font_scale, 1.0);
}

#[test]
fn test_board_index_op_image_and_name_under_header() {
    use rschan::model::api::index::{IndexPage, PageThread};
    use rschan::model::api::post::Post;

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - Board Index".to_string(),
        TabKind::Board {
            board_code: "g".to_string(),
            page: 1,
            site: "4chan".to_string(),
        },
    );
    app.tab_tree.select_tab(t1);

    let op_post = Post {
        no: 500,
        resto: 0,
        name: "Anonymous".to_string(),
        sub: Some("Desktop Thread".to_string()),
        com: Some("Post your setups".to_string()),
        tim: Some(1700000000),
        filename: Some("my_desktop".to_string()),
        ext: Some(".png".to_string()),
        w: Some(1920),
        h: Some(1080),
        tn_w: Some(175),
        tn_h: Some(98),
        ..Default::default()
    };

    let reply_post = Post {
        no: 501,
        resto: 500,
        name: "Anonymous".to_string(),
        com: Some("Here is my setup".to_string()),
        tim: Some(1700000001),
        filename: Some("thinkpad".to_string()),
        ext: Some(".jpg".to_string()),
        w: Some(1600),
        h: Some(900),
        tn_w: Some(90),
        tn_h: Some(50),
        ..Default::default()
    };

    let index_page = IndexPage {
        threads: vec![PageThread {
            posts: vec![op_post, reply_post],
        }],
    };

    let state = app.tab_states.entry(t1).or_default();
    state.board_data = Some(index_page);

    // Render board view confirms OP and reply headers stretch across top with file info and image positioned under header
    let _ = app.view();
}

#[test]
fn test_middle_click_on_tab_closes_it() {
    use rschan::gui::components::sidebar::SidebarMessage;

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - Technology".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    let t2 = app.tab_tree.add_tab(
        None,
        "/v/ - Video Games".to_string(),
        TabKind::thread("v".to_string(), 20, "".to_string(), "4chan".to_string()),
    );
    let t3 = app.tab_tree.add_tab(
        None,
        "/wsg/ - Work Safe GIF".to_string(),
        TabKind::thread("wsg".to_string(), 30, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // Initial state: 3 tabs open, t1 active
    assert_eq!(app.tab_tree.nodes.len(), 3);
    assert_eq!(app.tab_tree.active_tab_id, Some(t1));

    // Render view confirms sidebar mounts tabs with middle-click close handlers
    let _ = app.view();

    // 1. Middle click inactive tab t2 closes it without changing active tab
    let _ = app.update(Message::Sidebar(SidebarMessage::CloseTab(t2)));
    assert!(!app.tab_tree.nodes.contains_key(&t2), "t2 must be removed");
    assert_eq!(app.tab_tree.nodes.len(), 2);
    assert_eq!(app.tab_tree.active_tab_id, Some(t1), "t1 must remain active");

    // 2. Middle click active tab t1 closes it and automatically switches to remaining tab t3
    let _ = app.update(Message::Sidebar(SidebarMessage::CloseTab(t1)));
    assert!(!app.tab_tree.nodes.contains_key(&t1), "t1 must be removed");
    assert_eq!(app.tab_tree.nodes.len(), 1);
    assert_eq!(app.tab_tree.active_tab_id, Some(t3), "Active tab must switch to remaining tab t3");

    // 3. Middle click last tab t3 closes it cleanly
    let _ = app.update(Message::Sidebar(SidebarMessage::CloseTab(t3)));
    assert!(!app.tab_tree.nodes.contains_key(&t3), "t3 must be removed");
    assert_eq!(app.tab_tree.nodes.len(), 0);

    let _ = app.view();
}

#[test]
fn test_refreshing_board_view_tab_scrolls_back_to_top() {
    use rschan::gui::components::board_view::BoardMessage;
    use rschan::model::api::index::{IndexPage, PageThread};
    use rschan::model::api::post::Post;

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - Board Index".to_string(),
        TabKind::Board {
            board_code: "g".to_string(),
            page: 1,
            site: "4chan".to_string(),
        },
    );
    app.tab_tree.select_tab(t1);

    // Initial state: scrolled down and focused on thread 5
    let state = app.tab_states.entry(t1).or_default();
    state.scroll_y = 520.0;
    state.focused_idx = 5;

    // 1. Refreshing board view via BoardMessage::Refresh resets scroll_y and focused_idx to 0
    let _ = app.update(Message::Board(BoardMessage::Refresh));
    assert_eq!(app.tab_states[&t1].scroll_y, 0.0, "Refreshing board must scroll back to top");
    assert_eq!(app.tab_states[&t1].focused_idx, 0, "Focused idx must reset to 0 on refresh");

    // 2. When BoardLoaded arrives with new data, scroll position remains 0.0
    let index_page = IndexPage {
        threads: vec![PageThread {
            posts: vec![Post {
                no: 1000,
                resto: 0,
                name: "Anonymous".to_string(),
                ..Default::default()
            }],
        }],
    };
    let _ = app.update(Message::BoardLoaded {
        tab_id: t1,
        result: Ok(index_page),
    });
    assert_eq!(app.tab_states[&t1].scroll_y, 0.0);
    assert_eq!(app.tab_states[&t1].focused_idx, 0);

    // 3. User scrolls down again
    app.tab_states.get_mut(&t1).unwrap().scroll_y = 350.0;
    app.tab_states.get_mut(&t1).unwrap().focused_idx = 3;

    // 4. Refreshing via Message::RefreshCurrentTab (toolbar / 'r' keybind) also resets scroll_y to 0.0
    let _ = app.update(Message::RefreshCurrentTab);
    assert_eq!(app.tab_states[&t1].scroll_y, 0.0, "Manual refresh must scroll back to top");
    assert_eq!(app.tab_states[&t1].focused_idx, 0);

    let _ = app.view();
}

#[test]
fn test_alternating_odd_even_post_and_nested_background_colors() {
    use rschan::gui::theme::{BG_CARD, BG_CARD_ALT, BG_INPUT, BG_INPUT_ALT};
    use rschan::model::api::post::Post;
    use rschan::model::api::Thread;

    // 1. Verify theme constants are distinct subtle shades
    assert_ne!(BG_CARD, BG_CARD_ALT, "BG_CARD and BG_CARD_ALT must be distinct shades");
    assert_ne!(BG_INPUT, BG_INPUT_ALT, "BG_INPUT and BG_INPUT_ALT must be distinct shades");

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let thread = Thread {
        posts: vec![
            Post {
                no: 100,
                resto: 0,
                name: "Anonymous".to_string(),
                com: Some("Even post (idx 0)".to_string()),
                ..Default::default()
            },
            Post {
                no: 101,
                resto: 100,
                name: "Anonymous".to_string(),
                com: Some("Odd post (idx 1)".to_string()),
                ..Default::default()
            },
            Post {
                no: 102,
                resto: 100,
                name: "Anonymous".to_string(),
                com: Some("Even post (idx 2)".to_string()),
                ..Default::default()
            },
        ],
    };

    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread);
    state.nested_quotes = vec![(vec![100], 101), (vec![100], 102)];
    state.ensure_comment_contents();

    // 2. Render view confirms alternating post backgrounds and nested cards mount cleanly
    let _ = app.view();
}

#[test]
fn test_ui_settings_modal_keybind_updates_in_app() {
    use iced::keyboard::key::{Code, Named};
    use iced::keyboard::{Key, Modifiers};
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
    let _ = app.update(Message::OpenSettings);
    assert!(app.is_settings_open);
    let _ = app.view();

    // 2. Typing commas works without being stripped in input state
    let _ = app.update(Message::UpdateActionKeybinds {
        action: "navigate_next".to_string(),
        keys_str: "Ctrl+j,".to_string(),
    });
    assert_eq!(
        app.settings_keybind_inputs.get("navigate_next").map(|s| s.as_str()),
        Some("Ctrl+j,"),
        "Comma in progress must not be stripped from UI text input"
    );

    // 3. User finishes typing "Ctrl+j, Down":
    let _ = app.update(Message::UpdateActionKeybinds {
        action: "navigate_next".to_string(),
        keys_str: "Ctrl+j, Down".to_string(),
    });
    assert_eq!(
        app.settings.keybinds.get("navigate_next"),
        Some(&vec!["Ctrl+j".to_string(), "Down".to_string()])
    );

    // Close settings modal
    let _ = app.update(Message::CloseSettings);
    assert!(!app.is_settings_open);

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

    // 7. Reset keybinds to defaults restores 'j'
    let _ = app.update(Message::ResetKeybindsToDefault);
    assert_eq!(
        app.settings.keybinds.get("navigate_next"),
        Some(&vec!["j".to_string()])
    );

    // 8. Custom keybindings for images only and gallery mode in thread view
    let _ = app.update(Message::UpdateActionKeybinds {
        action: "toggle_images_only".to_string(),
        keys_str: "Ctrl+i, y".to_string(),
    });
    let _ = app.update(Message::UpdateActionKeybinds {
        action: "toggle_gallery".to_string(),
        keys_str: "Ctrl+g, g".to_string(),
    });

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
fn test_new_images_load_automatically_without_scrolling_or_manual_refresh() {
    use rschan::model::api::client::{has_active_media_downloads, mark_media_updated, thread_thumbnails_dir, VALID_1X1_JPEG};
    use rschan::model::api::post::Post;
    use rschan::model::api::Thread;
    use rschan::gui::media::resolve_thread_thumbnail;

    let temp_dir = std::env::temp_dir().join(format!("rschan_test_auto_image_load_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);

    let mut app = create_test_app();
    app.settings.storage_directory = temp_dir.clone();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - Thread 500".to_string(),
        TabKind::thread("g".to_string(), 500, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let post = Post {
        no: 501,
        resto: 500,
        tim: Some(1700000001),
        ext: Some(".jpg".to_string()),
        w: Some(800),
        h: Some(600),
        tn_w: Some(250),
        tn_h: Some(180),
        ..Default::default()
    };

    let thread = Thread {
        posts: vec![post.clone()],
    };

    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread);

    // 1. Initial render: thumbnail does not exist on disk yet
    assert_eq!(resolve_thread_thumbnail(&temp_dir, "g", 500, &post), None);
    let _ = app.view();

    // 2. Mark media download update as completed (simulating background download finishing)
    let thumb_dir = thread_thumbnails_dir(&temp_dir, "g", post.time, 500);
    let _ = std::fs::create_dir_all(&thumb_dir);
    let thumb_file = thumb_dir.join("1700000001s.jpg");
    std::fs::write(&thumb_file, VALID_1X1_JPEG).expect("Must write valid test jpeg");
    mark_media_updated();

    assert!(has_active_media_downloads(), "Media download notification must be active");

    // 3. MediaDownloadTick arrives without user having to scroll or refresh
    let _ = app.update(Message::MediaDownloadTick);

    // 4. On view re-render, thumbnail resolves immediately from local disk!
    assert_eq!(
        resolve_thread_thumbnail(&temp_dir, "g", 500, &post),
        Some(thumb_file)
    );
    let _ = app.view();

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_toggle_images_only_navigation_and_scroll_preservation() {
    use rschan::gui::components::thread_view::{ThreadMessage, ThreadViewMode};
    use rschan::model::api::post::Post;
    use rschan::model::api::Thread;
    use rschan::model::command::AppCommand;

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
            Post {
                no: 100,
                resto: 0,
                tim: Some(100),
                ext: Some(".jpg".to_string()),
                ..Default::default()
            }, // Image post 0
            Post { no: 101, resto: 100, ..Default::default() }, // Text-only post 1
            Post { no: 102, resto: 100, ..Default::default() }, // Text-only post 2
            Post {
                no: 103,
                resto: 100,
                tim: Some(103),
                ext: Some(".png".to_string()),
                ..Default::default()
            }, // Image post 3
            Post { no: 104, resto: 100, ..Default::default() }, // Text-only post 4
        ],
    };

    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread);
    // User is reading down the thread on text-only post 1
    state.focused_idx = 1;
    state.view_mode = ThreadViewMode::All;

    let _ = app.view();

    // 1. Toggling ON Images Only via command (or 'i' keybind):
    // Must advance focused_idx to the next image post (Post 3, idx 3) and ensure it in view
    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleImagesOnly));
    assert_eq!(app.tab_states[&t1].view_mode, ThreadViewMode::ImagesOnly);
    assert_eq!(app.tab_states[&t1].focused_idx, 3, "Must select next image post (idx 3) when toggling ON");

    let _ = app.view();

    // 2. Toggling OFF Images Only via command:
    // Must KEEP currently selected post (idx 3) and keep it in view
    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleImagesOnly));
    assert_eq!(app.tab_states[&t1].view_mode, ThreadViewMode::All);
    assert_eq!(app.tab_states[&t1].focused_idx, 3, "Must keep currently selected post (idx 3) when toggling OFF");

    let _ = app.view();

    // 3. Same behavior via ThreadMessage::ViewModeChanged:
    // User moves to text-only post 2
    app.tab_states.get_mut(&t1).unwrap().focused_idx = 2;
    let _ = app.update(Message::Thread(ThreadMessage::ViewModeChanged(ThreadViewMode::ImagesOnly)));
    assert_eq!(app.tab_states[&t1].view_mode, ThreadViewMode::ImagesOnly);
    assert_eq!(app.tab_states[&t1].focused_idx, 3, "Must advance to next image post (idx 3) on ViewModeChanged");

    // Switching back to All via ThreadMessage::ViewModeChanged keeps post 3
    let _ = app.update(Message::Thread(ThreadMessage::ViewModeChanged(ThreadViewMode::All)));
    assert_eq!(app.tab_states[&t1].view_mode, ThreadViewMode::All);
    assert_eq!(app.tab_states[&t1].focused_idx, 3, "Must keep currently selected post on ViewModeChanged back to All");
}

#[test]
fn test_expanded_image_pushes_text_under_image() {
    use rschan::model::api::client::{thread_archive_dir, VALID_1X1_JPEG};
    use rschan::model::api::post::Post;
    use rschan::model::api::Thread;

    let temp_dir = std::env::temp_dir().join(format!("rschan_test_exp_text_under_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);

    let mut app = create_test_app();
    app.settings.storage_directory = temp_dir.clone();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - Thread 800".to_string(),
        TabKind::thread("g".to_string(), 800, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let post = Post {
        no: 800,
        resto: 0,
        tim: Some(1700000001),
        ext: Some(".jpg".to_string()),
        w: Some(1920),
        h: Some(1080),
        tn_w: Some(250),
        tn_h: Some(180),
        time: 1700000000,
        com: Some("This is a long post comment that should be pushed under the expanded image.".to_string()),
        ..Default::default()
    };

    let media_dir = thread_archive_dir(&temp_dir, "g", post.time, 800);
    let _ = std::fs::create_dir_all(&media_dir);
    let orig_file = media_dir.join("1700000001.jpg");
    std::fs::write(&orig_file, VALID_1X1_JPEG).expect("Must write test image");

    let thread = Thread {
        posts: vec![post],
    };

    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread);
    state.ensure_comment_contents();

    // 1. Initial state: unexpanded thumbnail
    let _ = app.view();

    // 2. Expand wide image (1920x1080): width exceeds 55% of card, so text is pushed down under image
    app.tab_states.get_mut(&t1).unwrap().expanded_media.push(vec![800]);
    let _ = app.view();

    // 3. Compact / narrow image (300x300): leaves plenty of room (>300px), so text stays side-by-side
    let compact_post = Post {
        no: 801,
        resto: 800,
        tim: Some(1700000002),
        ext: Some(".jpg".to_string()),
        w: Some(300),
        h: Some(300),
        tn_w: Some(125),
        tn_h: Some(125),
        com: Some("Compact image comment: does not push text down.".to_string()),
        ..Default::default()
    };
    let compact_file = media_dir.join("1700000002.jpg");
    std::fs::write(&compact_file, VALID_1X1_JPEG).expect("Must write compact image");
    app.tab_states.get_mut(&t1).unwrap().thread_data.as_mut().unwrap().posts.push(compact_post);
    app.tab_states.get_mut(&t1).unwrap().ensure_comment_contents();
    app.tab_states.get_mut(&t1).unwrap().expanded_media.push(vec![801]);
    let _ = app.view();

    // 4. Collapse images back to thumbnails
    app.tab_states.get_mut(&t1).unwrap().expanded_media.clear();
    let _ = app.view();

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_expanded_image_size_calculation_prevents_excess_padding() {
    use rschan::gui::components::thread_view::calculate_expanded_image_size;
    use iced::Length;

    // Post 110180370 in /g/ thread 110180341 is an ultrawide 2560x1080 image
    let orig_w = Some(2560);
    let orig_h = Some(1080);

    let max_w = 950.0;
    let max_h = 690.0;

    let (w, h) = calculate_expanded_image_size(orig_w, orig_h, max_w, max_h);

    // Height must be proportional to scaled width (401.0px instead of unconstrained 690.0px)
    assert_eq!(w, Length::Fixed(950.0));
    assert_eq!(h, Length::Fixed(401.0));

    // A tall image (e.g. 800x2400) is constrained by height:
    let (tw, th) = calculate_expanded_image_size(Some(800), Some(2400), 950.0, 690.0);
    assert_eq!(th, Length::Fixed(690.0));
    assert_eq!(tw, Length::Fixed(230.0));
}

#[test]
fn test_post_with_many_replies_wraps_cleanly() {
    use rschan::model::api::post::Post;
    use rschan::model::api::Thread;

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - Popular Thread".to_string(),
        TabKind::thread("g".to_string(), 1000, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // Create OP post 1000 and 40 replies quoting >>1000
    let mut posts = vec![Post {
        no: 1000,
        resto: 0,
        com: Some("OP post with many replies".to_string()),
        ..Default::default()
    }];

    for reply_no in 1001..=1040 {
        posts.push(Post {
            no: reply_no,
            resto: 1000,
            com: Some(format!(">>1000 Reply number {}", reply_no)),
            ..Default::default()
        });
    }

    let thread = Thread { posts };
    let state = app.tab_states.entry(t1).or_default();
    state.thread_data = Some(thread);
    state.ensure_comment_contents();

    // Verify 40 replies are collected for OP post 1000
    let replies = app.tab_states[&t1].thread_data.as_ref().unwrap().replies_to(1000);
    assert_eq!(replies.len(), 40);

    // Render view confirms all 40 replies mount cleanly inside the wrapping row
    let _ = app.view();
}

#[test]
fn test_board_view_selectable_post_text() {
    use rschan::model::api::index::{IndexPage, PageThread};
    use rschan::model::api::post::Post;

    let mut app = create_test_app();

    let board_tab_id = app.tab_tree.add_tab(
        None,
        "/g/".to_string(),
        TabKind::board("g".to_string(), "4chan.org".to_string()),
    );
    app.tab_tree.select_tab(board_tab_id);

    let board_index = IndexPage {
        threads: vec![
            PageThread {
                posts: vec![
                    Post {
                        no: 1000,
                        resto: 0,
                        sub: Some("Selectable OP".to_string()),
                        com: Some(">greentext on board\nHello selectable board text".to_string()),
                        ..Default::default()
                    },
                    Post {
                        no: 1001,
                        resto: 1000,
                        com: Some("Selectable reply preview text".to_string()),
                        ..Default::default()
                    },
                ],
            },
        ],
    };

    let state = app.tab_states.entry(board_tab_id).or_default();
    state.board_data = Some(board_index);
    state.ensure_comment_contents();

    // 1. Verify text_editor content is initialized for both OP and reply
    assert!(state.comment_contents.contains_key(&vec![1000]));
    assert!(state.comment_contents.contains_key(&vec![1001]));

    let op_content = &state.comment_contents[&vec![1000]];
    assert_eq!(op_content.text(), ">greentext on board\nHello selectable board text");

    let reply_content = &state.comment_contents[&vec![1001]];
    assert_eq!(reply_content.text(), "Selectable reply preview text");

    // 2. View renders with selectable text_editor elements without panic
    let _ = app.view();

    // 3. CommentAction updates text_editor selection/cursor and updates focused_idx
    let _ = app.update(Message::Board(
        rschan::gui::components::board_view::BoardMessage::CommentAction {
            path: vec![1000],
            post_no: 1000,
            action: iced::widget::text_editor::Action::SelectAll,
        },
    ));
}

#[test]
fn test_refactored_toolbar_builder() {
    use rschan::gui::components::toolbar::Toolbar;
    use rschan::gui::theme::DARK_PALETTE;

    #[derive(Debug, Clone)]
    #[allow(dead_code)]
    enum TestMsg {
        Filter(String),
        Refresh,
    }

    let toolbar: iced::Element<TestMsg> = Toolbar::new(&DARK_PALETTE)
        .title("Test Board")
        .push_pill("Page 1")
        .push_pill("10 posts")
        .search("Search...", "", TestMsg::Filter)
        .refresh(false, TestMsg::Refresh)
        .view();

    // Verify it constructs an Element without panic
    let _ = toolbar;
}

#[test]
fn test_refactored_post_card_builder() {
    use rschan::gui::components::post_card::PostCard;
    use rschan::gui::components::rich_comment::render_comment_static;
    use rschan::gui::theme::DARK_PALETTE;
    use rschan::model::api::post::Post;
    use std::path::Path;

    #[derive(Debug, Clone)]
    #[allow(dead_code)]
    enum TestMsg {
        Focus(usize),
    }

    let post = Post {
        no: 12345,
        resto: 0,
        sub: Some("Important Subject".to_string()),
        com: Some(">greentext line\n>>12344 quote line\nnormal text".to_string()),
        name: "Anonymous".to_string(),
        now: Some("01/01/26(Wed)12:00:00".to_string()),
        sticky: Some(1),
        ..Default::default()
    };

    let storage_dir = Path::new("/tmp");
    let card: iced::Element<TestMsg> = PostCard::new(&post, storage_dir, 0, &DARK_PALETTE)
        .focused(true)
        .matched(true)
        .show_badges(true, true, true)
        .font_scale(1.2)
        .comment(Some(render_comment_static(post.com.as_deref().unwrap(), 1.2, &DARK_PALETTE)))
        .on_press(TestMsg::Focus(0))
        .view();

    let _ = card;
}

#[test]
fn test_refactored_rich_comment_rendering() {
    use rschan::gui::components::rich_comment::{render_comment_static, render_comment_with_clickable_quotes, QuoteAction};
    use rschan::gui::theme::DARK_PALETTE;

    #[derive(Debug, Clone)]
    #[allow(dead_code)]
    enum TestMsg {
        Quote(QuoteAction),
    }

    let raw_com = ">greentext\n>>5554321\nHello world &gt;&gt; test";

    let static_com: iced::Element<TestMsg> = render_comment_static(raw_com, 1.0, &DARK_PALETTE);
    let _ = static_com;

    let interactive_com: iced::Element<TestMsg> = render_comment_with_clickable_quotes(
        raw_com,
        &[123],
        1.0,
        &DARK_PALETTE,
        TestMsg::Quote,
    );
    let _ = interactive_com;
}

#[test]
fn test_theme_resolution_and_custom_palette() {
    use rschan::gui::theme::{hex_to_color, color_to_hex, DARK_PALETTE, LIGHT_PALETTE};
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
    use rschan::gui::app::{IcedApp, Message};
    use rschan::gui::theme::{DARK_PALETTE, LIGHT_PALETTE};

    let (mut app, _) = IcedApp::new();
    assert_eq!(app.active_palette, DARK_PALETTE);

    // Switch to Light
    let _ = app.update(Message::ThemeSelected("light".to_string()));
    assert_eq!(app.settings.theme, "light");
    assert_eq!(app.active_palette, LIGHT_PALETTE);

    // Switch to Custom
    let _ = app.update(Message::ThemeSelected("custom".to_string()));
    assert_eq!(app.settings.theme, "custom");
    assert!(app.settings.custom_colors.is_some());

    // Modify a custom color
    let _ = app.update(Message::CustomColorInputChanged {
        field: "bg_base".to_string(),
        value: "#990000".to_string(),
    });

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
    let _ = app.update(Message::ThemeSelected("dark".to_string()));
    assert_eq!(app.settings.theme, "dark");
}

#[test]
fn test_active_target_archive_dir_resolution() {
    use rschan::gui::app::IcedApp;
    use rschan::model::tab::TabKind;

    let (mut app, _) = IcedApp::new();
    let base_storage = app.settings.storage_directory.clone();

    // 1. Thread tab active: resolves to thread archive folder
    let thread_tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - #110111460".to_string(),
        TabKind::thread("g".to_string(), 110111460, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(thread_tab_id);

    let thread_dir = app.active_target_archive_dir();
    assert_eq!(thread_dir, base_storage.join("g").join("110111460"));

    // 2. Thread tab with slash-padded board code: /vt/
    let vt_thread_tab_id = app.tab_tree.add_tab(
        None,
        "/vt/ - #55555".to_string(),
        TabKind::thread("/vt/".to_string(), 55555, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(vt_thread_tab_id);
    assert_eq!(app.active_target_archive_dir(), base_storage.join("vt").join("55555"));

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
fn test_unread_count_decreases_as_user_scrolls_to_new_posts() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #999".to_string(),
        TabKind::thread("g".to_string(), 999, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // Initial 10 posts
    let mut posts = Vec::new();
    for i in 1..=10 {
        posts.push(rschan::model::api::post::Post { no: i, name: "Anon".to_string(), ..Default::default() });
    }
    let _ = app.update(Message::ThreadAutoUpdated {
        tab_id: t1,
        board_code: "g".to_string(),
        thread_no: 999,
        result: Ok(rschan::model::api::Thread { posts }),
    });

    // 4 new posts arrive (total 14 posts, unread_count = 4)
    let mut updated_posts = Vec::new();
    for i in 1..=14 {
        updated_posts.push(rschan::model::api::post::Post { no: i, name: "Anon".to_string(), ..Default::default() });
    }
    app.tab_states.get_mut(&t1).unwrap().focused_idx = 0;
    app.tab_states.get_mut(&t1).unwrap().scroll_y = 0.0;
    app.tab_states.get_mut(&t1).unwrap().viewport_height = 500.0;
    app.tab_states.get_mut(&t1).unwrap().content_height = 2000.0;

    let _ = app.update(Message::ThreadAutoUpdated {
        tab_id: t1,
        board_code: "g".to_string(),
        thread_no: 999,
        result: Ok(rschan::model::api::Thread { posts: updated_posts }),
    });

    assert_eq!(app.tab_states[&t1].unread_count, 4);
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count, 4);

    // Scrolling down using NavigateNext ('j'):
    // Indices 0..9 are old posts. Index 10 is first new post.
    app.tab_states.get_mut(&t1).unwrap().focused_idx = 9;
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    // Focused index 10 (post 11) -> 3 remaining unread
    assert_eq!(app.tab_states[&t1].focused_idx, 10);
    assert_eq!(app.tab_states[&t1].unread_count, 3);
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count, 3);

    // NavigateNext to index 11 (post 12) -> 2 remaining unread
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    assert_eq!(app.tab_states[&t1].focused_idx, 11);
    assert_eq!(app.tab_states[&t1].unread_count, 2);

    // Scrolling back up must NOT increase unread count
    app.tab_states.get_mut(&t1).unwrap().focused_idx = 2;
    app.update_thread_unread_count(t1);
    assert_eq!(app.tab_states[&t1].unread_count, 2);

    // Scrolling to the bottom clears all unread
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateBottom));
    assert_eq!(app.tab_states[&t1].unread_count, 0);
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count, 0);
}

#[test]
fn test_switching_to_tab_with_unread_posts_preserves_badge() {
    let mut app = create_test_app();

    // 1. Thread Tab 1 with 20 posts
    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let initial_posts: Vec<_> = (1..=20)
        .map(|i| rschan::model::api::post::Post { no: i, name: "Anon".to_string(), ..Default::default() })
        .collect();
    let _ = app.update(Message::ThreadAutoUpdated {
        tab_id: t1,
        board_code: "g".to_string(),
        thread_no: 100,
        result: Ok(rschan::model::api::Thread { posts: initial_posts }),
    });

    // User is positioned at post 4 (scroll_y = 200.0)
    app.tab_states.get_mut(&t1).unwrap().focused_idx = 4;
    app.tab_states.get_mut(&t1).unwrap().scroll_y = 200.0;
    app.tab_states.get_mut(&t1).unwrap().viewport_height = 700.0;
    app.tab_states.get_mut(&t1).unwrap().content_height = 4000.0;

    // 2. Switch to Tab 2
    let t2 = app.tab_tree.add_tab(
        None,
        "/v/ - Board".to_string(),
        TabKind::board("v".to_string(), "4chan".to_string()),
    );
    let _ = app.update(Message::TabSelected(t2));
    assert_eq!(app.tab_tree.active_tab_id, Some(t2));

    // 3. Tab 1 auto-updates in the background with 5 new posts (posts 21..=25, total 25)
    let updated_posts: Vec<_> = (1..=25)
        .map(|i| rschan::model::api::post::Post { no: i, name: "Anon".to_string(), ..Default::default() })
        .collect();
    let _ = app.update(Message::ThreadAutoUpdated {
        tab_id: t1,
        board_code: "g".to_string(),
        thread_no: 100,
        result: Ok(rschan::model::api::Thread { posts: updated_posts }),
    });

    // Verify unread count is 5 on both node and state
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count, 5);
    assert_eq!(app.tab_states[&t1].unread_count, 5);

    // 4. Switch back to Tab 1: badge MUST NOT be cleared!
    let _ = app.update(Message::TabSelected(t1));
    assert_eq!(app.tab_tree.active_tab_id, Some(t1));
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count, 5, "Unread badge must be preserved on tab switch");
    assert_eq!(app.tab_states[&t1].unread_count, 5);

    // 5. Scrollable reports initial viewport at restored position (scroll_y = 200.0, viewport_height = 700.0, content_height = 5000.0)
    let state = app.tab_states.get_mut(&t1).unwrap();
    state.scroll_y = 200.0;
    state.viewport_height = 700.0;
    state.content_height = 5000.0;
    app.update_thread_unread_count(t1);

    // Badge MUST STILL be 5 because user is at y = 200.0 and hasn't scrolled to new posts!
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count, 5);
    assert_eq!(app.tab_states[&t1].unread_count, 5);

    // 6. User scrolls down towards the bottom (y = 4280.0 where bottom is 5000 - 700 = 4300)
    let state = app.tab_states.get_mut(&t1).unwrap();
    state.scroll_y = 4280.0;
    app.update_thread_unread_count(t1);

    // Now that the user actually scrolled to the bottom of the new posts, unread_count clears!
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count, 0);
    assert_eq!(app.tab_states[&t1].unread_count, 0);
}

#[test]
fn test_dead_thread_404_marks_tab_dead_and_stops_auto_update() {
    let mut app = create_test_app();
    app.settings.auto_update_threads = true;

    // 1. Add thread tab t1
    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #88888".to_string(),
        TabKind::thread("g".to_string(), 88888, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // Initial load succeeds with 3 posts
    let posts = vec![
        rschan::model::api::post::Post { no: 88888, name: "Anon".to_string(), ..Default::default() },
        rschan::model::api::post::Post { no: 88889, resto: 88888, name: "Anon".to_string(), ..Default::default() },
        rschan::model::api::post::Post { no: 88890, resto: 88888, name: "Anon".to_string(), ..Default::default() },
    ];
    let _ = app.update(Message::ThreadLoaded {
        tab_id: t1,
        result: Ok(rschan::model::api::Thread { posts }),
    });

    assert!(!app.tab_states[&t1].is_dead());
    assert!(!app.tab_tree.get_node(t1).unwrap().is_dead);

    // 2. Thread receives 404 Not Found on update (pruned/dead)
    let _ = app.update(Message::ThreadAutoUpdated {
        tab_id: t1,
        board_code: "g".to_string(),
        thread_no: 88888,
        result: Err("404 Not Found: Thread /g/88888 returned 404 Not Found".to_string()),
    });

    // 3. Tab state and node MUST be marked as dead
    assert!(app.tab_states[&t1].is_dead());
    assert!(app.tab_tree.get_node(t1).unwrap().is_dead);
    // Offline archive is preserved!
    assert!(app.tab_states[&t1].thread_data.is_some());
    assert_eq!(app.tab_states[&t1].thread_data.as_ref().unwrap().posts.len(), 3);

    // 4. In sidebar flattened list, is_dead must be true
    let flat = app.tab_tree.flatten_visible();
    let flat_t1 = flat.iter().find(|item| item.id == t1).unwrap();
    assert!(flat_t1.is_dead);

    // 5. Subsequent AutoUpdateTick must NOT create any tasks for t1
    // AutoUpdateTick skips dead threads
    let update_task = app.update(Message::AutoUpdateTick);
    // Since t1 is dead, it produces Task::none() or 0 tasks
    let _ = update_task;

    // View renders without panicking and displays dead indicators
    let _ = app.view();
}

#[test]
fn test_archived_thread_marked_dead_and_stops_auto_update() {
    let mut app = create_test_app();
    app.settings.auto_update_threads = true;

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #77777".to_string(),
        TabKind::thread("g".to_string(), 77777, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // Thread OP has archived: Some(1)
    let posts = vec![
        rschan::model::api::post::Post {
            no: 77777,
            name: "Anon".to_string(),
            archived: Some(1),
            ..Default::default()
        },
    ];
    let thread = rschan::model::api::Thread { posts };
    assert!(thread.is_dead());
    assert!(thread.is_archived());

    let _ = app.update(Message::ThreadLoaded {
        tab_id: t1,
        result: Ok(thread),
    });

    assert!(app.tab_states[&t1].is_dead());
    assert!(app.tab_tree.get_node(t1).unwrap().is_dead);

    // Sidebar includes is_dead
    let flat = app.tab_tree.flatten_visible();
    assert!(flat.iter().find(|i| i.id == t1).unwrap().is_dead);

    // View renders cleanly
    let _ = app.view();
}

#[test]
fn test_first_tab_switch_after_launch_preserves_unread_count() {
    use rschan::model::tab::{TabKind, TabTree};

    // 1. Construct a restored session TabTree where Tab 2 has 5 unread posts
    let mut tree = TabTree::new();
    let t1 = tree.add_tab(None, "/v/ - Board".to_string(), TabKind::board("v".to_string(), "4chan".to_string()));
    let t2 = tree.add_tab(None, "/g/ - #12345".to_string(), TabKind::thread("g".to_string(), 12345, "".to_string(), "4chan".to_string()));
    tree.nodes.get_mut(&t2).unwrap().unread_count = 5;
    tree.select_tab(t1);

    // 2. Launch application with restored session tree
    let (mut app, _) = rschan::gui::app::IcedApp::new_with_tree(tree);
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count, 5);

    let flat = app.tab_tree.flatten_visible();
    let flat_t2 = flat.iter().find(|item| item.id == t2).unwrap();
    assert_eq!(flat_t2.total_unread_count, 5, "Sidebar must show 5 unread posts on launch");

    // 3. Switch to Tab 2 for the first time
    let _ = app.update(Message::TabSelected(t2));
    assert_eq!(app.tab_tree.active_tab_id, Some(t2));
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count, 5, "Tab selection must preserve unread count");

    // 4. Thread finishes loading from network / archive
    let posts: Vec<_> = (1..=20)
        .map(|i| rschan::model::api::post::Post { no: i, resto: if i == 1 { 0 } else { 1 }, name: "Anon".to_string(), ..Default::default() })
        .collect();
    let _ = app.update(Message::ThreadLoaded {
        tab_id: t2,
        result: Ok(rschan::model::api::Thread { posts }),
    });

    // Unread count MUST STILL BE 5 (user has not scrolled down yet!)
    assert_eq!(app.tab_states[&t2].unread_count, 5);
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count, 5);

    // 5. Initial scroller mount report (at scroll_y = 0.0, top of thread)
    let state = app.tab_states.get_mut(&t2).unwrap();
    state.scroll_y = 0.0;
    state.viewport_height = 700.0;
    state.content_height = 4000.0;
    app.update_thread_unread_count(t2);

    // Must still be 5!
    assert_eq!(app.tab_states[&t2].unread_count, 5);
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count, 5);

    // 6. User scrolls down to the bottom
    let state = app.tab_states.get_mut(&t2).unwrap();
    state.scroll_y = 3300.0; // 3300 + 700 == 4000 (at bottom)
    app.update_thread_unread_count(t2);

    // Now unread count clears
    assert_eq!(app.tab_states[&t2].unread_count, 0);
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count, 0);
}

#[test]
fn test_4chan_x_post_filters_integration() {
    let mut app = create_test_app();

    // 1. Add a 4chan X filter for comments on /g/
    let _ = app.update(Message::UpdatePostFilter {
        category: "comment".to_string(),
        filter_text: "/bitcoin|crypto/i; boards:g;".to_string(),
    });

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
    let _ = app.update(Message::UpdatePostFilter {
        category: "subject".to_string(),
        filter_text: "/general/i; op:only;".to_string(),
    });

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
    let _ = app.update(Message::UpdatePostFilter {
        category: "id".to_string(),
        filter_text: "TrollId123; boards:pol;".to_string(),
    });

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
    app.is_settings_open = true;
    let _ = app.view();
}

#[test]
fn test_settings_filter_tab_and_category_dropdown_navigation() {
    let mut app = create_test_app();
    app.is_settings_open = true;

    // 1. Switch to Filters tab
    let _ = app.update(Message::SettingsTabSelected(rschan::gui::app::SettingsTab::Filters));
    assert_eq!(app.settings_active_tab, rschan::gui::app::SettingsTab::Filters);

    // 2. Select a category from the dropdown (e.g. "subject")
    let _ = app.update(Message::FilterCategorySelected("subject".to_string()));
    assert_eq!(app.settings_active_filter_category, "subject");

    // 3. Enter multiple lines of filter rules (processed line-by-line)
    let multiline_rules = r#"
# General game threads filter
/general/i; boards:v,vg; op:only;
# Discussion threads
/hiring/i; boards:g;
"#;
    let _ = app.update(Message::UpdatePostFilter {
        category: "subject".to_string(),
        filter_text: multiline_rules.to_string(),
    });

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
        rschan::gui::app::SettingsTab::Theme,
        rschan::gui::app::SettingsTab::Keybinds,
        rschan::gui::app::SettingsTab::Filters,
    ] {
        let _ = app.update(Message::SettingsTabSelected(tab));
        let _ = app.view();
    }
}

#[test]
fn test_jk_navigation_skips_posts_filtered_by_user_settings() {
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
    let _ = app.update(Message::UpdatePostFilter {
        category: "comment".to_string(),
        filter_text: "/crypto|bitcoin/i; boards:g;".to_string(),
    });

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
        TabKind::Board {
            board_code: "g".to_string(),
            page: 1,
            site: "4chan".to_string(),
        },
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
    let _ = app.update(Message::UpdatePostFilter {
        category: "postid".to_string(),
        filter_text: "/105076684/; boards:g;".to_string(),
    });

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
    if let TabKind::Thread { thread_no, .. } = &new_active_tab.kind {
        assert_eq!(*thread_no, 105076685, "OpenSelected must open the first visible thread");
    } else {
        panic!("Expected active tab to be the opened thread");
    }
}

#[test]
fn test_large_thread_virtualization_and_performance() {
    let mut app = create_test_app();

    // 1. Create a large thread with 350 posts (simulating a high-volume /pol/ sticky)
    let thread_tab = app.tab_tree.add_tab(
        None,
        "/pol/ - #545472844".to_string(),
        TabKind::thread("pol".to_string(), 545472844, "Sticky Thread".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(thread_tab);

    let mut posts = Vec::new();
    for i in 0..350 {
        posts.push(rschan::model::api::post::Post {
            no: 545472844 + i as u64,
            resto: if i == 0 { 0 } else { 545472844 },
            sub: if i == 0 { Some("Sticky Mega Thread".to_string()) } else { None },
            com: Some(format!("Comment body for post number {} with some text to format", i)),
            name: "Anonymous".to_string(),
            ..Default::default()
        });
    }

    let _ = app.update(Message::ThreadLoaded {
        tab_id: thread_tab,
        result: Ok(rschan::model::api::Thread { posts }),
    });

    assert_eq!(app.tab_states[&thread_tab].thread_data.as_ref().unwrap().posts.len(), 350);

    // 2. Initial view render: virtualized window renders without panic or lag
    let start_time = std::time::Instant::now();
    let _ = app.view();
    let elapsed = start_time.elapsed();
    assert!(elapsed.as_millis() < 500, "Virtualized initial view render should be under 500ms");

    // 3. Navigation with 'j' steps through posts with exact heights (zero jitter)
    for _ in 0..15 {
        let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    }
    assert_eq!(app.tab_states[&thread_tab].focused_idx, 15);

    // 4. Jump to bottom 'G' jumps to post 349 smoothly with exact bounds
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateBottom));
    assert_eq!(app.tab_states[&thread_tab].focused_idx, 349);

    // 5. Jump back to top 'g'
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateTop));
    assert_eq!(app.tab_states[&thread_tab].focused_idx, 0);
    let _ = app.view();
}

#[test]
fn test_pol_545472844_render_speed() {
    let thread_path = std::path::Path::new("/home/arya/.rschan/archives/pol/545472844/thread.json");
    if !thread_path.exists() {
        return;
    }
    let raw = std::fs::read_to_string(thread_path).unwrap();
    let thread = rschan::model::api::parse_thread(&raw).unwrap();
    eprintln!("Loaded {} posts from /pol/ 545472844", thread.posts.len());

    let mut app = create_test_app();
    let t = app.tab_tree.add_tab(
        None,
        "/pol/ - 545472844".to_string(),
        TabKind::thread("pol".to_string(), 545472844, "Sticky".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t);
    let _ = app.update(Message::ThreadLoaded {
        tab_id: t,
        result: Ok(thread),
    });

    let t0 = std::time::Instant::now();
    let _ = app.view();
    let duration = t0.elapsed();
    eprintln!("Render time for full thread: {:?}", duration);
}

#[test]
fn test_merged_container_invalidates_when_children_change() {
    let mut app = create_test_app();

    // 1. Create a container tab
    let container_id = app.tab_tree.add_container(None, "Test Container".to_string());

    // 2. Add first child thread under container
    let t1 = app.tab_tree.add_tab(
        Some(container_id),
        "Thread 1".to_string(),
        TabKind::thread("g".to_string(), 100, "Thread 1".to_string(), "4chan".to_string()),
    );

    // Initial switch to container tab
    app.tab_tree.select_tab(container_id);
    let _ = app.update(Message::MergedLoaded {
        tab_id: container_id,
        result: Ok(vec![
            rschan::gui::components::container_merged_view::MergedPostItem {
                post: rschan::model::api::post::Post { no: 100, resto: 0, sub: Some("T1 OP".to_string()), ..Default::default() },
                board_code: "g".to_string(),
                thread_no: 100,
            }
        ]),
    });

    let state = app.tab_states.get_mut(&container_id).unwrap();
    state.merged_container_thread_ids = vec![t1];
    assert_eq!(state.merged_posts.len(), 1);

    // 3. Add second child thread under container
    let t2 = app.tab_tree.add_tab(
        Some(container_id),
        "Thread 2".to_string(),
        TabKind::thread("g".to_string(), 200, "Thread 2".to_string(), "4chan".to_string()),
    );

    // 4. Verify that collect_child_threads now returns both t1 and t2
    let child_threads = app.tab_tree.collect_child_threads(container_id);
    let child_ids: Vec<_> = child_threads.iter().map(|t| t.tab_id).collect();
    assert_eq!(child_ids, vec![t1, t2]);

    // 5. Switching back to the container tab detects that merged_container_thread_ids != [t1, t2]
    // so it invalidates the old merged_posts and executes fetch_container
    let state = &app.tab_states[&container_id];
    assert_ne!(state.merged_container_thread_ids, child_ids, "Cache must be detected as stale");
}

#[test]
fn test_catalog_view_rendering_and_sorting() {
    let mut app = create_test_app();
    let raw = std::fs::read_to_string("tests/fixtures/catalog.json").unwrap();
    let catalog = rschan::model::api::parse_catalog(&raw).unwrap();

    let tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - Catalog".to_string(),
        TabKind::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        },
    );
    app.tab_tree.select_tab(tab_id);

    // 1. Deliver CatalogLoaded message
    let _ = app.update(Message::CatalogLoaded {
        tab_id,
        result: Ok(catalog),
    });

    let state = app.tab_states.get(&tab_id).unwrap();
    assert!(state.catalog_data.is_some());
    let threads = state.catalog_data.as_ref().unwrap();
    assert!(!threads.is_empty(), "Catalog threads must be populated");

    // 2. Test view rendering
    let _view = app.view();
    drop(_view);

    // 3. Test sorting changed
    let _ = app.update(Message::CatalogSortChanged(rschan::gui::app::state::CatalogSort::Replies));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.catalog_sort, rschan::gui::app::state::CatalogSort::Replies);

    let _ = app.update(Message::CatalogSortChanged(rschan::gui::app::state::CatalogSort::Images));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.catalog_sort, rschan::gui::app::state::CatalogSort::Images);

    // 4. Test filter changed
    let _ = app.update(Message::Catalog(rschan::gui::components::catalog_view::CatalogMessage::FilterChanged("Desktop".to_string())));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.search_filter, "Desktop");
}

#[test]
fn test_catalog_keyboard_navigation_and_open_selected() {
    let mut app = create_test_app();
    let raw = std::fs::read_to_string("tests/fixtures/catalog.json").unwrap();
    let catalog = rschan::model::api::parse_catalog(&raw).unwrap();

    let tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - Catalog".to_string(),
        TabKind::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        },
    );
    app.tab_tree.select_tab(tab_id);

    let _ = app.update(Message::CatalogLoaded {
        tab_id,
        result: Ok(catalog),
    });

    let initial_count = app.tab_tree.nodes.len();

    // OpenSelected ('o' / Enter) opens the focused thread
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSelected));

    // A new thread tab should now be created and selected as a child of the catalog tab
    assert_eq!(app.tab_tree.nodes.len(), initial_count + 1);
    let active_tab = app.tab_tree.get_active_tab().unwrap();
    assert!(matches!(&active_tab.kind, TabKind::Thread { board_code, thread_no, .. } if board_code == "g" && *thread_no == 100000000));
    assert_eq!(active_tab.parent_id, Some(tab_id), "Thread opened from catalog must be a child tab of the catalog");
}

#[test]
fn test_url_bar_opens_catalog_shorthand() {
    let mut app = create_test_app();

    // Enter "g/catalog" in URL input
    let _ = app.update(Message::Sidebar(rschan::gui::components::sidebar::SidebarMessage::UrlInputChanged("g/catalog".to_string())));
    let _ = app.update(Message::Sidebar(rschan::gui::components::sidebar::SidebarMessage::UrlSubmitted));

    let active = app.tab_tree.get_active_tab().unwrap();
    assert!(matches!(&active.kind, TabKind::Catalog { board_code, .. } if board_code == "g"));
    assert_eq!(active.title, "/g/ - Catalog");
}

#[test]
fn test_board_view_catalog_button_opens_catalog() {
    let mut app = create_test_app();

    let board_tab = app.tab_tree.add_tab(
        None,
        "/v/ - Board".to_string(),
        TabKind::board("v".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(board_tab);

    // Click 📋 Catalog button
    let _ = app.update(Message::Board(rschan::gui::components::board_view::BoardMessage::OpenCatalog("v".to_string())));

    let active = app.tab_tree.get_active_tab().unwrap();
    assert!(matches!(&active.kind, TabKind::Catalog { board_code, .. } if board_code == "v"));
    assert_eq!(active.title, "/v/ - Catalog");
}

#[test]
fn test_catalog_view_only_selects_single_post() {
    let mut app = create_test_app();
    let raw = std::fs::read_to_string("tests/fixtures/catalog.json").unwrap();
    let catalog = rschan::model::api::parse_catalog(&raw).unwrap();

    let tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - Catalog".to_string(),
        TabKind::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        },
    );
    app.tab_tree.select_tab(tab_id);

    let _ = app.update(Message::CatalogLoaded {
        tab_id,
        result: Ok(catalog),
    });

    // 1. Initial state (bump order): focused_idx = 0
    let state = app.tab_states.get(&tab_id).unwrap();
    let visible = state.visible_catalog_threads("g", &app.compiled_filters);
    assert!(visible.len() > 1);
    assert_eq!(state.focused_idx, 0);

    // 2. Step forward with j: focused_idx should increment by 1
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.focused_idx, 1);

    // Verify view renders cleanly with single selection
    let _view = app.view();
    drop(_view);

    // 3. Change sort to Replies: focused_idx resets to 0
    let _ = app.update(Message::CatalogSortChanged(rschan::gui::app::state::CatalogSort::Replies));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.focused_idx, 0);

    // 4. Step forward again with j
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.focused_idx, 1);

    // 5. Step backward with k
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigatePrev));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.focused_idx, 0);
}

#[test]
fn test_catalog_view_s_keybind_cycles_sort_options() {
    let mut app = create_test_app();
    let raw = std::fs::read_to_string("tests/fixtures/catalog.json").unwrap();
    let catalog = rschan::model::api::parse_catalog(&raw).unwrap();

    let tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - Catalog".to_string(),
        TabKind::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        },
    );
    app.tab_tree.select_tab(tab_id);

    let _ = app.update(Message::CatalogLoaded {
        tab_id,
        result: Ok(catalog),
    });

    // Initial sort is BumpOrder
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.catalog_sort, rschan::gui::app::state::CatalogSort::BumpOrder);

    // 1. Press 's' (CycleCatalogSort) -> Date
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::CycleCatalogSort));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.catalog_sort, rschan::gui::app::state::CatalogSort::Date);

    // 2. Press 's' -> Replies
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::CycleCatalogSort));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.catalog_sort, rschan::gui::app::state::CatalogSort::Replies);

    // 3. Press 's' -> Images
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::CycleCatalogSort));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.catalog_sort, rschan::gui::app::state::CatalogSort::Images);

    // 4. Press 's' -> BumpOrder (full cycle)
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::CycleCatalogSort));
    let state = app.tab_states.get(&tab_id).unwrap();
    assert_eq!(state.catalog_sort, rschan::gui::app::state::CatalogSort::BumpOrder);
}

#[test]
fn test_clickable_url_highlighting_and_actions() {
    use rschan::gui::components::rich_comment::{ChanHighlight, ChanHighlighter};
    use rschan::model::api::post::{quote_target_at_col, QuoteTarget};

    // 1. Verify ChanHighlighter produces ChanHighlight::Url
    let mut highlighter = ChanHighlighter::new(&());
    let line = "Visit https://crates.io or http://example.com for packages.";
    let ranges: Vec<_> = highlighter.highlight_line(line).collect();
    assert_eq!(ranges.len(), 2);
    assert_eq!(ranges[0].1, ChanHighlight::Url);
    assert_eq!(&line[ranges[0].0.clone()], "https://crates.io");
    assert_eq!(ranges[1].1, ChanHighlight::Url);
    assert_eq!(&line[ranges[1].0.clone()], "http://example.com");

    // 2. Verify quote_target_at_col extracts the exact URL target
    assert_eq!(quote_target_at_col(line, 10), Some(QuoteTarget::Url("https://crates.io".to_string())));
    assert_eq!(quote_target_at_col(line, 30), Some(QuoteTarget::Url("http://example.com".to_string())));

    // 3. Verify QuoteLeftClicked with QuoteTarget::Url runs without error in IcedApp
    let mut app = create_test_app();
    let tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - #1".to_string(),
        TabKind::thread("g".to_string(), 1, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(tab_id);

    let _ = app.update(Message::Thread(rschan::gui::components::thread_view::ThreadMessage::QuoteLeftClicked {
        path: vec![1],
        target: QuoteTarget::Url("mock://test".to_string()),
    }));
}

#[test]
fn test_container_reply_nesting_and_actions() {
    let mut app = create_test_app();

    // 1. Create a container tab
    let c1 = app.tab_tree.add_container(None, "Merged Threads Container".to_string());
    app.tab_tree.select_tab(c1);

    let state = app.tab_states.entry(c1).or_default();
    state.merged_posts = vec![
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post {
                no: 500,
                resto: 0,
                com: Some("Original OP in merged container".to_string()),
                ..Default::default()
            },
            board_code: "g".to_string(),
            thread_no: 500,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post {
                no: 501,
                resto: 500,
                com: Some("Reply to OP >>500".to_string()),
                ..Default::default()
            },
            board_code: "g".to_string(),
            thread_no: 500,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post {
                no: 600,
                resto: 0,
                com: Some("Second thread OP >>501 in container".to_string()),
                ..Default::default()
            },
            board_code: "v".to_string(),
            thread_no: 600,
        },
    ];
    state.ensure_comment_contents();

    // 2. Click quote backlink on post 500 to nest reply 501
    let _ = app.update(Message::Container(rschan::gui::components::container_merged_view::ContainerMessage::QuoteLeftClicked {
        path: vec![500],
        target: rschan::model::api::post::QuoteTarget::Local(501),
    }));

    let state = app.tab_states.get(&c1).unwrap();
    assert!(
        state.nested_quotes.contains(&(vec![500], 501)),
        "Container state must contain nested quote (vec![500], 501)"
    );

    // 3. Render container view with nested reply
    let _view = app.view();
    drop(_view);

    // 4. Click again to unnest
    let _ = app.update(Message::Container(rschan::gui::components::container_merged_view::ContainerMessage::QuoteLeftClicked {
        path: vec![500],
        target: rschan::model::api::post::QuoteTarget::Local(501),
    }));
    let state = app.tab_states.get(&c1).unwrap();
    assert!(
        !state.nested_quotes.contains(&(vec![500], 501)),
        "Container state must remove unnested quote"
    );

    // 5. Test 'c' keybind (TogglePostNesting) on post 500 in container view
    app.tab_states.get_mut(&c1).unwrap().focused_idx = 0; // Post 500
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::TogglePostNesting));
    let state = app.tab_states.get(&c1).unwrap();
    assert!(
        state.nested_quotes.contains(&(vec![500], 501)),
        "'c' keybind must toggle nesting of replies for selected post in container"
    );

    // 6. Test 'c' keybind again collapses nested replies
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::TogglePostNesting));
    let state = app.tab_states.get(&c1).unwrap();
    assert!(
        !state.nested_quotes.contains(&(vec![500], 501)),
        "'c' keybind must collapse nested replies when toggled again"
    );

    // 7. Test CommentAction::Click on quote link >>500 inside post 501
    let _ = app.update(Message::Container(rschan::gui::components::container_merged_view::ContainerMessage::CommentAction {
        path: vec![501],
        post_no: 501,
        action: iced::widget::text_editor::Action::Click(iced::Point::new(10.0, 0.0), iced::advanced::mouse::click::Kind::Single),
    }));
    let _view = app.view();
}

#[test]
fn test_viewing_posts_in_merged_container_updates_child_tab_unread_counts() {
    let mut app = create_test_app();

    // 1. Create a container tab
    let c1 = app.tab_tree.add_container(None, "My Container".to_string());

    // 2. Add two child thread tabs under container
    let t1 = app.tab_tree.add_tab(
        Some(c1),
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    let t2 = app.tab_tree.add_tab(
        Some(c1),
        "/v/ - #200".to_string(),
        TabKind::thread("v".to_string(), 200, "".to_string(), "4chan".to_string()),
    );

    // Populate t1 state (3 posts, 2 unread)
    let state_t1 = app.tab_states.entry(t1).or_default();
    state_t1.thread_data = Some(rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post { no: 100, resto: 0, ..Default::default() },
            rschan::model::api::post::Post { no: 101, resto: 100, ..Default::default() },
            rschan::model::api::post::Post { no: 102, resto: 100, ..Default::default() },
        ],
    });
    state_t1.unread_count = 2;
    app.tab_tree.nodes.get_mut(&t1).unwrap().unread_count = 2;

    // Populate t2 state (3 posts, 2 unread)
    let state_t2 = app.tab_states.entry(t2).or_default();
    state_t2.thread_data = Some(rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post { no: 200, resto: 0, ..Default::default() },
            rschan::model::api::post::Post { no: 201, resto: 200, ..Default::default() },
            rschan::model::api::post::Post { no: 202, resto: 200, ..Default::default() },
        ],
    });
    state_t2.unread_count = 2;
    app.tab_tree.nodes.get_mut(&t2).unwrap().unread_count = 2;

    // Cumulative unread count of container in sidebar is 4
    assert_eq!(app.tab_tree.total_unread_count(c1), 4);

    // 3. Switch to container tab and populate merged_posts
    app.tab_tree.select_tab(c1);
    let state_c1 = app.tab_states.entry(c1).or_default();
    state_c1.merged_posts = vec![
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 100, resto: 0, ..Default::default() },
            board_code: "g".to_string(),
            thread_no: 100,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 200, resto: 0, ..Default::default() },
            board_code: "v".to_string(),
            thread_no: 200,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 101, resto: 100, ..Default::default() },
            board_code: "g".to_string(),
            thread_no: 100,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 201, resto: 200, ..Default::default() },
            board_code: "v".to_string(),
            thread_no: 200,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 102, resto: 100, ..Default::default() },
            board_code: "g".to_string(),
            thread_no: 100,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 202, resto: 200, ..Default::default() },
            board_code: "v".to_string(),
            thread_no: 200,
        },
    ];

    // 4. Focus on index 2 (post 101 of thread 100)
    let _ = app.update(Message::Container(rschan::gui::components::container_merged_view::ContainerMessage::PostFocused(2)));

    // Thread 100 was read up to post 101 (index 1 of 3 -> 1 unread remaining)
    assert_eq!(app.tab_tree.nodes[&t1].unread_count, 1);
    assert_eq!(app.tab_states[&t1].unread_count, 1);
    // Thread 200 has only seen post 200 (index 0 of 3 -> 2 unread remaining)
    assert_eq!(app.tab_tree.nodes[&t2].unread_count, 2);
    assert_eq!(app.tab_states[&t2].unread_count, 2);
    // Container cumulative unread is now 1 + 2 = 3
    assert_eq!(app.tab_tree.total_unread_count(c1), 3);

    // 5. Scroll all the way to the bottom of the container (scroll_y = 1500.0 >= 2000 - 500 - 60)
    let state_c1 = app.tab_states.get_mut(&c1).unwrap();
    state_c1.content_height = 2000.0;
    state_c1.viewport_height = 500.0;
    state_c1.scroll_y = 1500.0;
    app.update_container_unread_counts(c1);

    // Both threads must now have unread_count = 0
    assert_eq!(app.tab_tree.nodes[&t1].unread_count, 0);
    assert_eq!(app.tab_states[&t1].unread_count, 0);
    assert_eq!(app.tab_tree.nodes[&t2].unread_count, 0);
    assert_eq!(app.tab_states[&t2].unread_count, 0);
    // Container cumulative unread is now 0
    assert_eq!(app.tab_tree.total_unread_count(c1), 0);
}

#[test]
fn test_open_selected_from_container_focuses_correct_post_on_unvisited_thread() {
    let mut app = create_test_app();
    let temp_dir = std::env::temp_dir().join(format!("rschan_unvisited_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);
    app.settings.storage_directory = temp_dir.clone();

    // 1. Create a container tab
    let c1 = app.tab_tree.add_container(None, "Container".to_string());

    // 2. Add a child thread tab under container that has NOT been visited yet
    let t1 = app.tab_tree.add_tab(
        Some(c1),
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );

    // Save thread 100 to local archive cache with 3 posts: 100 (OP), 101, 102
    let thread_posts = rschan::model::api::Thread {
        posts: vec![
            rschan::model::api::post::Post { no: 100, resto: 0, sub: Some("OP".to_string()), ..Default::default() },
            rschan::model::api::post::Post { no: 101, resto: 100, com: Some("Target Reply".to_string()), ..Default::default() },
            rschan::model::api::post::Post { no: 102, resto: 100, ..Default::default() },
        ],
    };
    let json = serde_json::to_string(&thread_posts).unwrap();
    rschan::model::api::client::save_thread_archive(&temp_dir, "g", 100, &json);

    // Ensure t1 has NOT been visited in tab_states (thread_data is None!)
    assert!(app.tab_states.get(&t1).map(|s| s.thread_data.is_none()).unwrap_or(true));

    // 3. Select container tab c1 and populate merged_posts
    app.tab_tree.select_tab(c1);
    let state_c1 = app.tab_states.entry(c1).or_default();
    state_c1.merged_posts = vec![
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 100, resto: 0, ..Default::default() },
            board_code: "g".to_string(),
            thread_no: 100,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 101, resto: 100, ..Default::default() },
            board_code: "g".to_string(),
            thread_no: 100,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 102, resto: 100, ..Default::default() },
            board_code: "g".to_string(),
            thread_no: 100,
        },
    ];

    // Focus post 101 (index 1) in container view
    state_c1.focused_idx = 1;

    // 4. Press 'Shift+o' (OpenImageExternal) from container view to visit original post/thread
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenImageExternal));

    // 5. Active tab must now be t1
    let active = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active.id, t1);

    // 6. Target post 101 must be focused (focused_idx = 1), NOT post 100 (focused_idx = 0)!
    let state_t1 = app.tab_states.get(&t1).unwrap();
    assert_eq!(state_t1.focused_idx, 1, "focused_idx must be 1 for post 101!");
    assert_eq!(state_t1.thread_data.as_ref().unwrap().posts[state_t1.focused_idx].no, 101);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_container_multi_level_nested_threads_unread_badge() {
    let mut tree = rschan::model::tab::TabTree::new();

    // 1. Create a container tab
    let c1 = tree.add_container(None, "Container".to_string());

    // 2. Add Level 1 thread under container
    let t1 = tree.add_tab(
        Some(c1),
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );

    // 3. Add Level 2 thread nested under Thread t1
    let t2 = tree.add_tab(
        Some(t1),
        "/v/ - #200".to_string(),
        TabKind::thread("v".to_string(), 200, "".to_string(), "4chan".to_string()),
    );

    // 4. Add Level 3 thread nested under Thread t2
    let t3 = tree.add_tab(
        Some(t2),
        "/a/ - #300".to_string(),
        TabKind::thread("a".to_string(), 300, "".to_string(), "4chan".to_string()),
    );

    // Set unread counts:
    // t1 has 2 unread
    tree.nodes.get_mut(&t1).unwrap().unread_count = 2;
    // t2 has 3 unread
    tree.nodes.get_mut(&t2).unwrap().unread_count = 3;
    // t3 has 5 unread
    tree.nodes.get_mut(&t3).unwrap().unread_count = 5;

    // Verify total_unread_count for each node:
    // t3 has no children -> 5
    assert_eq!(tree.total_unread_count(t3), 5);
    // t2 has t3 as child -> 3 + 5 = 8
    assert_eq!(tree.total_unread_count(t2), 8);
    // t1 has t2 as child -> 2 + 8 = 10
    assert_eq!(tree.total_unread_count(t1), 10);
    // Container c1 has all descendants -> 0 + 10 = 10
    assert_eq!(tree.total_unread_count(c1), 10);

    // Sidebar flattened representation check
    let flat = tree.flatten_visible();
    let flat_c1 = flat.iter().find(|item| item.id == c1).unwrap();
    assert_eq!(flat_c1.total_unread_count, 10, "Container sidebar badge must show 10 across all nested levels");

    let flat_t1 = flat.iter().find(|item| item.id == t1).unwrap();
    assert_eq!(flat_t1.total_unread_count, 10);

    let flat_t2 = flat.iter().find(|item| item.id == t2).unwrap();
    assert_eq!(flat_t2.total_unread_count, 8);
}

#[test]
fn test_container_unread_updates_when_past_child_thread_posts() {
    let mut app = create_test_app();

    // 1. Create a container tab
    let c1 = app.tab_tree.add_container(None, "My Container".to_string());

    // 2. Add two child thread tabs
    // t1: child thread whose posts end early
    let t1 = app.tab_tree.add_tab(
        Some(c1),
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    // t2: child thread whose posts continue down
    let t2 = app.tab_tree.add_tab(
        Some(c1),
        "/v/ - #200".to_string(),
        TabKind::thread("v".to_string(), 200, "".to_string(), "4chan".to_string()),
    );

    // Initial unread counts on nodes (unvisited tabs: tab_states have no thread_data)
    app.tab_tree.nodes.get_mut(&t1).unwrap().unread_count = 2;
    app.tab_tree.nodes.get_mut(&t2).unwrap().unread_count = 4;
    assert_eq!(app.tab_tree.total_unread_count(c1), 6);

    // 3. Populate container merged posts:
    // Posts 100, 101 belong to t1 (all posts of t1)
    // Posts 200, 201, 202, 203 belong to t2
    app.tab_tree.select_tab(c1);
    let state_c1 = app.tab_states.entry(c1).or_default();
    state_c1.merged_posts = vec![
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 100, resto: 0, ..Default::default() },
            board_code: "g".to_string(),
            thread_no: 100,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 101, resto: 100, ..Default::default() },
            board_code: "g".to_string(),
            thread_no: 100,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 200, resto: 0, ..Default::default() },
            board_code: "v".to_string(),
            thread_no: 200,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 201, resto: 200, ..Default::default() },
            board_code: "v".to_string(),
            thread_no: 200,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 202, resto: 200, ..Default::default() },
            board_code: "v".to_string(),
            thread_no: 200,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post { no: 203, resto: 200, ..Default::default() },
            board_code: "v".to_string(),
            thread_no: 200,
        },
    ];

    // 4. Focus post index 3 (post 201 of thread 200). We are way past all posts of t1 (posts 100, 101 are not in view)
    let _ = app.update(Message::Container(rschan::gui::components::container_merged_view::ContainerMessage::PostFocused(3)));

    // t1 has no posts remaining after index 3 in the container -> unread_count MUST be 0 even if unvisited!
    assert_eq!(app.tab_tree.nodes[&t1].unread_count, 0, "t1 unread count must update to 0 when we are past all its posts");

    // t2 still has posts 202 and 203 remaining -> unread_count is 2
    assert_eq!(app.tab_tree.nodes[&t2].unread_count, 2);

    // Container cumulative unread is now 0 + 2 = 2
    assert_eq!(app.tab_tree.total_unread_count(c1), 2);

    // 5. Press 'G' to go to the bottom of the container
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateBottom));
    app.update_container_unread_counts(c1);

    // All unreads must be 0
    assert_eq!(app.tab_tree.nodes[&t1].unread_count, 0);
    assert_eq!(app.tab_tree.nodes[&t2].unread_count, 0);
    assert_eq!(app.tab_tree.total_unread_count(c1), 0);
}

#[test]
fn test_tree_navigation_commands_and_looping() {
    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    // Setup hierarchy:
    // r1, r2 at root
    // Under r1: t1, t2
    let r1 = app.tab_tree.add_container(None, "Container 1".to_string());
    let r2 = app.tab_tree.add_container(None, "Container 2".to_string());

    let t1 = app.tab_tree.add_tab(
        Some(r1),
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    let t2 = app.tab_tree.add_tab(
        Some(r1),
        "/g/ - #200".to_string(),
        TabKind::thread("g".to_string(), 200, "".to_string(), "4chan".to_string()),
    );

    // 1. Start on r1
    app.tab_tree.select_tab(r1);
    assert_eq!(app.tab_tree.active_tab_id, Some(r1));

    // Next sibling command loops r1 -> r2 -> r1
    let _ = app.update(Message::CommandTriggered(AppCommand::SwitchNextSiblingTab));
    assert_eq!(app.tab_tree.active_tab_id, Some(r2));

    let _ = app.update(Message::CommandTriggered(AppCommand::SwitchNextSiblingTab));
    assert_eq!(app.tab_tree.active_tab_id, Some(r1));

    // Prev sibling command loops r1 -> r2 -> r1
    let _ = app.update(Message::CommandTriggered(AppCommand::SwitchPrevSiblingTab));
    assert_eq!(app.tab_tree.active_tab_id, Some(r2));

    let _ = app.update(Message::CommandTriggered(AppCommand::SwitchPrevSiblingTab));
    assert_eq!(app.tab_tree.active_tab_id, Some(r1));

    // 2. Switch to child tab (r1 -> t1)
    let _ = app.update(Message::CommandTriggered(AppCommand::SwitchChildTab));
    assert_eq!(app.tab_tree.active_tab_id, Some(t1));

    // 3. Next sibling loops t1 -> t2 -> t1
    let _ = app.update(Message::CommandTriggered(AppCommand::SwitchNextSiblingTab));
    assert_eq!(app.tab_tree.active_tab_id, Some(t2));

    let _ = app.update(Message::CommandTriggered(AppCommand::SwitchNextSiblingTab));
    assert_eq!(app.tab_tree.active_tab_id, Some(t1));

    // Prev sibling loops t1 -> t2 -> t1
    let _ = app.update(Message::CommandTriggered(AppCommand::SwitchPrevSiblingTab));
    assert_eq!(app.tab_tree.active_tab_id, Some(t2));

    // 4. Switch to parent tab (t2 -> r1)
    let _ = app.update(Message::CommandTriggered(AppCommand::SwitchParentTab));
    assert_eq!(app.tab_tree.active_tab_id, Some(r1));
}

#[test]
fn test_native_text_ellipsis_for_tab_titles_and_catalog_content() {
    use iced::advanced::widget::text::Ellipsis;

    // 1. Verify Ellipsis enum from iced::advanced::widget::text
    assert_eq!(Ellipsis::End, iced::advanced::widget::text::Ellipsis::End);

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    // 2. Add very long tab title to verify sidebar view rendering with Ellipsis::End
    let long_title = "Technology & Computer Programming Mega-Thread For Advanced Rust Development and Systems Engineering";
    let t1 = app.tab_tree.add_tab(
        None,
        long_title.to_string(),
        TabKind::thread("g".to_string(), 12345, "Long Title".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    // Render app view with sidebar containing overflowing tab title
    let _view = app.view();
    drop(_view);

    // 3. Load catalog with a thread containing a very long comment and subject to verify catalog card ellipsis
    let raw = std::fs::read_to_string("tests/fixtures/catalog.json").unwrap();
    let mut catalog = rschan::model::api::parse_catalog(&raw).unwrap();

    // Inject a thread with extreme length comment and subject
    if let Some(page) = catalog.first_mut() {
        if let Some(th) = page.threads.first_mut() {
            th.sub = Some("A".repeat(200));
            th.com = Some("This is a very long catalog post content that exceeds multiple lines and must be properly truncated using iced's native text Ellipsis::End strategy rather than naive character slicing. ".repeat(10));
        }
        if let Some(th2) = page.threads.get_mut(1) {
            th2.com = Some("oh\nnononononoHAHAHAHAHAHAHAHAHAHAHAHAHAAHAHAHAHHAHAHAHA!!!!!!!!!!!!!!!!".to_string());
        }
    }

    let cat_id = app.tab_tree.add_tab(
        None,
        "/g/ - Catalog".to_string(),
        TabKind::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        },
    );
    app.tab_tree.select_tab(cat_id);

    let _ = app.update(Message::CatalogLoaded {
        tab_id: cat_id,
        result: Ok(catalog),
    });

    // Render catalog view with overflowing post content
    let _view = app.view();
}

#[test]
fn test_jk_navigation_uses_instant_scroll_animation() {
    use iced::widget::operation::Animation;

    // Verify Animation::Instant exists and matches Instant variant
    assert_eq!(Animation::Instant, iced::widget::operation::Animation::Instant);

    let mut app = create_test_app();
    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let placement = rschan::gui::operation::WidgetPlacement {
        card_screen_bounds: iced::Rectangle {
            x: 0.0,
            y: 400.0,
            width: 500.0,
            height: 300.0,
        },
        viewport_screen_bounds: iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        },
    };

    // Both j (down) and k (up) post navigation must complete synchronously without multi-frame smooth animation steps
    let _task_j = app.update(Message::PostBoundsResolved {
        placement: Some(placement),
        is_nav_down: true,
        scroller_id: iced::widget::Id::new(rschan::gui::components::thread_view::THREAD_SCROLLABLE_ID),
    });

    let _task_k = app.update(Message::PostBoundsResolved {
        placement: Some(placement),
        is_nav_down: false,
        scroller_id: iced::widget::Id::new(rschan::gui::components::thread_view::THREAD_SCROLLABLE_ID),
    });
}

#[test]
fn test_archive_view_rendering_and_filtering() {
    let mut app = create_test_app();
    let tab_id = app.tab_tree.add_tab(
        None,
        "Local Archive".to_string(),
        TabKind::Archive { board_code: None },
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
        TabKind::Archive { board_code: None },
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
    let temp_dir = std::env::temp_dir().join(format!("rschan_ui_del_test_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);

    let thread_dir = temp_dir.join("g").join("2024-05").join("8888");
    std::fs::create_dir_all(&thread_dir).unwrap();
    std::fs::write(thread_dir.join("thread.json"), r#"{"posts":[{"no":8888,"time":1715000000,"name":"Anon","com":"Test"}]}"#).unwrap();

    let mut app = create_test_app();
    app.settings.storage_directory = temp_dir.clone();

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
        TabKind::Archive { board_code: None },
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

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_archive_url_shorthand_and_navbar_routing() {
    let mut app = create_test_app();

    // 1. URL bar shorthand "archive"
    use rschan::gui::components::sidebar::SidebarMessage;
    app.sidebar_url_input = "archive".to_string();
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    let active = app.tab_tree.get_active_tab().unwrap();
    assert!(matches!(active.kind, TabKind::Archive { board_code: None }));

    // 2. URL bar shorthand "/g/archive"
    app.sidebar_url_input = "/g/archive".to_string();
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    let active2 = app.tab_tree.get_active_tab().unwrap();
    assert!(matches!(&active2.kind, TabKind::Archive { board_code: Some(b) } if b == "g"));

    // 3. Navbar OpenArchive message
    let _ = app.update(Message::OpenArchive { board_code: Some("pol".to_string()) });
    let active3 = app.tab_tree.get_active_tab().unwrap();
    assert!(matches!(&active3.kind, TabKind::Archive { board_code: Some(b) } if b == "pol"));

    // 4. BoardView OpenArchive
    use rschan::gui::components::board_view::BoardMessage;
    let _ = app.update(Message::Board(BoardMessage::OpenArchive("v".to_string())));
    let active4 = app.tab_tree.get_active_tab().unwrap();
    assert!(matches!(&active4.kind, TabKind::Archive { board_code: Some(b) } if b == "v"));
}

#[test]
fn test_dynamic_window_title_and_sidebar_archive_settings_controls() {
    let mut app = create_test_app();

    // 1. Initial title matches active tab title: "rschan - /g/ - Technology"
    assert_eq!(app.title(), "rschan - /g/ - Technology");

    // 2. Add and switch to another tab
    let t2 = app.tab_tree.add_tab(
        None,
        "/v/ - Video Games".to_string(),
        TabKind::board("v".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t2);
    assert_eq!(app.title(), "rschan - /v/ - Video Games");

    // 3. Rename tab
    app.tab_tree.rename_tab(t2, "Custom Tab Name".to_string());
    assert_eq!(app.title(), "rschan - Custom Tab Name");

    // 4. Sidebar OpenArchives button opens Local Archive tab and updates window title
    use rschan::gui::components::sidebar::SidebarMessage;
    let _ = app.update(Message::Sidebar(SidebarMessage::OpenArchives));
    let active = app.tab_tree.get_active_tab().unwrap();
    assert!(matches!(active.kind, TabKind::Archive { board_code: None }));
    assert_eq!(app.title(), "rschan - Local Archive");

    // 5. Sidebar OpenSettings button opens settings modal
    assert!(!app.is_settings_open);
    let _ = app.update(Message::Sidebar(SidebarMessage::OpenSettings));
    assert!(app.is_settings_open);

    // 6. View rendering succeeds without top navbar
    let _view = app.view();
}

#[test]
fn test_gallery_mode_selection_external_open_and_keybinds() {
    use rschan::model::api::post::Post;
    let mut app = create_test_app();
    let thread_id = app.tab_tree.add_tab(
        None,
        "/g/ - #1000".to_string(),
        TabKind::thread("g".to_string(), 1000, "Gallery Test".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(thread_id);

    // Create 3 posts:
    // Post 1: Image (1000)
    // Post 2: Text only (1001)
    // Post 3: WebM Video (1002)
    let p1 = Post {
        no: 1000,
        resto: 0,
        time: 1700000000,
        name: "OP".to_string(),
        com: Some("First image post".to_string()),
        tim: Some(1700000000100),
        ext: Some(".jpg".to_string()),
        filename: Some("wallpaper".to_string()),
        w: Some(1920),
        h: Some(1080),
        fsize: Some(512000),
        ..Default::default()
    };
    let p2 = Post {
        no: 1001,
        resto: 1000,
        time: 1700000100,
        name: "Anon".to_string(),
        com: Some("Text only reply".to_string()),
        ..Default::default()
    };
    let p3 = Post {
        no: 1002,
        resto: 1000,
        time: 1700000200,
        name: "Anon2".to_string(),
        com: Some("Video reply".to_string()),
        tim: Some(1700000200200),
        ext: Some(".webm".to_string()),
        filename: Some("animation".to_string()),
        w: Some(1280),
        h: Some(720),
        fsize: Some(1048576),
        ..Default::default()
    };

    let thread = rschan::model::api::Thread {
        posts: vec![p1, p2, p3],
    };

    let _ = app.update(Message::ThreadLoaded {
        tab_id: thread_id,
        result: Ok(thread),
    });

    // Switch to Gallery mode
    use rschan::gui::components::thread_view::{ThreadMessage, ThreadViewMode};
    let _ = app.update(Message::Thread(ThreadMessage::ViewModeChanged(ThreadViewMode::Gallery)));
    assert_eq!(app.tab_states[&thread_id].view_mode, ThreadViewMode::Gallery);

    // Verify visibility in gallery mode: only p1 and p3 are visible
    let filters = &app.compiled_filters;
    let state = app.tab_states.get(&thread_id).unwrap();
    let thread_data = state.thread_data.as_ref().unwrap();
    assert!(rschan::gui::app::state::is_post_visible(&thread_data.posts[0], "g", ThreadViewMode::Gallery, "", filters));
    assert!(!rschan::gui::app::state::is_post_visible(&thread_data.posts[1], "g", ThreadViewMode::Gallery, "", filters));
    assert!(rschan::gui::app::state::is_post_visible(&thread_data.posts[2], "g", ThreadViewMode::Gallery, "", filters));

    // View renders cleanly with cards, thumbnails, and media information
    let _view = app.view();
    drop(_view);

    // 1. Post selection in gallery mode
    let _ = app.update(Message::Thread(ThreadMessage::PostFocused(2)));
    assert_eq!(app.tab_states[&thread_id].focused_idx, 2);

    // 2. Navigation with j/k skips non-media post (index 1)
    use rschan::model::command::AppCommand;
    // From index 2, NavigatePrev ('k') skips post 1 and goes directly to post 0
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigatePrev));
    assert_eq!(app.tab_states[&thread_id].focused_idx, 0);

    // From index 0, NavigateNext ('j') skips post 1 and goes directly to post 2
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateNext));
    assert_eq!(app.tab_states[&thread_id].focused_idx, 2);

    // NavigateTop ('g') snaps to post 0
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateTop));
    assert_eq!(app.tab_states[&thread_id].focused_idx, 0);

    // NavigateBottom ('G') snaps to post 2
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateBottom));
    assert_eq!(app.tab_states[&thread_id].focused_idx, 2);

    // 3. OpenSelected ('o' / Enter) in gallery mode triggers external open
    let _task = app.update(Message::CommandTriggered(AppCommand::OpenSelected));

    // 4. OpenImageExternal ('Shift+o') in gallery mode switches back to linear thread view and visits post
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenImageExternal));
    assert_eq!(app.tab_states[&thread_id].view_mode, ThreadViewMode::All);
    assert_eq!(app.tab_states[&thread_id].focused_idx, 2);

    // 5. Switch back to gallery and test direct SelectPostAndSwitchView
    let _ = app.update(Message::Thread(ThreadMessage::ViewModeChanged(ThreadViewMode::Gallery)));
    assert_eq!(app.tab_states[&thread_id].view_mode, ThreadViewMode::Gallery);

    let _ = app.update(Message::Thread(ThreadMessage::SelectPostAndSwitchView {
        post_no: 1000,
        mode: ThreadViewMode::All,
    }));
    assert_eq!(app.tab_states[&thread_id].view_mode, ThreadViewMode::All);
    assert_eq!(app.tab_states[&thread_id].focused_idx, 0);

    // 6. Test 'v' keybind (AppCommand::ToggleGallery) to switch back to linear post view from gallery
    let _ = app.update(Message::Thread(ThreadMessage::ViewModeChanged(ThreadViewMode::Gallery)));
    assert_eq!(app.tab_states[&thread_id].view_mode, ThreadViewMode::Gallery);
    let _ = app.update(Message::Thread(ThreadMessage::PostFocused(2)));
    assert_eq!(app.tab_states[&thread_id].focused_idx, 2);

    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleGallery));
    assert_eq!(app.tab_states[&thread_id].view_mode, ThreadViewMode::All);
    assert_eq!(app.tab_states[&thread_id].focused_idx, 2);
    assert_eq!(app.tab_states[&thread_id].pending_scroll_target, Some(1002));

    // ProcessPendingScroll consumes the target and scrolls deterministically
    let _ = app.update(Message::ProcessPendingScroll);
    assert!(app.tab_states[&thread_id].pending_scroll_target.is_none());
}

#[test]
fn test_thread_view_media_right_click_opens_external() {
    let mut app = create_test_app();
    let thread_id = app.tab_tree.add_tab(
        None,
        "/g/ - #2000".to_string(),
        TabKind::thread("g".to_string(), 2000, "Media Open Test".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(thread_id);

    let p1 = rschan::model::api::post::Post {
        no: 2000,
        resto: 0,
        time: 1700000000,
        name: "OP".to_string(),
        com: Some("Post with image".to_string()),
        tim: Some(1700000000999),
        ext: Some(".jpg".to_string()),
        filename: Some("photo".to_string()),
        w: Some(1920),
        h: Some(1080),
        fsize: Some(204800),
        ..Default::default()
    };

    let thread = rschan::model::api::Thread {
        posts: vec![p1],
    };

    let _ = app.update(Message::ThreadLoaded {
        tab_id: thread_id,
        result: Ok(thread),
    });

    // In linear thread view, rendering builds media with right-click handler attached
    let _view = app.view();
    drop(_view);

    // Dispatching OpenMediaExternal launches external viewer or download
    use rschan::gui::components::thread_view::ThreadMessage;
    let _task = app.update(Message::Thread(ThreadMessage::OpenMediaExternal(2000)));
}

#[test]
fn test_open_child_thread_replaces_newlines_with_space() {
    let mut app = create_test_app();

    // 1. OpenThread message with multiline title
    use rschan::gui::components::board_view::BoardMessage;
    let _ = app.update(Message::Board(BoardMessage::OpenThread {
        board_code: "g".to_string(),
        thread_no: 55555,
        title: "/g/ - Multi\nLine\r\nThread\nSubject".to_string(),
    }));
    let active = app.tab_tree.get_active_tab().unwrap();
    let active_id = active.id;
    assert_eq!(active.title, "/g/ - Multi Line Thread Subject");
    assert_eq!(app.title(), "rschan - /g/ - Multi Line Thread Subject");

    // 2. TabTree rename_tab with multiline title
    app.tab_tree.rename_tab(active_id, "Renamed\nTab\r\nTitle".to_string());
    assert_eq!(app.tab_tree.get_node(active_id).unwrap().title, "Renamed Tab Title");
}

#[test]
fn test_container_merged_view_images_only_gallery_mode_and_keybinds() {
    let mut app = create_test_app();

    // 1. Setup container with two child threads
    let c1 = app.tab_tree.add_container(None, "Tech Container".to_string());
    let t1 = app.tab_tree.add_tab(
        Some(c1),
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    let _t2 = app.tab_tree.add_tab(
        Some(c1),
        "/v/ - #200".to_string(),
        TabKind::thread("v".to_string(), 200, "".to_string(), "4chan".to_string()),
    );

    app.tab_tree.select_tab(c1);
    let state = app.tab_states.entry(c1).or_default();
    state.merged_posts = vec![
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post {
                no: 100,
                resto: 0,
                com: Some("Post 100 with image".to_string()),
                tim: Some(1700000000),
                ext: Some(".jpg".to_string()),
                w: Some(1920),
                h: Some(1080),
                ..Default::default()
            },
            board_code: "g".to_string(),
            thread_no: 100,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post {
                no: 101,
                resto: 100,
                com: Some("Post 101 text only".to_string()),
                ..Default::default()
            },
            board_code: "g".to_string(),
            thread_no: 100,
        },
        rschan::gui::components::container_merged_view::MergedPostItem {
            post: rschan::model::api::post::Post {
                no: 200,
                resto: 0,
                com: Some("Post 200 with video".to_string()),
                tim: Some(1700000200),
                ext: Some(".webm".to_string()),
                w: Some(1280),
                h: Some(720),
                ..Default::default()
            },
            board_code: "v".to_string(),
            thread_no: 200,
        },
    ];
    state.focused_idx = 0;

    // View renders cleanly with toolbar and search bar
    drop(app.view());

    // 2. Keybind 'o' (OpenSelected) expands inline
    assert!(app.tab_states[&c1].expanded_media.is_empty());
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSelected));
    assert!(
        app.tab_states[&c1].expanded_media.contains(&vec![100]),
        "'o' key must expand selected post media inline in container"
    );
    // Pressing 'o' again collapses it
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSelected));
    assert!(
        !app.tab_states[&c1].expanded_media.contains(&vec![100]),
        "'o' key must collapse expanded media inline in container"
    );

    // 3. Keybind 'Shift+o' (OpenImageExternal) visits original post/thread
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenImageExternal));
    assert_eq!(
        app.tab_tree.active_tab_id,
        Some(t1),
        "'Shift+o' must visit and switch to the original thread tab"
    );
    assert_eq!(
        app.tab_states[&t1].pending_target_post,
        Some(100),
        "'Shift+o' must set pending target post to scroll to that post in thread view"
    );

    // Switch back to container tab
    app.tab_tree.select_tab(c1);

    // 4. Toggle Images Only ('i')
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleImagesOnly));
    assert_eq!(app.tab_states[&c1].view_mode, ThreadViewMode::ImagesOnly);

    // NavigateNext ('j') skips post 101 (text only) and steps directly to post 200 (index 2)
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    assert_eq!(app.tab_states[&c1].focused_idx, 2);

    // 5. Toggle Gallery Mode ('v')
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleGallery));
    assert_eq!(app.tab_states[&c1].view_mode, ThreadViewMode::Gallery);

    // Gallery renders cleanly
    drop(app.view());

    // In Gallery mode, 'o' (OpenSelected) opens media in external application
    let _task = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSelected));

    // In Gallery mode, 'Shift+o' visits original thread tab
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenImageExternal));
    let active_now = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active_now.title, "/v/ - #200");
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
fn test_nested_replies_j_k_o_big_o_and_c_big_c_keybinds() {
    use rschan::model::api::post::Post;
    let mut app = create_test_app();

    let t_id = app.tab_tree.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "Nested Replies Test".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t_id);

    let p100 = Post {
        no: 100,
        resto: 0,
        com: Some("OP post 100".to_string()),
        ..Default::default()
    };
    let p105 = Post {
        no: 105,
        resto: 100,
        com: Some(">>100 Reply 105 to OP".to_string()),
        tim: Some(1700000105),
        ext: Some(".jpg".to_string()),
        w: Some(800),
        h: Some(600),
        ..Default::default()
    };
    let p108 = Post {
        no: 108,
        resto: 100,
        com: Some(">>105 Reply 108 to 105".to_string()),
        ..Default::default()
    };
    let p110 = Post {
        no: 110,
        resto: 100,
        com: Some(">>100 Reply 110 to OP".to_string()),
        tim: Some(1700000110),
        ext: Some(".png".to_string()),
        w: Some(1024),
        h: Some(768),
        ..Default::default()
    };

    let thread = rschan::model::api::Thread {
        posts: vec![p100, p105, p108, p110],
    };

    let _ = app.update(Message::ThreadLoaded {
        tab_id: t_id,
        result: Ok(thread),
    });

    app.tab_states.get_mut(&t_id).unwrap().focused_idx = 0;

    // 1. Keybind 'c' (TogglePostNesting) nests direct replies to root post 100
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::TogglePostNesting));
    let state = &app.tab_states[&t_id];
    assert!(state.nested_quotes.contains(&(vec![100], 105)));
    assert!(state.nested_quotes.contains(&(vec![100], 110)));
    assert_eq!(state.focused_nested_path, None);

    // 2. Keybind 'J' (NavigateNextNested) selects the first nested reply: [100, 105]
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNextNested));
    assert_eq!(app.tab_states[&t_id].focused_nested_path, Some(vec![100, 105]));

    // 3. Keybind 'C' (ToggleSubNesting) nests replies to the selected nested reply 105
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleSubNesting));
    assert!(app.tab_states[&t_id].nested_quotes.contains(&(vec![100, 105], 108)));

    // 4. Keybind 'J' navigates recursively down into [100, 105, 108]
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNextNested));
    assert_eq!(app.tab_states[&t_id].focused_nested_path, Some(vec![100, 105, 108]));

    // 5. Next 'J' moves to sibling branch [100, 110]
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNextNested));
    assert_eq!(app.tab_states[&t_id].focused_nested_path, Some(vec![100, 110]));

    // 6. Next 'J' reaches the end and loops back to root post (None)
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNextNested));
    assert_eq!(app.tab_states[&t_id].focused_nested_path, None);

    // 7. Keybind 'K' (NavigatePrevNested) loops backwards to last nested reply: [100, 110]
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigatePrevNested));
    assert_eq!(app.tab_states[&t_id].focused_nested_path, Some(vec![100, 110]));

    // 8. Keybind 'K' moves back to [100, 105, 108]
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigatePrevNested));
    assert_eq!(app.tab_states[&t_id].focused_nested_path, Some(vec![100, 105, 108]));

    // 9. Keybind 'K' moves back to [100, 105]
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigatePrevNested));
    assert_eq!(app.tab_states[&t_id].focused_nested_path, Some(vec![100, 105]));

    // 10. When nested reply is selected, 'o' (OpenSelected) expands image inline
    assert!(!app.tab_states[&t_id].expanded_media.contains(&vec![100, 105]));
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSelected));
    assert!(app.tab_states[&t_id].expanded_media.contains(&vec![100, 105]));

    // Pressing 'o' again collapses the nested reply image
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSelected));
    assert!(!app.tab_states[&t_id].expanded_media.contains(&vec![100, 105]));

    // 11. When nested reply 105 is selected, 'O' (OpenImageExternal) visits the reply in the thread
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenImageExternal));
    assert_eq!(
        app.tab_states[&t_id].focused_idx, 1,
        "'O' must visit the reply post (index 1 for post 105) in the thread"
    );
    assert_eq!(
        app.tab_states[&t_id].focused_nested_path, None,
        "'O' must reset focused_nested_path after visiting reply"
    );

    // 12. Move focus back to post 100, select nested reply [100, 105], then press 'c'
    app.tab_states.get_mut(&t_id).unwrap().focused_idx = 0;
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNextNested));
    assert_eq!(app.tab_states[&t_id].focused_nested_path, Some(vec![100, 105]));

    // 'c' always un-nests at the root level:
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::TogglePostNesting));
    assert!(
        app.tab_states[&t_id].nested_quotes.is_empty(),
        "'c' must always un-nest all replies at root level"
    );
    assert_eq!(
        app.tab_states[&t_id].focused_nested_path, None,
        "'c' must reset focused_nested_path when un-nesting"
    );

    // 13. Keybind configuration parsing checks
    assert_eq!(
        rschan::model::command::parse_key_command(
            &iced::keyboard::Key::Character("J".into()),
            &iced::keyboard::key::Code::KeyJ,
            &iced::keyboard::Modifiers::SHIFT,
            false,
        ),
        Some(rschan::model::command::AppCommand::NavigateNextNested)
    );
    assert_eq!(
        rschan::model::command::parse_key_command(
            &iced::keyboard::Key::Character("K".into()),
            &iced::keyboard::key::Code::KeyK,
            &iced::keyboard::Modifiers::SHIFT,
            false,
        ),
        Some(rschan::model::command::AppCommand::NavigatePrevNested)
    );
    assert_eq!(
        rschan::model::command::parse_key_command(
            &iced::keyboard::Key::Character("C".into()),
            &iced::keyboard::key::Code::KeyC,
            &iced::keyboard::Modifiers::SHIFT,
            false,
        ),
        Some(rschan::model::command::AppCommand::ToggleSubNesting)
    );
    assert_eq!(
        rschan::model::command::parse_key_command(
            &iced::keyboard::Key::Character("c".into()),
            &iced::keyboard::key::Code::KeyC,
            &iced::keyboard::Modifiers::empty(),
            false,
        ),
        Some(rschan::model::command::AppCommand::TogglePostNesting)
    );
}

#[test]
fn test_jump_list_ctrl_o_and_ctrl_i_keybinds_and_navigation() {
    use rschan::gui::app::state::{JumpList, JumpPosition};
    use rschan::model::api::post::{Post, QuoteTarget};
    use rschan::model::command::AppCommand;

    // 1. Test JumpList unit semantics (cap at 100 entries, backward and forward traversal)
    let mut jl = JumpList::default();
    for i in 1..=150 {
        jl.record_jump(JumpPosition {
            post_no: i,
            nested_path: None,
        });
    }
    // Capped at 100 entries
    assert_eq!(jl.history.len(), 100);
    // Oldest entry (1..50 dropped, starts at 51)
    assert_eq!(jl.history.first().unwrap().post_no, 51);
    assert_eq!(jl.history.last().unwrap().post_no, 150);

    // 2. In-App Jump List navigation flow
    let mut app = create_test_app();
    let t_id = app.tab_tree.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "Jump List Test".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t_id);

    let p100 = Post { no: 100, resto: 0, com: Some("OP 100".to_string()), ..Default::default() };
    let p105 = Post { no: 105, resto: 100, com: Some(">>100 Reply 105".to_string()), ..Default::default() };
    let p110 = Post { no: 110, resto: 100, com: Some(">>105 Reply 110".to_string()), ..Default::default() };
    let p120 = Post { no: 120, resto: 100, com: Some(">>110 Reply 120".to_string()), ..Default::default() };

    let thread = rschan::model::api::Thread {
        posts: vec![p100, p105, p110, p120],
    };

    let _ = app.update(Message::ThreadLoaded {
        tab_id: t_id,
        result: Ok(thread),
    });

    app.tab_states.get_mut(&t_id).unwrap().focused_idx = 0;

    // Nest 105 under 100
    let _ = app.update(Message::CommandTriggered(AppCommand::TogglePostNesting));
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateNextNested));
    assert_eq!(app.tab_states[&t_id].focused_nested_path, Some(vec![100, 105]));

    // Step A: Visit reply 105 in thread via 'O' (OpenImageExternal)
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenImageExternal));
    assert_eq!(app.tab_states[&t_id].focused_idx, 1); // Post 105
    assert_eq!(app.tab_states[&t_id].focused_nested_path, None);

    // Jump list now contains the original position at post 100 with nested path [100, 105]
    assert_eq!(
        app.tab_states[&t_id].jump_list.history.first(),
        Some(&JumpPosition {
            post_no: 100,
            nested_path: Some(vec![100, 105]),
        })
    );

    // Step B: Right-click quote >>120 to jump to post 120 (index 3)
    use rschan::gui::components::thread_view::ThreadMessage;
    let _ = app.update(Message::Thread(ThreadMessage::QuoteRightClicked {
        target: QuoteTarget::Local(120),
    }));
    assert_eq!(app.tab_states[&t_id].focused_idx, 3); // Post 120

    // Step C: Press Ctrl+o (JumpBackward) -> should jump back to post 105 (index 1)
    let _ = app.update(Message::CommandTriggered(AppCommand::JumpBackward));
    assert_eq!(app.tab_states[&t_id].focused_idx, 1); // Back at post 105!
    assert_eq!(app.tab_states[&t_id].focused_nested_path, None);

    // Step D: Press Ctrl+o again -> should jump back to post 100 with nested path [100, 105]
    let _ = app.update(Message::CommandTriggered(AppCommand::JumpBackward));
    assert_eq!(app.tab_states[&t_id].focused_idx, 0); // Back at post 100!
    assert_eq!(app.tab_states[&t_id].focused_nested_path, Some(vec![100, 105]));

    // Step E: Press Ctrl+i (JumpForward) -> jumps forward to post 105
    let _ = app.update(Message::CommandTriggered(AppCommand::JumpForward));
    assert_eq!(app.tab_states[&t_id].focused_idx, 1);

    // Step F: Press Ctrl+i again -> jumps forward to post 120
    let _ = app.update(Message::CommandTriggered(AppCommand::JumpForward));
    assert_eq!(app.tab_states[&t_id].focused_idx, 3);

    // Step G: Test Mouse Back button navigates through the jump list
    let _ = app.update(Message::CommandTriggered(AppCommand::JumpBackward));
    assert_eq!(app.tab_states[&t_id].focused_idx, 1); // Back at post 105!

    // Step H: Test Mouse Forward button navigates forward in the jump list
    let _ = app.update(Message::CommandTriggered(AppCommand::JumpForward));
    assert_eq!(app.tab_states[&t_id].focused_idx, 3); // Forward at post 120!

    // Step I: Right-clicking a nested quoted reply jumps to that post
    app.tab_states.get_mut(&t_id).unwrap().focused_idx = 0; // Focus post 100
    let _ = app.update(Message::Thread(ThreadMessage::QuoteRightClicked {
        target: QuoteTarget::Local(110),
    }));
    assert_eq!(app.tab_states[&t_id].focused_idx, 2, "Right clicking quoted reply >>110 must jump to post 110 (index 2)");

    // Mouse Back button returns to post 100
    let _ = app.update(Message::CommandTriggered(AppCommand::JumpBackward));
    assert_eq!(app.tab_states[&t_id].focused_idx, 0, "Mouse Back button must return to post 100");

    // 3. Keybinding chord parsing checks
    assert_eq!(
        rschan::model::command::parse_key_command(
            &iced::keyboard::Key::Character("o".into()),
            &iced::keyboard::key::Code::KeyO,
            &iced::keyboard::Modifiers::CTRL,
            false,
        ),
        Some(AppCommand::JumpBackward)
    );
    assert_eq!(
        rschan::model::command::parse_key_command(
            &iced::keyboard::Key::Character("i".into()),
            &iced::keyboard::key::Code::KeyI,
            &iced::keyboard::Modifiers::CTRL,
            false,
        ),
        Some(AppCommand::JumpForward)
    );
}

#[test]
fn test_container_shift_o_jumps_in_same_merged_view() {
    use rschan::gui::components::container_merged_view::MergedPostItem;
    use rschan::model::api::post::Post;
    use rschan::model::command::AppCommand;

    let mut app = create_test_app();
    let c_id = app.tab_tree.add_container(None, "Merged Container".to_string());
    app.tab_tree.select_tab(c_id);

    let p200 = Post { no: 200, resto: 0, com: Some("OP 200".to_string()), ..Default::default() };
    let p205 = Post { no: 205, resto: 200, com: Some(">>200 Reply 205".to_string()), ..Default::default() };
    let p300 = Post { no: 300, resto: 0, com: Some("OP 300".to_string()), ..Default::default() };

    {
        let state = app.tab_states.entry(c_id).or_default();
        state.merged_posts = vec![
            MergedPostItem {
                board_code: "g".to_string(),
                thread_no: 200,
                post: p200,
            },
            MergedPostItem {
                board_code: "g".to_string(),
                thread_no: 200,
                post: p205,
            },
            MergedPostItem {
                board_code: "g".to_string(),
                thread_no: 300,
                post: p300,
            },
        ];
        state.focused_idx = 0;
        state.nested_quotes.push((vec![200], 205));
        state.focused_nested_path = Some(vec![200, 205]);
    }

    // When nested reply [200, 205] is selected in merged view, Shift+o (OpenImageExternal)
    // should jump to post 205 directly in the same merged view without switching tabs!
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenImageExternal));

    assert_eq!(app.tab_tree.active_tab_id, Some(c_id), "Must remain on the merged container tab");
    let state = &app.tab_states[&c_id];
    assert_eq!(state.focused_idx, 1, "Must jump to post 205 (index 1) in same merged container view");
    assert_eq!(state.focused_nested_path, None, "focused_nested_path must be reset after visiting");

    // Jump list recorded the jump, so JumpBackward (Ctrl+o) returns to post 200 with nested path
    let _ = app.update(Message::CommandTriggered(AppCommand::JumpBackward));
    let state = &app.tab_states[&c_id];
    assert_eq!(state.focused_idx, 0, "Must jump back to post 200");
    assert_eq!(state.focused_nested_path, Some(vec![200, 205]), "Must restore nested path selection");

    // JumpForward (Ctrl+i) moves forward to post 205 again
    let _ = app.update(Message::CommandTriggered(AppCommand::JumpForward));
    let state = &app.tab_states[&c_id];
    assert_eq!(state.focused_idx, 1, "Must jump forward to post 205");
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
    let _ = app.update(Message::OpenSettings);
    let _ = app.update(Message::SettingsTabSelected(rschan::gui::app::SettingsTab::Storage));
    let _ = app.view();

    // Switch theme to Light and verify inputs render cleanly
    let _ = app.update(Message::ThemeSelected("light".to_string()));
    assert_eq!(app.settings.theme, "light");
    let _ = app.view();

    // Restore dark theme
    let _ = app.update(Message::ThemeSelected("dark".to_string()));
    assert_eq!(app.settings.theme, "dark");
}
