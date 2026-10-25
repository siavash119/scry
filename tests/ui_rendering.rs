use rschan::iced_ui::app::{IcedApp, Message};
use rschan::iced_ui::components::board_view::BoardMessage;
use rschan::iced_ui::components::sidebar::SidebarMessage;
use rschan::iced_ui::components::thread_view::{ThreadMessage, ThreadViewMode};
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
    app
}

#[test]
fn test_iced_app_initialization_and_default_tab() {
    let app = create_test_app();
    assert_eq!(app.title(), "rschan - 4chan Browser (Iced)");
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

    // Search keybinds
    assert_eq!(
        parse_key_command(&Key::Character("/".into()), &Code::Slash, &empty_mod, false),
        Some(AppCommand::OpenSearch)
    );
    assert_eq!(
        parse_key_command(&Key::Character("f".into()), &Code::KeyF, &ctrl_mod, false),
        Some(AppCommand::OpenSearch)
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

    // 6. Media expansion toggle (e, E)
    let _ = app.update(Message::Thread(ThreadMessage::ToggleExpandMedia(999)));
    assert!(app.tab_states[&active_id].expanded_media.contains(&999));
    let _ = app.update(Message::Thread(ThreadMessage::ToggleExpandMedia(999)));
    assert!(!app.tab_states[&active_id].expanded_media.contains(&999));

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
    state1.expanded_media = vec![99];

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

    let _ = app.update(Message::TabSelected(t2_id));
    assert_eq!(app.is_refreshing, false);
    assert_eq!(app.tab_states[&t2_id].focused_idx, 3);
    assert_eq!(app.tab_states[&t2_id].search_filter, "mario");

    // Switch back to Tab 1: all state MUST be perfectly preserved without reloading!
    let _ = app.update(Message::TabSelected(t1_id));
    assert_eq!(app.is_refreshing, false);
    let restored_state1 = &app.tab_states[&t1_id];
    assert_eq!(restored_state1.focused_idx, 15);
    assert_eq!(restored_state1.search_filter, "rust");
    assert_eq!(restored_state1.view_mode, ThreadViewMode::ImagesOnly);
    assert_eq!(restored_state1.expanded_media, vec![99]);
    assert!(restored_state1.thread_data.is_some());
    assert_eq!(restored_state1.thread_data.as_ref().unwrap().posts[0].no, 1234);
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

    // 3. Select Tab 2: unread_count resets to 0
    let _ = app.update(Message::TabSelected(t2));
    let node_after = app.tab_tree.get_node(t2).unwrap();
    assert_eq!(node_after.unread_count, 0);
    assert!(app.tab_states[&t2].thread_data.is_some());
    assert_eq!(app.tab_states[&t2].thread_data.as_ref().unwrap().posts.len(), 5);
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

    let thread_dir = rschan::model::api::client::thread_archive_dir(&temp_dir, "wsg", 777);
    let _ = std::fs::create_dir_all(&thread_dir);
    let original_video_file = thread_dir.join("1700000000.webm");

    // 1. Initial state: original video file does NOT exist on disk
    assert!(!original_video_file.exists());

    // 2. Rendering or resolving thumbnail does NOT create or download the original video
    let thumb_opt = rschan::iced_ui::media::resolve_thread_thumbnail(&temp_dir, "wsg", 777, &post);
    assert_eq!(thumb_opt, None); // Thumbnail not downloaded yet
    assert!(!original_video_file.exists(), "Original media must NOT be requested by thumbnail view");

    // 3. Only when expanding is resolve_thread_media invoked
    let (media_path, remote_url) = rschan::iced_ui::media::resolve_thread_media(&temp_dir, "wsg", 777, &post);
    assert!(remote_url.contains("1700000000.webm"));
    assert_eq!(media_path, None); // Triggers on-demand background download only now

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_settings_save_and_reload() {
    let temp_dir = std::env::temp_dir().join(format!("rschan_settings_test_{}", std::process::id()));
    let config_file = temp_dir.join("settings.json");

    let mut settings = AppSettings::default();
    settings.post_font_scale = 1.35;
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
    let _ = app.update(Message::Thread(rschan::iced_ui::components::thread_view::ThreadMessage::JumpToNewPosts));
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count, 0);
    assert_eq!(app.tab_states[&t1].unread_count, 0);
    assert_eq!(app.tab_states[&t1].focused_idx, 4);
}
