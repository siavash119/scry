#![cfg(feature = "iced")]

mod common;
use common::{chan_tab_kind_to_shell, create_test_app, create_test_app_with_shell_tree};

use scry_core::{ShellCommand, TabTree};
use scry_iced::{
    BrowserShell, DropPosition, DropTarget, PluginRoute, RouterHeaderAction, ShellMessage,
    ShellProfile, SidebarMessage, ViewRouter, is_tab_title_cut_off, key_press_input_from_iced,
    truncate_tab_title,
};
use scry_plugin_chan::gui::app::{CHAN_PLUGIN_ID, ChanPlugin, Message};
use scry_plugin_chan::gui::components::thread_view::ThreadViewMode;
use scry_plugin_chan::model::command::ChanCommand;
use scry_plugin_chan::model::tab::{ChanRoute, ChanTabKindExt, TabKind};

#[test]
fn test_iced_app_initialization_and_default_tab() {
    let app = create_test_app();
    assert_eq!(app.title(), "scry-chan - /g/ - Technology");
    assert_eq!(app.tree().nodes.len(), 1);

    let active_tab = app.tree().get_active_tab().unwrap();
    assert_eq!(active_tab.title, "/g/ - Technology");
    assert!(matches!(
        app.active_chan_kind(),
        Some(TabKind::View(ChanRoute::Board { .. }))
    ));
}

#[test]
fn test_sidebar_url_input_opens_boards_and_threads() {
    let mut app = create_test_app();
    assert_eq!(app.tree().nodes.len(), 1);
    let initial_g_tab_id = app.active_tab_id().unwrap();

    // 1. Shorthand board "v"
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("v".to_string()));
    assert_eq!(app.active_url_input(), "v");
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    assert_eq!(app.active_url_input(), "https://boards.4chan.org/v/");
    assert_eq!(app.tree().nodes.len(), 2);
    let v_tab_id = app.active_tab_id().unwrap();
    let active_tab = app.tree().get_active_tab().unwrap();
    assert_eq!(active_tab.title, "/v/ - Board");
    assert!(matches!(
        app.active_chan_kind(),
        Some(TabKind::View(ChanRoute::Board { ref board_code, .. })) if board_code == "v"
    ));

    // 2. Shorthand thread "a/445566"
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("a/445566".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    assert_eq!(app.tree().nodes.len(), 3);
    let a_thread_tab_id = app.active_tab_id().unwrap();
    let active_tab2 = app.tree().get_active_tab().unwrap();
    assert_eq!(active_tab2.title, "/a/ - #445566");
    assert!(matches!(
        app.active_chan_kind(),
        Some(TabKind::View(ChanRoute::Thread { ref board_code, thread_no, .. }))
            if board_code == "a" && thread_no == 445566
    ));

    // 3. Full 4chan URL "https://boards.4channel.org/biz/thread/998811"
    let _ = app.sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4channel.org/biz/thread/998811/crypto".to_string(),
    ));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    assert_eq!(app.tree().nodes.len(), 4);
    let biz_thread_tab_id = app.active_tab_id().unwrap();
    let active_tab3 = app.tree().get_active_tab().unwrap();
    assert_eq!(active_tab3.title, "/biz/ - #998811");
    assert!(matches!(
        app.active_chan_kind(),
        Some(TabKind::View(ChanRoute::Thread { ref board_code, thread_no, .. }))
            if board_code == "biz" && thread_no == 998811
    ));

    // 4. Submitting an already-open board ("g") opens a duplicate board index tab and sets canonical URI
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("g".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    assert_eq!(app.active_url_input(), "https://boards.4chan.org/g/");
    assert_eq!(app.tree().nodes.len(), 5);
    assert_ne!(app.active_tab_id(), Some(initial_g_tab_id));
    let dup_g_tab = app.tree().get_active_tab().unwrap();
    assert_eq!(dup_g_tab.title, "/g/ - Board");
    assert!(matches!(
        app.active_chan_kind(),
        Some(TabKind::View(ChanRoute::Board { ref board_code, .. })) if board_code == "g"
    ));

    // 5. Submitting an already-open thread ("a/445566#p445566") focuses the existing thread tab
    let _ = app.sidebar(SidebarMessage::UrlInputChanged(
        "a/445566#p445566".to_string(),
    ));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    assert_eq!(
        app.active_url_input(),
        "https://boards.4chan.org/a/thread/445566"
    );
    assert_eq!(app.tree().nodes.len(), 5);
    assert_eq!(app.active_tab_id(), Some(a_thread_tab_id));
    assert_eq!(app.tab_blink().map(|b| b.tab_id), Some(a_thread_tab_id));

    // 6. Opening a New Tab (blank tab) and submitting an already-open thread ("biz/998811") removes the blank tab and focuses the existing thread tab
    let _ = app.shell_cmd(ShellCommand::NewTab);
    assert_eq!(app.tree().nodes.len(), 6);
    assert_eq!(app.active_url_input(), "");
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("biz/998811".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    assert_eq!(
        app.active_url_input(),
        "https://boards.4chan.org/biz/thread/998811"
    );
    assert_eq!(app.tree().nodes.len(), 5);
    assert_eq!(app.active_tab_id(), Some(biz_thread_tab_id));
    let _ = v_tab_id;
}

#[test]
fn test_iced_app_session_saving_and_restoring() {
    let sandbox = scry_plugin_chan::model::settings::TestSandbox::new("session_restore");
    let temp_session = sandbox.join("session.json");

    // 1. Start test app, add tabs, and save WorkspaceSession to dedicated file
    let mut app = create_test_app();
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("biz".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    let active = app.tree().get_active_tab().unwrap();
    assert_eq!(active.title, "/biz/ - Board");

    let session = app
        .workspace()
        .to_session_snapshot()
        .expect("non-private session snapshot");
    std::fs::write(&temp_session, serde_json::to_string_pretty(&session).unwrap()).unwrap();

    // 2. Reload WorkspaceSession from that file into a new app instance
    let raw = std::fs::read_to_string(&temp_session).expect("Should read saved session");
    let loaded_session: scry_core::WorkspaceSession<PluginRoute> =
        serde_json::from_str(&raw).expect("Should deserialize WorkspaceSession");
    let restored_tree = TabTree::<PluginRoute>::from_window_snapshot(
        loaded_session.windows.into_iter().next().expect("window snapshot"),
        1,
    );
    let app2 = create_test_app_with_shell_tree(sandbox.path().to_path_buf(), restored_tree);
    let active2 = app2.tree().get_active_tab().unwrap();
    assert_eq!(active2.title, "/biz/ - Board");
}

#[test]
fn test_open_application_with_empty_tab_tree_does_not_add_tabs() {
    let sandbox = scry_plugin_chan::model::settings::TestSandbox::new("empty_tree");
    let temp_session = sandbox.join("session.json");

    // 1. Save an empty tab tree snapshot to session file
    let empty_tree = TabTree::<PluginRoute>::new();
    assert_eq!(empty_tree.nodes.len(), 0);
    let empty_snap = empty_tree.to_window_snapshot(1280, 840, true);
    let session = scry_core::WorkspaceSession {
        windows: vec![empty_snap],
        focused_window_index: Some(0),
        closed_tabs: Vec::new(),
        closed_windows: Vec::new(),
    };
    std::fs::write(&temp_session, serde_json::to_string_pretty(&session).unwrap()).unwrap();

    // 2. Load session from file - must preserve empty state without adding defaults
    let raw = std::fs::read_to_string(&temp_session).unwrap();
    let loaded_session: scry_core::WorkspaceSession<PluginRoute> =
        serde_json::from_str(&raw).expect("Empty session file must load successfully");
    let loaded_tree = TabTree::<PluginRoute>::from_window_snapshot(
        loaded_session.windows.into_iter().next().unwrap(),
        1,
    );
    assert_eq!(loaded_tree.nodes.len(), 0);
    assert_eq!(loaded_tree.root_tabs.len(), 0);
    assert_eq!(loaded_tree.active_tab_id, None);

    // 3. Launch application with the empty tree
    let app = create_test_app_with_shell_tree(sandbox.path().to_path_buf(), loaded_tree);
    assert_eq!(
        app.tree().nodes.len(),
        0,
        "Application must not add new tabs when tab tree is empty"
    );
    assert_eq!(app.tree().root_tabs.len(), 0);
    assert_eq!(app.active_tab_id(), None);
    assert!(
        !app.chan().is_refreshing,
        "Should not be refreshing on empty tree"
    );
    assert_eq!(app.title(), "scry-chan");

    // 4. View renders cleanly without errors or panics
    let _view = app.view();
    drop(_view);
}

#[test]
fn test_switching_tabs_does_not_auto_refresh() {
    let mut app = create_test_app();

    // Tab 1: Create and switch to thread
    let t1_id = app.add_tab(
        None,
        "/g/ - #1234",
        TabKind::thread("g", 1234, "", "4chan"),
    );

    // Populate Tab 1 state: posts, focus position = 15, search filter = "rust", view mode = ImagesOnly, expanded media = [99]
    {
        let state1 = app.tab_mut(t1_id);
        state1.set_thread_data(Some(scry_plugin_chan::model::api::Thread {
            posts: vec![scry_plugin_chan::model::api::post::Post {
                no: 1234,
                time: 1600000000,
                name: "Anon".to_string(),
                sub: Some("Cached Thread Sub".to_string()),
                com: Some("Cached content".to_string()),
                resto: 0,
                ..Default::default()
            }],
            ..Default::default()
        }));
        state1.focus_item(15);
        state1.set_search_filter("rust".to_string());
        state1.set_view_mode_raw(ThreadViewMode::ImagesOnly);
        state1.set_media_expanded_at_path(&[99], true);
        state1.set_scroll_y(1250.0);
    }

    // Tab 2: Create a second tab and switch to it
    let t2_id = app.add_tab(None, "/v/ - Board", TabKind::board("v", "4chan"));
    {
        let state2 = app.tab_mut(t2_id);
        state2.set_board_data(Some(scry_plugin_chan::model::api::index::IndexPage { threads: vec![] }));
        state2.focus_item(3);
        state2.set_search_filter("mario".to_string());
        state2.set_scroll_y(450.0);
    }

    let _ = app.select_tab(t2_id);
    assert!(!app.chan().is_refreshing);
    assert_eq!(app.tab(t2_id).focused_idx(), 3);
    assert_eq!(app.tab(t2_id).search_filter(), "mario");
    assert_eq!(app.tab(t2_id).scroll_y(), 450.0);

    // Switch back to Tab 1: all state MUST be perfectly preserved without reloading!
    let _ = app.select_tab(t1_id);
    assert!(!app.chan().is_refreshing);
    let restored_state1 = app.tab(t1_id);
    assert_eq!(restored_state1.focused_idx(), 15);
    assert_eq!(restored_state1.search_filter(), "rust");
    assert_eq!(restored_state1.view_mode(), ThreadViewMode::ImagesOnly);
    assert_eq!(restored_state1.expanded_media_paths(), vec![vec![99]]);
    assert_eq!(restored_state1.scroll_y(), 1250.0);
    assert!(restored_state1.thread_data().is_some());
    assert_eq!(restored_state1.thread_data().unwrap().posts[0].no, 1234);

    // Switch back to Tab 2: verify Tab 2's scroll_y is also preserved!
    let _ = app.select_tab(t2_id);
    assert_eq!(app.tab(t2_id).scroll_y(), 450.0);
}

#[test]
fn test_background_tab_auto_updates_and_shows_unread_count() {
    let mut app = create_test_app();

    // 1. Add background thread tab
    let t2 = app.add_tab(
        None,
        "/g/ - #110111460",
        TabKind::thread("g", 110111460, "", "4chan"),
    );

    // Initial post count for thread 2 was 2
    app.tab_mut(t2).set_thread_data(Some(scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 1,
                name: "Anon".to_string(),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 2,
                name: "Anon".to_string(),
                ..Default::default()
            },
        ],
        ..Default::default()
    }));

    // Tab 1 (board) is active, Tab 2 is in background
    let root_tab = app.tree().root_tabs[0];
    let _ = app.select_tab(root_tab);
    assert_eq!(app.active_tab_id(), Some(root_tab));

    // 2. Simulate auto-update tick receiving 3 new posts for background tab 2 (total 5 posts)
    let updated_thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 1,
                name: "Anon".to_string(),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 2,
                name: "Anon".to_string(),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 3,
                name: "Anon".to_string(),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 4,
                name: "Anon".to_string(),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 5,
                name: "Anon".to_string(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let _ = app.send_thread_auto_updated(t2, "g", 110111460, Ok(updated_thread));

    // Verify Tab 2 unread_count incremented by 3 in background
    let node = app.tree().get_node(t2).unwrap();
    assert_eq!(node.badge.primary_count, 3);

    // 3. Select Tab 2: unread_count is PRESERVED (still 3) because user has not scrolled to new posts!
    let _ = app.select_tab(t2);
    let node_after = app.tree().get_node(t2).unwrap();
    assert_eq!(node_after.badge.primary_count, 3);
    assert_eq!(app.tab(t2).unread_count(), 3);
    assert!(app.tab(t2).thread_data().is_some());
    assert_eq!(app.tab(t2).thread_data().unwrap().posts.len(), 5);

    // 4. Focus post index 2 (first new post): unread_count decrements to 2
    let _ = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::PostFocused(2),
    ));
    assert_eq!(app.tree().get_node(t2).unwrap().badge.primary_count, 2);
    assert_eq!(app.tab(t2).unread_count(), 2);

    // 5. Focus post index 3: unread_count decrements to 1
    let _ = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::PostFocused(3),
    ));
    assert_eq!(app.tree().get_node(t2).unwrap().badge.primary_count, 1);
    assert_eq!(app.tab(t2).unread_count(), 1);

    // 6. Focus post index 4 (last new post): unread_count decrements to 0
    let _ = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::PostFocused(4),
    ));
    assert_eq!(app.tree().get_node(t2).unwrap().badge.primary_count, 0);
    assert_eq!(app.tab(t2).unread_count(), 0);
}

#[test]
fn test_new_posts_badge_counter_lifecycle() {
    let mut app = create_test_app();

    // 1. Initial thread load: unread_count is 0 (not equal to total posts)
    let t1 = app.add_tab(
        None,
        "/g/ - #110111460",
        TabKind::thread("g", 110111460, "", "4chan"),
    );

    let initial_thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 1,
                name: "Anon".to_string(),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 2,
                name: "Anon".to_string(),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 3,
                name: "Anon".to_string(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let _ = app.send_thread_auto_updated(t1, "g", 110111460, Ok(initial_thread));

    assert_eq!(
        app.tree().get_node(t1).unwrap().badge.primary_count,
        0,
        "Initial thread load must not show unread badge"
    );
    assert_eq!(app.tab(t1).unread_count(), 0);

    // 2. User is reading at post 0; 2 new posts arrive
    app.tab_mut(t1).focus_item(0);
    let updated_thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 1,
                name: "Anon".to_string(),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 2,
                name: "Anon".to_string(),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 3,
                name: "Anon".to_string(),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 4,
                name: "Anon".to_string(),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 5,
                name: "Anon".to_string(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let _ = app.send_thread_auto_updated(t1, "g", 110111460, Ok(updated_thread));

    assert_eq!(
        app.tree().get_node(t1).unwrap().badge.primary_count,
        2,
        "Unread badge must increment by exactly 2"
    );
    assert_eq!(app.tab(t1).unread_count(), 2);

    // 3. User clicks JumpToNewPosts -> jumps to first new post (index 3, post #4), NOT the bottom (index 4),
    //    and decrements unread_count to 1 remaining unread post (#5 at index 4)
    let _ = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::JumpToNewPosts,
    ));
    assert_eq!(
        app.tab(t1).focused_idx(),
        3,
        "Must jump to the first new post (index 3), not the bottom (index 4)"
    );
    assert_eq!(app.tree().get_node(t1).unwrap().badge.primary_count, 1);
    assert_eq!(app.tab(t1).unread_count(), 1);

    // 4. Triggering ChanCommand::JumpToNewPosts keybind advances to the remaining unread post (index 4) and clears unread_count
    let _ = app.cmd(ChanCommand::JumpToNewPosts);
    assert_eq!(app.tab(t1).focused_idx(), 4);
    assert_eq!(app.tree().get_node(t1).unwrap().badge.primary_count, 0);
    assert_eq!(app.tab(t1).unread_count(), 0);

    // 5. Ctrl+o (JumpBackward) returns through jump_list back to index 3 and then index 0
    let _ = app.cmd(ChanCommand::JumpBackward);
    assert_eq!(app.tab(t1).focused_idx(), 3);
    let _ = app.cmd(ChanCommand::JumpBackward);
    assert_eq!(app.tab(t1).focused_idx(), 0);
}

#[test]
fn test_mouse_drag_and_drop_tab_control_workflow() {
    let mut app = create_test_app();

    let t1 = app.add_tab(None, "/g/ - Tech", TabKind::thread("g", 10, "", "4chan"));
    let t2 = app.add_tab(
        None,
        "/v/ - Video Games",
        TabKind::thread("v", 20, "", "4chan"),
    );
    let t3 = app.add_tab(
        None,
        "/wsg/ - Work Safe GIF",
        TabKind::thread("wsg", 30, "", "4chan"),
    );

    // Initial state: root tabs contain t1, t2, t3
    assert!(app.tree().root_tabs.contains(&t1));
    assert!(app.tree().root_tabs.contains(&t2));
    assert!(app.tree().root_tabs.contains(&t3));

    // 1. Start dragging t2 by pressing grab handle
    let _ = app.sidebar(SidebarMessage::DragStarted(t2));
    assert_eq!(app.dragged_tab(), Some(t2));
    assert_eq!(app.drop_target(), None);

    // Render view confirms drag banner and grab interaction
    let _ = app.view();

    // 2. Drag over t1 with position Into (nest t2 into t1)
    let _ = app.sidebar(SidebarMessage::DragOver(DropTarget {
        target_id: t1,
        position: DropPosition::Into,
    }));
    assert_eq!(
        app.drop_target().copied(),
        Some(DropTarget {
            target_id: t1,
            position: DropPosition::Into,
        })
    );

    // Render view confirms "📥 nest into" badge
    let _ = app.view();

    // 3. Drop t2 onto t1
    let _ = app.sidebar(SidebarMessage::Drop);
    assert_eq!(app.dragged_tab(), None);
    assert_eq!(app.drop_target(), None);
    assert_eq!(app.tree().get_node(t2).unwrap().parent_id, Some(t1));
    assert!(app.tree().get_node(t1).unwrap().children.contains(&t2));

    // 4. Start dragging t3 and drop before t2 inside t1
    let _ = app.sidebar(SidebarMessage::DragStarted(t3));
    let _ = app.sidebar(SidebarMessage::DragOver(DropTarget {
        target_id: t2,
        position: DropPosition::Before,
    }));
    let _ = app.sidebar(SidebarMessage::Drop);
    assert_eq!(app.tree().get_node(t3).unwrap().parent_id, Some(t1));
    assert_eq!(app.tree().get_node(t1).unwrap().children, vec![t3, t2]);

    // 5. Drag t2 and move to root end
    let _ = app.sidebar(SidebarMessage::DragStarted(t2));
    let _ = app.sidebar(SidebarMessage::DragOver(DropTarget {
        target_id: t2,
        position: DropPosition::RootEnd,
    }));
    let _ = app.sidebar(SidebarMessage::Drop);
    assert_eq!(app.tree().get_node(t2).unwrap().parent_id, None);
    assert_eq!(app.tree().root_tabs.last(), Some(&t2));

    // 6. Test cancel drag via CancelDrag message
    let _ = app.sidebar(SidebarMessage::DragStarted(t1));
    assert_eq!(app.dragged_tab(), Some(t1));
    let _ = app.sidebar(SidebarMessage::CancelDrag);
    assert_eq!(app.dragged_tab(), None);

    // 7. Test cancel drag via Esc (CloseOverlay)
    let _ = app.sidebar(SidebarMessage::DragStarted(t1));
    assert_eq!(app.dragged_tab(), Some(t1));
    let _ = app.shell_cmd(ShellCommand::CloseOverlay);
    assert_eq!(app.dragged_tab(), None);

    // 8. Drag parent t1 (which has child t3) into its own child t3 -> promotes t3 to root and nests t1 inside t3
    let _ = app.sidebar(SidebarMessage::DragStarted(t1));
    let _ = app.sidebar(SidebarMessage::DragOver(DropTarget {
        target_id: t3,
        position: DropPosition::Into,
    }));
    assert_eq!(
        app.drop_target().copied(),
        Some(DropTarget {
            target_id: t3,
            position: DropPosition::Into,
        })
    );
    let _ = app.view();
    let _ = app.sidebar(SidebarMessage::Drop);
    assert_eq!(app.tree().get_node(t3).unwrap().parent_id, None);
    assert_eq!(app.tree().get_node(t3).unwrap().children, vec![t1]);
    assert_eq!(app.tree().get_node(t1).unwrap().parent_id, Some(t3));
    assert!(app.tree().get_node(t1).unwrap().children.is_empty());

    // 9. Drag t3 (which now has child t1) into non-child t2 -> takes t1 along with t3
    let _ = app.sidebar(SidebarMessage::DragStarted(t3));
    let _ = app.sidebar(SidebarMessage::DragOver(DropTarget {
        target_id: t2,
        position: DropPosition::Into,
    }));
    let _ = app.sidebar(SidebarMessage::Drop);
    assert_eq!(app.tree().get_node(t3).unwrap().parent_id, Some(t2));
    assert_eq!(app.tree().get_node(t2).unwrap().children, vec![t3]);
    assert_eq!(app.tree().get_node(t3).unwrap().children, vec![t1]);

    // 10. Test 1-click mouse buttons: MoveTabUp, MoveTabDown, IncreaseIndent, DecreaseIndent
    let _ = app.sidebar(SidebarMessage::IncreaseIndent(t2));
    let _ = app.sidebar(SidebarMessage::DecreaseIndent(t2));
    let _ = app.sidebar(SidebarMessage::MoveTabUp(t2));
    let _ = app.sidebar(SidebarMessage::MoveTabDown(t2));

    let _ = app.view();
}

#[test]
fn test_sidebar_tab_right_click_context_menu_workflow() {
    let mut app = create_test_app();
    app.reset_empty_tree();

    let t1 = app.add_tab(
        None,
        "/g/ - Technology",
        TabKind::thread("g", 10, "", "4chan"),
    );
    let t2 = app.add_tab(
        None,
        "/v/ - Video Games",
        TabKind::thread("v", 20, "", "4chan"),
    );

    // Initial state: no context menu open
    assert_eq!(app.focused_chrome().unwrap().context_menu_tab, None);

    // 1. Right-click t1 to open context menu
    let _ = app.sidebar(SidebarMessage::TabContextMenu(t1));
    assert_eq!(app.focused_chrome().unwrap().context_menu_tab, Some(t1));

    // Render view confirms context menu options (Move Up, Move Down, Indent, Outdent, Close Tab) render cleanly
    let _ = app.view();

    // 2. Click Move Down in context menu (t1 swaps with t2)
    let _ = app.sidebar(SidebarMessage::MoveTabDown(t1));
    assert_eq!(
        app.focused_chrome().unwrap().context_menu_tab,
        None,
        "Executing action must close context menu"
    );
    assert_eq!(app.tree().root_tabs, vec![t2, t1]);

    // 3. Right-click t1 and dismiss via Esc
    let _ = app.sidebar(SidebarMessage::TabContextMenu(t1));
    assert_eq!(app.focused_chrome().unwrap().context_menu_tab, Some(t1));
    let _ = app.shell_cmd(ShellCommand::CloseOverlay);
    assert_eq!(
        app.focused_chrome().unwrap().context_menu_tab,
        None,
        "Esc must dismiss context menu"
    );

    // 4. Right-click t1 and indent (t1 now follows t2, so it nests under t2)
    let _ = app.sidebar(SidebarMessage::TabContextMenu(t1));
    let _ = app.sidebar(SidebarMessage::IncreaseIndent(t1));
    assert_eq!(app.focused_chrome().unwrap().context_menu_tab, None);
    assert_eq!(app.tree().get_node(t1).unwrap().parent_id, Some(t2));

    // 5. Right-click t1 and outdent
    let _ = app.sidebar(SidebarMessage::TabContextMenu(t1));
    let _ = app.sidebar(SidebarMessage::DecreaseIndent(t1));
    assert_eq!(app.focused_chrome().unwrap().context_menu_tab, None);
    assert_eq!(app.tree().get_node(t1).unwrap().parent_id, None);

    // 6. Right-click t2 and close tab
    let _ = app.sidebar(SidebarMessage::TabContextMenu(t2));
    let _ = app.sidebar(SidebarMessage::CloseTab(t2));
    assert_eq!(app.focused_chrome().unwrap().context_menu_tab, None);
    assert!(!app.tree().nodes.contains_key(&t2));
}

#[test]
fn test_tab_rename_via_keybind_and_context_menu_workflow() {
    let mut app = create_test_app();
    app.reset_empty_tree();

    let t1 = app.add_tab(
        None,
        "/g/ - Original Title",
        TabKind::thread("g", 10, "", "4chan"),
    );

    // 1. Rename via F2 keybind (ChanCommand::RenameActiveTab)
    let _ = app.shell_cmd(ShellCommand::RenameActiveTab);
    assert_eq!(app.focused_chrome().unwrap().renaming_tab, Some(t1));
    assert_eq!(
        app.focused_chrome().unwrap().renaming_title,
        "/g/ - Original Title"
    );

    // Render view confirms rename text input mounts cleanly
    let _ = app.view();

    // 2. Change input and submit
    let _ = app.sidebar(SidebarMessage::RenameInputChanged(
        "/g/ - Renamed via F2".to_string(),
    ));
    let _ = app.sidebar(SidebarMessage::RenameSubmitted);
    assert_eq!(app.focused_chrome().unwrap().renaming_tab, None);
    assert_eq!(
        app.tree().get_node(t1).unwrap().title,
        "/g/ - Renamed via F2"
    );

    // 3. Rename via right-click context menu
    let _ = app.sidebar(SidebarMessage::TabContextMenu(t1));
    assert_eq!(app.focused_chrome().unwrap().context_menu_tab, Some(t1));

    // Render view confirms "Rename Tab" option is present
    let _ = app.view();

    let _ = app.sidebar(SidebarMessage::StartRename(t1));
    assert_eq!(
        app.focused_chrome().unwrap().context_menu_tab,
        None,
        "Starting rename must close context menu"
    );
    assert_eq!(app.focused_chrome().unwrap().renaming_tab, Some(t1));

    // 4. Cancel rename via Esc (CloseOverlay)
    let _ = app.sidebar(SidebarMessage::RenameInputChanged(
        "/g/ - Should Not Save".to_string(),
    ));
    let _ = app.shell_cmd(ShellCommand::CloseOverlay);
    assert_eq!(app.focused_chrome().unwrap().renaming_tab, None);
    assert_eq!(
        app.tree().get_node(t1).unwrap().title,
        "/g/ - Renamed via F2"
    );

    // 5. Cancel rename via Cancel button (CancelRename)
    let _ = app.sidebar(SidebarMessage::StartRename(t1));
    let _ = app.sidebar(SidebarMessage::CancelRename);
    assert_eq!(app.focused_chrome().unwrap().renaming_tab, None);
}

#[test]
fn test_sidebar_resizable_workflow() {
    let mut app = create_test_app();

    // 1. Initial default width is 250.0
    assert_eq!(app.shell_settings().sidebar_width, 250.0);
    assert!(!app.is_resizing_sidebar());

    // 2. Start resizing
    let _ = app.update(ShellMessage::SidebarResizeStarted);
    assert!(app.is_resizing_sidebar());

    // 3. Drag to resize to 340.0
    let _ = app.update(ShellMessage::SidebarResized(340.0));
    assert_eq!(app.shell_settings().sidebar_width, 340.0);

    // 4. Clamping minimum width (below 140.0 clamps to 140.0)
    let _ = app.update(ShellMessage::SidebarResized(80.0));
    assert_eq!(app.shell_settings().sidebar_width, 140.0);

    // 5. Clamping maximum width (above 700.0 clamps to 700.0)
    let _ = app.update(ShellMessage::SidebarResized(850.0));
    assert_eq!(app.shell_settings().sidebar_width, 700.0);

    // 6. Finish resizing
    let _ = app.update(ShellMessage::SidebarResized(300.0));
    let _ = app.update(ShellMessage::SidebarResizeEnded);
    assert!(!app.is_resizing_sidebar());
    assert_eq!(app.shell_settings().sidebar_width, 300.0);

    // 7. Double-click reset to default width (250.0)
    let _ = app.update(ShellMessage::SidebarWidthReset);
    assert_eq!(app.shell_settings().sidebar_width, 250.0);

    // 8. Render view confirms resizable layout mounts cleanly
    let _ = app.view();
}

#[test]
fn test_tab_tooltip_when_title_cut_off_and_cutoff_calculation() {
    // 1. Short title fits on standard 250px sidebar (no ellipsis, cut_off = false)
    assert!(!is_tab_title_cut_off("/g/ - Tech", 0, false, false, 250.0));
    let (short_display, short_cut) = truncate_tab_title("/g/ - Tech", 0, false, false, 250.0);
    assert_eq!(short_display, "/g/ - Tech");
    assert!(!short_cut);

    // 2. Long title overflows on standard 250px sidebar (has ellipsis, cut_off = true)
    let long_title =
        "/g/ - Technology Discussion and General Hardware Thread For ThinkPad Enthusiasts";
    assert!(is_tab_title_cut_off(long_title, 0, false, false, 250.0));
    let (long_display, long_cut) = truncate_tab_title(long_title, 0, false, false, 250.0);
    assert!(
        long_display.ends_with('…'),
        "Truncated title must end with ellipsis"
    );
    assert!(long_cut);

    // 3. Resizing sidebar to 700px allows long title to fit
    assert!(!is_tab_title_cut_off(
        "/g/ - Tech and Hardware",
        0,
        false,
        false,
        700.0
    ));

    // 4. Narrow sidebar (140px) cuts off even medium titles
    assert!(is_tab_title_cut_off(
        "/g/ - Linux & BSD",
        0,
        false,
        false,
        140.0
    ));

    // 5. Deeply indented tabs overflow with fewer characters
    assert!(is_tab_title_cut_off(
        "/g/ - Desktop Screenshots",
        4,
        true,
        false,
        200.0
    ));

    // 5b. Wide all-caps string properly truncates and avoids overflowing past badges
    let all_caps_title = "/g/ - HAHAHAHAHHAHAHAHAHAHAHhttps://";
    assert!(is_tab_title_cut_off(all_caps_title, 2, true, true, 300.0));
    let (caps_display, caps_cut) = truncate_tab_title(all_caps_title, 2, true, true, 300.0);
    assert!(caps_cut);
    assert!(caps_display.ends_with('…'));
    assert!(caps_display.len() < all_caps_title.len());

    // 6. Test in Iced App view rendering
    let mut app = create_test_app();
    app.reset_empty_tree();

    let _t1 = app.add_tab(
        None,
        long_title,
        TabKind::thread("g", 100, "", "4chan"),
    );
    let _t2 = app.add_tab(
        None,
        "/v/ - Games",
        TabKind::thread("v", 200, "", "4chan"),
    );

    // Render view confirms tabs with cut-off titles mount tooltips cleanly
    let _ = app.view();
}

#[test]
fn test_ctrl_l_keybind_focuses_board_url_input() {
    use iced::keyboard::key::Code;
    use iced::keyboard::{Key, Modifiers};

    // 1. Verify Ctrl+l and Ctrl+L parse to FocusUrlInput
    let ctrl = Modifiers::CTRL;
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("l".into()), &Code::KeyL, &ctrl),
            false
        ),
        Some(ShellCommand::FocusUrlInput)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("L".into()), &Code::KeyL, &ctrl),
            false
        ),
        Some(ShellCommand::FocusUrlInput)
    );

    // 2. Works globally even when an input is focused
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("l".into()), &Code::KeyL, &ctrl),
            true
        ),
        Some(ShellCommand::FocusUrlInput)
    );

    // 3. Dispatching FocusUrlInput unhides sidebar if hidden and sets up focus
    let mut app = create_test_app();
    let _ = app.set_focused_sidebar_visible(false);

    let _ = app.shell_cmd(ShellCommand::FocusUrlInput);
    assert!(
        app.is_sidebar_visible(),
        "FocusUrlInput must ensure sidebar is visible"
    );

    // 4. Render view confirms sidebar mounts with url input
    let _ = app.view();
}

#[test]
fn test_middle_click_on_tab_closes_it() {
    let mut app = create_test_app();
    app.reset_empty_tree();

    let t1 = app.add_tab(
        None,
        "/g/ - Technology",
        TabKind::thread("g", 10, "", "4chan"),
    );
    let t2 = app.add_tab(
        None,
        "/v/ - Video Games",
        TabKind::thread("v", 20, "", "4chan"),
    );
    let t3 = app.add_tab(
        None,
        "/wsg/ - Work Safe GIF",
        TabKind::thread("wsg", 30, "", "4chan"),
    );
    let _ = app.select_tab(t1);

    // Initial state: 3 tabs open, t1 active
    assert_eq!(app.tree().nodes.len(), 3);
    assert_eq!(app.active_tab_id(), Some(t1));

    // Render view confirms sidebar mounts tabs with middle-click close handlers
    let _ = app.view();

    // 1. Middle click inactive tab t2 closes it without changing active tab
    let _ = app.sidebar(SidebarMessage::CloseTab(t2));
    assert!(!app.tree().nodes.contains_key(&t2), "t2 must be removed");
    assert_eq!(app.tree().nodes.len(), 2);
    assert_eq!(app.active_tab_id(), Some(t1), "t1 must remain active");

    // 2. Middle click active tab t1 closes it and automatically switches to remaining tab t3
    let _ = app.sidebar(SidebarMessage::CloseTab(t1));
    assert!(!app.tree().nodes.contains_key(&t1), "t1 must be removed");
    assert_eq!(app.tree().nodes.len(), 1);
    assert_eq!(
        app.active_tab_id(),
        Some(t3),
        "Active tab must switch to remaining tab t3"
    );

    // 3. Middle click last tab t3 in sole browser window closes t3 and opens a fallback Blank tab
    let _ = app.sidebar(SidebarMessage::CloseTab(t3));
    assert!(!app.tree().nodes.contains_key(&t3), "t3 must be removed");
    assert_eq!(app.tree().nodes.len(), 1);
    assert_eq!(app.active_chan_kind(), Some(TabKind::Blank));

    // 4. Closing child tabs transitions to: next sibling -> previous sibling -> parent
    // (even when another root tab follows the parent in flatten_visible)
    app.reset_empty_tree();

    let parent = app.add_tab(None, "/g/ - Parent Board", TabKind::board("g", "4chan"));
    let c1 = app.add_tab(
        Some(parent),
        "/g/ - Child 1",
        TabKind::thread("g", 101, "", "4chan"),
    );
    let c2 = app.add_tab(
        Some(parent),
        "/g/ - Child 2",
        TabKind::thread("g", 102, "", "4chan"),
    );
    let c3 = app.add_tab(
        Some(parent),
        "/g/ - Child 3",
        TabKind::thread("g", 103, "", "4chan"),
    );
    let _later_root = app.add_tab(None, "/v/ - Later Root", TabKind::board("v", "4chan"));

    // Select c1 (first child) and close via CloseActiveTab -> goes to next sibling c2
    let _ = app.select_tab(c1);
    let _ = app.shell_cmd(ShellCommand::CloseActiveTab);
    assert_eq!(
        app.active_tab_id(),
        Some(c2),
        "Closing tab with a next sibling must select the next sibling"
    );

    // Select c3 (last child) and close via CloseActiveTab -> goes to previous sibling c2 (NOT later_root)
    let _ = app.select_tab(c3);
    let _ = app.shell_cmd(ShellCommand::CloseActiveTab);
    assert_eq!(
        app.active_tab_id(),
        Some(c2),
        "Closing last sibling must select the previous sibling, not a later root tab"
    );

    // Close sole remaining child c2 via SidebarMessage::CloseTab -> goes to parent (NOT later_root)
    let _ = app.sidebar(SidebarMessage::CloseTab(c2));
    assert_eq!(
        app.active_tab_id(),
        Some(parent),
        "Closing tab with no siblings must select its parent"
    );

    let _ = app.view();
}

#[test]
fn test_unread_count_decreases_as_user_scrolls_to_new_posts() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #999",
        TabKind::thread("g", 999, "", "4chan"),
    );

    // Initial 10 posts
    let mut posts = Vec::new();
    for i in 1..=10 {
        posts.push(scry_plugin_chan::model::api::post::Post {
            no: i,
            name: "Anon".to_string(),
            ..Default::default()
        });
    }
    let _ = app.send_thread_auto_updated(
        t1,
        "g",
        999,
        Ok(scry_plugin_chan::model::api::Thread::new(posts)),
    );

    // 4 new posts arrive (total 14 posts, unread_count = 4)
    let mut updated_posts = Vec::new();
    for i in 1..=14 {
        updated_posts.push(scry_plugin_chan::model::api::post::Post {
            no: i,
            name: "Anon".to_string(),
            ..Default::default()
        });
    }
    {
        let state = app.tab_mut(t1);
        state.focus_item(0);
        state.set_scroll_y(0.0);
        let vw = state.viewport_width();
        state.set_viewport_size(vw, 500.0);
        state.set_content_height(2000.0);
    }

    let _ = app.send_thread_auto_updated(
        t1,
        "g",
        999,
        Ok(scry_plugin_chan::model::api::Thread::new(updated_posts)),
    );

    assert_eq!(app.tab(t1).unread_count(), 4);
    assert_eq!(app.tree().get_node(t1).unwrap().badge.primary_count, 4);

    // Scrolling down using NavigateNext ('j'):
    // Indices 0..9 are old posts. Index 10 is first new post.
    app.tab_mut(t1).focus_item(9);
    let _ = app.cmd(ChanCommand::NavigateNext);
    // Focused index 10 (post 11) -> 3 remaining unread
    assert_eq!(app.tab(t1).focused_idx(), 10);
    assert_eq!(app.tab(t1).unread_count(), 3);
    assert_eq!(app.tree().get_node(t1).unwrap().badge.primary_count, 3);

    // NavigateNext to index 11 (post 12) -> 2 remaining unread
    let _ = app.cmd(ChanCommand::NavigateNext);
    assert_eq!(app.tab(t1).focused_idx(), 11);
    assert_eq!(app.tab(t1).unread_count(), 2);

    // Scrolling back up must NOT increase unread count
    app.tab_mut(t1).focus_item(2);
    app.recompute_thread_unread_count(t1);
    assert_eq!(app.tab(t1).unread_count(), 2);

    // Scrolling to the bottom clears all unread
    let _ = app.cmd(ChanCommand::NavigateBottom);
    assert_eq!(app.tab(t1).unread_count(), 0);
    assert_eq!(app.tree().get_node(t1).unwrap().badge.primary_count, 0);
}

#[test]
fn test_switching_to_tab_with_unread_posts_preserves_badge() {
    let mut app = create_test_app();

    // 1. Thread Tab 1 with 20 posts
    let t1 = app.add_tab(
        None,
        "/g/ - #100",
        TabKind::thread("g", 100, "", "4chan"),
    );

    let initial_posts: Vec<_> = (1..=20)
        .map(|i| scry_plugin_chan::model::api::post::Post {
            no: i,
            name: "Anon".to_string(),
            ..Default::default()
        })
        .collect();
    let _ = app.send_thread_auto_updated(
        t1,
        "g",
        100,
        Ok(scry_plugin_chan::model::api::Thread::new(initial_posts)),
    );

    // User is positioned at post 4 (scroll_y = 200.0)
    {
        let state = app.tab_mut(t1);
        state.focus_item(4);
        state.set_scroll_y(200.0);
        let vw = state.viewport_width();
        state.set_viewport_size(vw, 700.0);
        state.set_content_height(4000.0);
    }

    // 2. Switch to Tab 2
    let t2 = app.add_tab(None, "/v/ - Board", TabKind::board("v", "4chan"));
    let _ = app.select_tab(t2);
    assert_eq!(app.active_tab_id(), Some(t2));

    // 3. Tab 1 auto-updates in the background with 5 new posts (posts 21..=25, total 25)
    let updated_posts: Vec<_> = (1..=25)
        .map(|i| scry_plugin_chan::model::api::post::Post {
            no: i,
            name: "Anon".to_string(),
            ..Default::default()
        })
        .collect();
    let _ = app.send_thread_auto_updated(
        t1,
        "g",
        100,
        Ok(scry_plugin_chan::model::api::Thread::new(updated_posts)),
    );

    // Verify unread count is 5 on both node and state
    assert_eq!(app.tree().get_node(t1).unwrap().badge.primary_count, 5);
    assert_eq!(app.tab(t1).unread_count(), 5);

    // 4. Switch back to Tab 1: badge MUST NOT be cleared!
    let _ = app.select_tab(t1);
    assert_eq!(app.active_tab_id(), Some(t1));
    assert_eq!(
        app.tree().get_node(t1).unwrap().badge.primary_count,
        5,
        "Unread badge must be preserved on tab switch"
    );
    assert_eq!(app.tab(t1).unread_count(), 5);

    // 5. Scrollable reports initial viewport at restored position (scroll_y = 200.0, viewport_height = 700.0, content_height = 5000.0)
    {
        let state = app.tab_mut(t1);
        state.set_scroll_y(200.0);
        let vw = state.viewport_width();
        state.set_viewport_size(vw, 700.0);
        state.set_content_height(5000.0);
    }
    app.recompute_thread_unread_count(t1);

    // Badge MUST STILL be 5 because user is at y = 200.0 and hasn't scrolled to new posts!
    assert_eq!(app.tree().get_node(t1).unwrap().badge.primary_count, 5);
    assert_eq!(app.tab(t1).unread_count(), 5);

    // 6. User scrolls down towards the bottom (y = 4280.0 where bottom is 5000 - 700 = 4300)
    app.tab_mut(t1).set_scroll_y(4280.0);
    app.recompute_thread_unread_count(t1);

    // Now that the user actually scrolled to the bottom of the new posts, unread_count clears!
    assert_eq!(app.tree().get_node(t1).unwrap().badge.primary_count, 0);
    assert_eq!(app.tab(t1).unread_count(), 0);
}

#[test]
fn test_first_tab_switch_after_launch_preserves_unread_count() {
    let sandbox = scry_plugin_chan::model::settings::TestSandbox::new("first_tab_switch_unread");

    // 1. Construct a restored session TabTree where Tab 2 has 5 unread posts
    let mut tree = TabTree::<PluginRoute>::new();
    let t1 = tree.add_tab(
        None,
        "/v/ - Board".to_string(),
        chan_tab_kind_to_shell(TabKind::board("v", "4chan")),
    );
    let t2 = tree.add_tab(
        None,
        "/g/ - #12345".to_string(),
        chan_tab_kind_to_shell(TabKind::thread("g", 12345, "", "4chan")),
    );
    tree.nodes.get_mut(&t2).unwrap().badge.primary_count = 5;
    tree.select_tab(t1);

    // 2. Launch application with restored session tree
    let mut app = create_test_app_with_shell_tree(sandbox.path().to_path_buf(), tree);
    assert_eq!(app.tree().get_node(t2).unwrap().badge.primary_count, 5);

    let flat = app.tree().flatten_visible();
    let flat_t2 = flat.iter().find(|item| item.id == t2).unwrap();
    assert_eq!(
        flat_t2.total_primary_count, 5,
        "Sidebar must show 5 unread posts on launch"
    );

    // 3. Switch to Tab 2 for the first time
    let _ = app.select_tab(t2);
    assert_eq!(app.active_tab_id(), Some(t2));
    assert_eq!(
        app.tree().get_node(t2).unwrap().badge.primary_count,
        5,
        "Tab selection must preserve unread count"
    );

    // 4. Thread finishes loading from network / archive
    let posts: Vec<_> = (1..=20)
        .map(|i| scry_plugin_chan::model::api::post::Post {
            no: i,
            resto: if i == 1 { 0 } else { 1 },
            name: "Anon".to_string(),
            ..Default::default()
        })
        .collect();
    let _ = app.send_thread_loaded(t2, Ok(scry_plugin_chan::model::api::Thread::new(posts)));

    // Unread count MUST STILL BE 5 (user has not scrolled down yet!)
    assert_eq!(app.tab(t2).unread_count(), 5);
    assert_eq!(app.tree().get_node(t2).unwrap().badge.primary_count, 5);

    // 5. Initial scroller mount report (at scroll_y = 0.0, top of thread)
    {
        let state = app.tab_mut(t2);
        state.set_scroll_y(0.0);
        let vw = state.viewport_width();
        state.set_viewport_size(vw, 700.0);
        state.set_content_height(4000.0);
    }
    app.recompute_thread_unread_count(t2);

    // Must still be 5!
    assert_eq!(app.tab(t2).unread_count(), 5);
    assert_eq!(app.tree().get_node(t2).unwrap().badge.primary_count, 5);

    // 6. User scrolls down to the bottom
    app.tab_mut(t2).set_scroll_y(3300.0); // 3300 + 700 == 4000 (at bottom)
    app.recompute_thread_unread_count(t2);

    // Now unread count clears
    assert_eq!(app.tab(t2).unread_count(), 0);
    assert_eq!(app.tree().get_node(t2).unwrap().badge.primary_count, 0);
}

#[test]
fn test_tree_navigation_commands_and_looping() {
    let mut app = create_test_app();
    app.reset_empty_tree();

    // Setup hierarchy:
    // r1, r2 at root
    // Under r1: t1, t2
    let r1 = app.add_container(None, "Container 1");
    let r2 = app.add_container(None, "Container 2");

    let t1 = app.add_tab(
        Some(r1),
        "/g/ - #100",
        TabKind::thread("g", 100, "", "4chan"),
    );
    let t2 = app.add_tab(
        Some(r1),
        "/g/ - #200",
        TabKind::thread("g", 200, "", "4chan"),
    );

    // 1. Start on r1
    let _ = app.select_tab(r1);
    assert_eq!(app.active_tab_id(), Some(r1));

    // Next sibling command loops r1 -> r2 -> r1
    let _ = app.shell_cmd(ShellCommand::SwitchNextSiblingTab);
    assert_eq!(app.active_tab_id(), Some(r2));

    let _ = app.shell_cmd(ShellCommand::SwitchNextSiblingTab);
    assert_eq!(app.active_tab_id(), Some(r1));

    // Prev sibling command loops r1 -> r2 -> r1
    let _ = app.shell_cmd(ShellCommand::SwitchPrevSiblingTab);
    assert_eq!(app.active_tab_id(), Some(r2));

    let _ = app.shell_cmd(ShellCommand::SwitchPrevSiblingTab);
    assert_eq!(app.active_tab_id(), Some(r1));

    // 2. Switch to child tab (r1 -> t1)
    let _ = app.shell_cmd(ShellCommand::SwitchChildTab);
    assert_eq!(app.active_tab_id(), Some(t1));

    // 3. Next sibling loops t1 -> t2 -> t1
    let _ = app.shell_cmd(ShellCommand::SwitchNextSiblingTab);
    assert_eq!(app.active_tab_id(), Some(t2));

    let _ = app.shell_cmd(ShellCommand::SwitchNextSiblingTab);
    assert_eq!(app.active_tab_id(), Some(t1));

    // Prev sibling loops t1 -> t2 -> t1
    let _ = app.shell_cmd(ShellCommand::SwitchPrevSiblingTab);
    assert_eq!(app.active_tab_id(), Some(t2));

    // 4. Switch to parent tab (t2 -> r1)
    let _ = app.shell_cmd(ShellCommand::SwitchParentTab);
    assert_eq!(app.active_tab_id(), Some(r1));
}

#[test]
fn test_native_text_ellipsis_for_tab_titles_and_catalog_content() {
    use iced::advanced::widget::text::Ellipsis;

    // 1. Verify Ellipsis enum from iced::advanced::widget::text
    assert_eq!(Ellipsis::End, iced::advanced::widget::text::Ellipsis::End);

    let mut app = create_test_app();
    app.reset_empty_tree();

    // 2. Add very long tab title to verify sidebar view rendering with Ellipsis::End
    let long_title =
        "Technology & Computer Programming Mega-Thread For Advanced Rust Development and Systems Engineering";
    let _t1 = app.add_tab(
        None,
        long_title,
        TabKind::thread("g", 12345, "Long Title", "4chan"),
    );

    // Render app view with sidebar containing overflowing tab title
    let _view = app.view();
    drop(_view);

    // 3. Load catalog with a thread containing a very long comment and subject to verify catalog card ellipsis
    let raw = std::fs::read_to_string("tests/fixtures/catalog.json").unwrap();
    let mut catalog = scry_plugin_chan::model::api::parse_catalog(&raw).unwrap();

    // Inject a thread with extreme length comment and subject
    if let Some(page) = catalog.first_mut() {
        if let Some(th) = page.threads.first_mut() {
            th.sub = Some("A".repeat(200));
            th.com = Some(
                "This is a very long catalog post content that exceeds multiple lines and must be properly truncated using iced's native text Ellipsis::End strategy rather than naive character slicing. "
                    .repeat(10),
            );
        }
        if let Some(th2) = page.threads.get_mut(1) {
            th2.com = Some(
                "oh\nnononononoHAHAHAHAHAHAHAHAHAHAHAHAHAAHAHAHAHHAHAHAHA!!!!!!!!!!!!!!!!"
                    .to_string(),
            );
        }
    }

    let cat_id = app.add_tab(
        None,
        "/g/ - Catalog",
        TabKind::View(ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        }),
    );

    let _ = app.send_catalog_loaded(cat_id, Ok(catalog));

    // Render catalog view with overflowing post content
    let _view = app.view();
}

#[test]
fn test_dynamic_window_title_and_sidebar_archive_settings_controls() {
    let mut app = create_test_app();

    // 1. Initial title matches active tab title: "scry-chan - /g/ - Technology"
    assert_eq!(app.title(), "scry-chan - /g/ - Technology");

    // 2. Add and switch to another tab
    let t2 = app.add_tab(None, "/v/ - Video Games", TabKind::board("v", "4chan"));
    assert_eq!(app.title(), "scry-chan - /v/ - Video Games");

    // 3. Rename tab
    let _ = app.modify_focused_tab(scry_core::TabModifyOp::Rename {
        tab_id: t2,
        title: "Custom Tab Name".to_string(),
    });
    assert_eq!(app.title(), "scry-chan - Custom Tab Name");

    // 4. Sidebar OpenArchives button opens unified scry://archive/chan tab and updates window title
    let _ = app.sidebar(SidebarMessage::HeaderAction(
        RouterHeaderAction::PluginAction {
            plugin_id: CHAN_PLUGIN_ID.to_string(),
            action_id: "open_archives".to_string(),
        },
    ));
    assert!(
        app.focused_tree()
            .and_then(|t| t.active_tab_id.and_then(|id| t.nodes.get(&id)))
            .is_some_and(|n| matches!(&n.kind, scry_core::ShellTabKind::View(r) if r.is_archive())),
        "Sidebar Archives button must open unified scry://archive tab"
    );
    assert_eq!(app.title(), "scry-chan - Archives");

    // 5. Sidebar OpenSettings button opens standalone SettingsWindow
    assert!(!app.is_settings_window_open());
    let _ = app.open_settings_from_sidebar();
    assert!(app.is_settings_window_open());

    // 6. View rendering succeeds without top navbar
    let _view = app.view();
}

#[test]
fn test_open_child_thread_replaces_newlines_with_space() {
    use scry_plugin_chan::gui::components::board_view::BoardMessage;

    let mut app = create_test_app();

    // 1. OpenThread message with multiline title
    let _ = app.send(Message::Board(BoardMessage::OpenThread {
        board_code: "g".to_string(),
        thread_no: 55555,
        title: "/g/ - Multi\nLine\r\nThread\nSubject".to_string(),
    }));
    let active = app.tree().get_active_tab().unwrap();
    let active_id = active.id;
    assert_eq!(active.title, "/g/ - Multi Line Thread Subject");
    assert_eq!(app.title(), "scry-chan - /g/ - Multi Line Thread Subject");

    // 2. TabTree rename_tab with multiline title
    let _ = app.modify_focused_tab(scry_core::TabModifyOp::Rename {
        tab_id: active_id,
        title: "Renamed\nTab\r\nTitle".to_string(),
    });
    assert_eq!(
        app.tree().get_node(active_id).unwrap().title,
        "Renamed Tab Title"
    );
}

#[test]
fn test_multi_window_new_window_tear_off_cross_window_drag_and_closed_history() {
    use iced::keyboard::key::Code;
    use iced::keyboard::{Key, Modifiers};

    // 1. Verify default keybinds:
    // - Ctrl+n -> NewWindow
    // - Ctrl+Shift+t -> ReopenClosedTab
    // - Ctrl+Shift+n -> ReopenClosedWindow
    // - Ctrl+Shift+w / Alt+w -> MoveTabToNewWindow
    // - Alt+t / Ctrl+Shift+g -> NewContainer
    let ctrl = Modifiers::CTRL;
    let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;
    let alt = Modifiers::ALT;

    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("n".into()), &Code::KeyN, &ctrl),
            false
        ),
        Some(ShellCommand::NewWindow)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("T".into()), &Code::KeyT, &ctrl_shift),
            false
        ),
        Some(ShellCommand::ReopenClosedTab)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("N".into()), &Code::KeyN, &ctrl_shift),
            false
        ),
        Some(ShellCommand::ReopenClosedWindow)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("W".into()), &Code::KeyW, &ctrl_shift),
            false
        ),
        Some(ShellCommand::MoveTabToNewWindow)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("w".into()), &Code::KeyW, &alt),
            false
        ),
        Some(ShellCommand::MoveTabToNewWindow)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("t".into()), &Code::KeyT, &alt),
            false
        ),
        Some(ShellCommand::NewContainer)
    );

    // 2. Submitting a URL on a childless Blank ("New Tab") replaces it in-place
    let mut app = create_test_app();
    let _ = app.ensure_main_window_opened();
    let initial_tab_count = app.tree().nodes.len();
    let _ = app.shell_cmd(ShellCommand::NewTab);
    let blank_id = app.active_tab_id().unwrap();
    assert_eq!(app.tree().nodes.len(), initial_tab_count + 1);
    assert_eq!(app.chan_kind_of(blank_id), Some(TabKind::Blank));

    let _ = app.sidebar(SidebarMessage::UrlInputChanged("v".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    assert_eq!(
        app.active_tab_id(),
        Some(blank_id),
        "Blank tab must be replaced in-place when URL is submitted"
    );
    assert_eq!(
        app.tree().nodes.len(),
        initial_tab_count + 1,
        "No leftover empty Blank parent tab should remain"
    );
    assert!(matches!(
        app.chan_kind_of(blank_id),
        Some(TabKind::View(ChanRoute::Board { ref board_code, .. })) if board_code == "v"
    ));

    // 3. Spawn a new window via Ctrl+n (ChanCommand::NewWindow)
    let win1_id = app.primary_window_id().unwrap();
    let _ = app.shell_cmd(ShellCommand::NewWindow);
    assert_eq!(app.window_ids().len(), 2);
    let win2_id = app.focused_window_id().unwrap();
    assert_ne!(win1_id, win2_id);
    assert!(app.window(win1_id).is_some());

    // Render both windows via view_window
    let _v1 = app.view_window(win1_id);
    let _v2 = app.view_window(win2_id);
    drop(_v1);
    drop(_v2);

    // Navigate the new window's Blank tab in-place to /a/100
    let win2_blank = app.active_tab_id().unwrap();
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("/a/100".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    assert_eq!(app.active_tab_id(), Some(win2_blank));
    assert_eq!(app.tree().get_node(win2_blank).unwrap().title, "/a/ - #100");

    // 4. Focus Window 1 and tear off a tab subtree (with child) into Window 3 via MoveTabToNewWindow
    let _ = app.update(ShellMessage::WindowFocused(win1_id));
    assert_eq!(app.focused_window_id(), Some(win1_id));
    let parent_tab = app.add_tab(
        None,
        "/g/ - Parent #500",
        TabKind::thread("g", 500, "Parent", "4chan"),
    );
    let child_tab = app.add_tab(
        Some(parent_tab),
        "/g/ - Child #501",
        TabKind::thread("g", 501, "Child", "4chan"),
    );
    let _ = app.select_tab(parent_tab);
    let _ = app.shell_cmd(ShellCommand::MoveTabToNewWindow);
    assert_eq!(app.window_ids().len(), 3);
    let win3_id = app.focused_window_id().unwrap();
    assert!(app.tree().nodes.contains_key(&parent_tab));
    assert!(app.tree().nodes.contains_key(&child_tab));
    assert_eq!(
        app.tree().get_node(child_tab).unwrap().parent_id,
        Some(parent_tab)
    );
    assert!(
        !app.window(win1_id)
            .unwrap()
            .tab_tree()
            .nodes
            .contains_key(&parent_tab)
    );

    // 5. Cross-window drag-and-drop: drag parent_tab (and child_tab) from Window 3 into Window 2's sidebar
    let _ = app.sidebar(SidebarMessage::DragStarted(parent_tab));
    let _ = app.update(ShellMessage::WindowScoped(
        win2_id,
        Box::new(ShellMessage::Sidebar(SidebarMessage::DragOver(DropTarget {
            target_id: win2_blank,
            position: DropPosition::Into,
        }))),
    ));
    let _ = app.update(ShellMessage::WindowScoped(
        win2_id,
        Box::new(ShellMessage::Sidebar(SidebarMessage::Drop)),
    ));

    // Window 3 became empty after its only subtree was dragged into Window 2, so Window 3 auto-closed!
    assert_eq!(app.window_ids().len(), 2);
    assert!(app.window(win3_id).is_none());
    assert_eq!(app.focused_window_id(), Some(win2_id));
    assert!(app.tree().nodes.contains_key(&parent_tab));
    assert!(app.tree().nodes.contains_key(&child_tab));
    assert_eq!(
        app.tree().get_node(parent_tab).unwrap().parent_id,
        Some(win2_blank)
    );

    // 6. Drag parent_tab outside Window 2's sidebar and release -> tears off into a new window!
    let _ = app.sidebar(SidebarMessage::DragStarted(parent_tab));
    let _ = app.update(ShellMessage::DragCursorMoved {
        window_id: win2_id,
        position: iced::Point::new(600.0, 200.0),
    });
    let _ = app.sidebar(SidebarMessage::Drop);
    assert_eq!(app.window_ids().len(), 3);
    let torn_win_id = app.focused_window_id().unwrap();
    assert!(app.tree().nodes.contains_key(&parent_tab));
    assert!(app.tree().nodes.contains_key(&child_tab));

    // 7. Close parent_tab in torn_win_id (which also auto-closes torn_win_id since it becomes empty),
    // then switch to win1_id and press Ctrl+Shift+t (ReopenClosedTab) -> reopens in currently focused win1_id!
    app.tab_mut(parent_tab).set_scroll_y(420.0);
    let _ = app.shell_cmd(ShellCommand::CloseActiveTab);
    assert_eq!(
        app.window_ids().len(),
        2,
        "Empty secondary window must auto-close when its last tab is closed"
    );
    assert!(app.window(torn_win_id).is_none());

    let _ = app.update(ShellMessage::WindowFocused(win1_id));
    assert_eq!(app.focused_window_id(), Some(win1_id));
    let _ = app.shell_cmd(ShellCommand::ReopenClosedTab);
    assert!(
        app.tree().nodes.contains_key(&parent_tab),
        "Ctrl+Shift+t must restore closed tab subtree into the currently focused window"
    );
    assert!(app.tree().nodes.contains_key(&child_tab));
    assert_eq!(
        app.tab(parent_tab).scroll_y(), 420.0,
        "Reopened tab must preserve its in-memory TabSession state"
    );

    // 8. Close Window 2 via WindowClosed(win2_id) -> records in closed_windows, then reopen with Ctrl+Shift+n (ReopenClosedWindow)
    let _ = app.update(ShellMessage::WindowClosed(win2_id));
    assert_eq!(app.window_ids().len(), 1);
    assert_eq!(app.workspace().closed_windows().len(), 1);

    let _ = app.shell_cmd(ShellCommand::ReopenClosedWindow);
    assert_eq!(app.window_ids().len(), 2);
    assert!(app.workspace().closed_windows().is_empty());
    assert!(app.tree().nodes.contains_key(&win2_blank));

    // 9. Test Sidebar History panel & ClearClosedHistory command
    let _ = app.sidebar(SidebarMessage::ToggleHistory);
    assert!(app.is_history_open());
    let _ = app.view();
    let _ = app.shell_cmd(ShellCommand::ClearClosedHistory);
    assert!(app.workspace().closed_tabs().is_empty());
    assert!(app.workspace().closed_windows().is_empty());

    // 10. Test cross-window drag-and-drop into specific tree positions (Before, After, Into)
    // even when async subscription events (DragCursorLeftWindow / DragCursorMoved from source window)
    // arrive after DragOver in the target window, and when global ButtonReleased triggers Drop.
    let reopened_win2_id = app.focused_window_id().unwrap();
    let w2_second = app.add_tab(
        None,
        "/a/ - Thread #200",
        TabKind::thread("a", 200, "Second", "4chan"),
    );
    let w2_third = app.add_tab(
        None,
        "/a/ - Thread #300",
        TabKind::thread("a", 300, "Third", "4chan"),
    );
    assert_eq!(
        app.tree().root_tabs,
        vec![win2_blank, w2_second, w2_third]
    );

    // Switch back to win1_id and drag `parent_tab` into `reopened_win2_id` BEFORE `w2_second`
    let _ = app.update(ShellMessage::WindowFocused(win1_id));
    assert_eq!(app.focused_window_id(), Some(win1_id));

    let _ = app.sidebar(SidebarMessage::DragStarted(parent_tab));
    let _ = app.update(ShellMessage::WindowScoped(
        reopened_win2_id,
        Box::new(ShellMessage::Sidebar(SidebarMessage::DragOver(DropTarget {
            target_id: w2_second,
            position: DropPosition::Before,
        }))),
    ));
    // Simulate delayed async subscription events from source window (`win1_id`) and target window (`reopened_win2_id`)
    let _ = app.update(ShellMessage::DragCursorLeftWindow(win1_id));
    let _ = app.update(ShellMessage::DragCursorMoved {
        window_id: reopened_win2_id,
        position: iced::Point::new(140.0, 90.0),
    });
    assert_eq!(
        app.drop_target().copied(),
        Some(DropTarget {
            target_id: w2_second,
            position: DropPosition::Before,
        }),
        "Delayed DragCursorLeftWindow from source window or DragCursorMoved inside target sidebar must not wipe out specific DropPosition"
    );
    // Render secondary window view to verify drop indicator rendering in secondary window
    let _ = app.view_window(reopened_win2_id);
    // Global ButtonReleased(Left) triggers unscoped SidebarMessage::Drop
    let _ = app.sidebar(SidebarMessage::Drop);
    assert_eq!(app.focused_window_id(), Some(reopened_win2_id));
    assert_eq!(
        app.tree().root_tabs,
        vec![win2_blank, parent_tab, w2_second, w2_third],
        "Cross-window DropPosition::Before must insert tab right before target sibling, not at end of root_tabs"
    );

    // Now drag `parent_tab` from `reopened_win2_id` back to `win1_id`, and then drag it back AFTER `w2_second`
    let win1_target = app.window(win1_id).unwrap().tab_tree().root_tabs[0];
    let _ = app.sidebar(SidebarMessage::DragStarted(parent_tab));
    let _ = app.update(ShellMessage::WindowScoped(
        win1_id,
        Box::new(ShellMessage::Sidebar(SidebarMessage::DragOver(DropTarget {
            target_id: win1_target,
            position: DropPosition::After,
        }))),
    ));
    let _ = app.sidebar(SidebarMessage::Drop);
    assert_eq!(app.focused_window_id(), Some(win1_id));
    let win1_idx = app
        .tree()
        .root_tabs
        .iter()
        .position(|&id| id == win1_target)
        .unwrap();
    assert_eq!(
        app.tree().root_tabs.get(win1_idx + 1),
        Some(&parent_tab),
        "Cross-window DropPosition::After must insert tab right after target sibling"
    );

    // 11. Test X11 implicit-pointer-grab cross-window drag where CursorMoved is delivered
    // to the source window (`win1_id`) with out-of-window coordinates that map into `reopened_win2_id`.
    let _ = app.update(ShellMessage::WindowPositionUpdated {
        window_id: win1_id,
        position: Some(iced::Point::new(100.0, 100.0)),
    });
    let _ = app.update(ShellMessage::WindowPositionUpdated {
        window_id: reopened_win2_id,
        position: Some(iced::Point::new(900.0, 100.0)),
    });

    let _ = app.sidebar(SidebarMessage::DragStarted(parent_tab));
    let (row1_top, row1_bottom) =
        scry_iced::sidebar::sidebar_tab_row_y_bounds(1, app.settings().tab_font_size);
    let row1_h = row1_bottom - row1_top;
    let y_before = row1_top + row1_h * 0.15;
    let y_into = row1_top + row1_h * 0.50;
    let y_after = row1_top + row1_h * 0.85;
    // Cursor is at x = 920 relative to win1_id (100, 100), which maps to local_pos.x = 120.0 in
    // `reopened_win2_id`'s sidebar, probing the top (`Before`), middle (`Into`), and bottom
    // (`After`) thirds of the 2nd visible tab (`w2_second`).
    let _ = app.update(ShellMessage::DragCursorMoved {
        window_id: win1_id,
        position: iced::Point::new(920.0, y_before),
    });
    assert_eq!(app.drop_target_window(), Some(reopened_win2_id));
    assert_eq!(
        app.drop_target().copied(),
        Some(DropTarget {
            target_id: w2_second,
            position: DropPosition::Before,
        }),
        "Cross-window pointer-grabbed DragCursorMoved must hit-test DropPosition::Before on target window tab"
    );
    let _ = app.view_window(reopened_win2_id);

    // Move into middle third of `w2_second` -> `DropPosition::Into`
    let _ = app.update(ShellMessage::DragCursorMoved {
        window_id: win1_id,
        position: iced::Point::new(920.0, y_into),
    });
    assert_eq!(
        app.drop_target().copied(),
        Some(DropTarget {
            target_id: w2_second,
            position: DropPosition::Into,
        }),
        "Cross-window pointer-grabbed DragCursorMoved must hit-test DropPosition::Into on target window tab"
    );
    let _ = app.view_window(reopened_win2_id);

    // Move into bottom third of `w2_second` -> `DropPosition::After`
    let _ = app.update(ShellMessage::DragCursorMoved {
        window_id: win1_id,
        position: iced::Point::new(920.0, y_after),
    });
    assert_eq!(
        app.drop_target().copied(),
        Some(DropTarget {
            target_id: w2_second,
            position: DropPosition::After,
        }),
        "Cross-window pointer-grabbed DragCursorMoved must hit-test DropPosition::After on target window tab"
    );
    let _ = app.view_window(reopened_win2_id);

    // Release mouse button -> drops `parent_tab` right after `w2_second` in `reopened_win2_id`
    let _ = app.sidebar(SidebarMessage::Drop);
    assert_eq!(app.focused_window_id(), Some(reopened_win2_id));
    assert_eq!(
        app.tree().root_tabs,
        vec![win2_blank, w2_second, parent_tab, w2_third],
        "Dropping after pointer-grabbed cross-window hover must place tab at exact hit-tested DropPosition::After"
    );

    // 12. Clicking anywhere on a tab (TabPressed followed by minor <5px jitter and Drop)
    // must NOT activate moving mode (`dragged_tab == None`) and must select the tab on release;
    // dragging >=5px while held down activates moving mode (`dragged_tab == Some(...)`).
    let _ = app.sidebar(SidebarMessage::TabPressed(w2_third));
    assert_eq!(
        app.dragged_tab(),
        None,
        "Just pressing on a tab must not immediately activate moving mode"
    );
    let _ = app.update(ShellMessage::DragCursorMoved {
        window_id: reopened_win2_id,
        position: iced::Point::new(80.0, 180.0),
    });
    let _ = app.update(ShellMessage::DragCursorMoved {
        window_id: reopened_win2_id,
        position: iced::Point::new(82.0, 181.0),
    });
    assert_eq!(
        app.dragged_tab(),
        None,
        "Sub-threshold (<5px) mouse movement must not activate moving mode"
    );
    let _ = app.sidebar(SidebarMessage::Drop);
    assert_eq!(app.pending_drag_tab(), None);
    assert_eq!(app.dragged_tab(), None);
    assert_eq!(
        app.active_tab_id(),
        Some(w2_third),
        "Pressing and releasing on a tab without dragging >=5px must select the tab"
    );

    // Dragging >=5px activates moving mode
    let _ = app.sidebar(SidebarMessage::TabPressed(w2_third));
    let _ = app.update(ShellMessage::DragCursorMoved {
        window_id: reopened_win2_id,
        position: iced::Point::new(80.0, 180.0),
    });
    let _ = app.update(ShellMessage::DragCursorMoved {
        window_id: reopened_win2_id,
        position: iced::Point::new(80.0, 188.0),
    });
    assert_eq!(
        app.dragged_tab(),
        Some(w2_third),
        "Dragging >=5px while holding the mouse button on a tab must activate moving mode"
    );
    let _ = app.sidebar(SidebarMessage::CancelDrag);
}

#[test]
fn test_private_tabs_and_private_windows_ephemeral_storage_and_history_cleanup() {
    use iced::keyboard::key::Code;
    use iced::keyboard::{Key, Modifiers};
    use scry_plugin_chan::model::repository::ChanRepository;

    // 1. Verify default keybinds:
    // - Ctrl+Alt+t -> NewPrivateTab
    // - Ctrl+Alt+n -> NewPrivateWindow
    let ctrl_alt = Modifiers::CTRL | Modifiers::ALT;
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("t".into()), &Code::KeyT, &ctrl_alt),
            false
        ),
        Some(ShellCommand::NewPrivateTab)
    );
    assert_eq!(
        common::parse_shell_key_command(
            &key_press_input_from_iced(&Key::Character("n".into()), &Code::KeyN, &ctrl_alt),
            false
        ),
        Some(ShellCommand::NewPrivateWindow)
    );

    let mut app = create_test_app();
    let _ = app.ensure_main_window_opened();
    let reg_win_id = app.primary_window_id().unwrap();

    // 2. Open a Private Tab in a regular window via Ctrl+Alt+t (ShellCommand::NewPrivateTab)
    let _ = app.shell_cmd(ShellCommand::NewPrivateTab);
    let priv_tab_id = app.active_tab_id().unwrap();
    assert!(app.is_tab_private(priv_tab_id));
    assert!(app.is_active_context_private());
    {
        let topo = app.chan_topology();
        let (chan, tabs) = app.chan_with_tabs();
        assert!(
            chan.scoped_repo_for_tab(tabs, topo, priv_tab_id)
                .is_private(),
            "Private tabs must resolve ScopedChanRepo::is_private() == true (never ArchiveStore)"
        );
    }

    // Navigate the private tab to /g/110203754
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("/g/110203754".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    assert_eq!(app.active_tab_id(), Some(priv_tab_id));
    assert!(app.tree().get_node(priv_tab_id).unwrap().is_private);
    assert_eq!(app.title(), "scry-chan - [Private] /g/ - #110203754");

    // Render view with private tab (including context menu)
    let _ = app.sidebar(SidebarMessage::TabContextMenu(priv_tab_id));
    let _ = app.view();
    let _ = app.sidebar(SidebarMessage::CloseContextMenu);

    // 3. Verify private media writes only to shared in-memory `MediaCache` / `ChanRepository` buffer and never to disk
    let fake_jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F'];
    let priv_thumb_key =
        ChanRepository::private_thread_thumbnail_filename_key("g", 110203754, "99999s.jpg");
    app.chan()
        .repo
        .scoped(true)
        .store_private_media(priv_thumb_key.clone(), fake_jpeg.to_vec());
    assert!(app.chan().repo.has_valid_private_media(&priv_thumb_key));
    assert!(app.shell.media_cache().has_private_bytes(&priv_thumb_key));
    assert!(
        priv_thumb_key.is_ephemeral() && !priv_thumb_key.exists_on_disk(),
        "Private media must be ephemeral and never exist on disk"
    );

    // 4. Close the private tab -> goes to `private_closed_tabs`, NOT `closed_tabs`
    let _ = app.shell_cmd(ShellCommand::CloseActiveTab);
    assert!(app.workspace().closed_tabs().is_empty());
    assert_eq!(app.workspace().private_closed_tabs().len(), 1);

    // 5. Open a Private Window via Ctrl+Alt+n (ChanCommand::NewPrivateWindow)
    let _ = app.shell_cmd(ShellCommand::NewPrivateWindow);
    let priv_win1_id = app.focused_window_id().unwrap();
    assert_ne!(reg_win_id, priv_win1_id);
    assert!(app.tree().is_private_window);
    assert!(app.title().starts_with("scry-chan [Private]"));
    let _ = app.view();

    // Reopen the closed private tab inside the Private Window via Ctrl+Shift+t
    let _ = app.shell_cmd(ShellCommand::ReopenClosedTab);
    assert!(app.workspace().private_closed_tabs().is_empty());
    assert!(app.tree().nodes.contains_key(&priv_tab_id));

    // Open a second Private Window
    let _ = app.shell_cmd(ShellCommand::NewPrivateWindow);
    let priv_win2_id = app.focused_window_id().unwrap();
    assert_ne!(priv_win1_id, priv_win2_id);
    let w2_tab = app.active_tab_id().unwrap();
    let _ = app.modify_focused_tab(scry_core::TabModifyOp::UpdateRouteInPlace {
        tab_id: w2_tab,
        title: Some("/a/ - Anime".to_string()),
        kind: chan_tab_kind_to_shell(TabKind::board("a", "4chan")),
        record_history: true,
    });

    // Close priv_win2_id while priv_win1_id is still open -> recorded in `private_closed_windows`!
    let _ = app.update(ShellMessage::WindowClosed(priv_win2_id));
    assert!(app.has_any_open_private_window());
    assert_eq!(app.workspace().private_closed_windows().len(), 1);
    assert!(app.workspace().closed_windows().is_empty());

    // Close a private tab inside priv_win1_id so `private_closed_tabs` is also non-empty
    let extra_priv = app.add_private_tab(None, "/v/ - Video Games", TabKind::board("v", "4chan"));
    assert_eq!(app.active_tab_id(), Some(extra_priv));
    let _ = app.shell_cmd(ShellCommand::CloseActiveTab);
    assert_eq!(app.workspace().private_closed_tabs().len(), 1);

    // 6. Now close the LAST open Private Window (`priv_win1_id`) ->
    // ALL private closed tabs, private closed windows, and in-memory private media are cleared!
    let _ = app.update(ShellMessage::WindowClosed(priv_win1_id));
    assert!(!app.has_any_open_private_window());
    assert!(
        app.workspace().private_closed_tabs().is_empty(),
        "Closing the last private window must clear private_closed_tabs"
    );
    assert!(
        app.workspace().private_closed_windows().is_empty(),
        "Closing the last private window must clear private_closed_windows"
    );
    assert!(
        !app.chan().repo.has_valid_private_media(&priv_thumb_key)
            && !app.shell.media_cache().has_private_bytes(&priv_thumb_key),
        "Closing the last private window must purge in-memory private media cache"
    );

    // 7. Test launching directly in Private Window mode (`BrowserShell::new_private`)
    let priv_sandbox = scry_plugin_chan::model::settings::TestSandbox::new("priv_launch");
    let priv_profile = ShellProfile::sandboxed("scry-chan", "scry-chan", true, priv_sandbox.path());
    let mut priv_router = ViewRouter::new();
    priv_router.register_plugin(ChanPlugin::new_plugin());
    let (priv_app, _) = BrowserShell::new_private(priv_profile, priv_router);
    assert!(priv_app.focused_tree().unwrap().is_private_window);
    assert!(priv_app.title().starts_with("scry-chan [Private]"));
    assert!(
        priv_app
            .focused_tree()
            .unwrap()
            .nodes
            .values()
            .all(|n| n.is_private)
    );
}

#[test]
fn test_per_tab_route_history_back_and_forward_via_sidebar_and_commands() {
    use scry_plugin_chan::gui::components::board_view::BoardMessage;

    let mut app = create_test_app();
    app.reset_empty_tree();

    // 1. Start with a Blank tab (simulating Ctrl+T)
    let tab_id = app.add_tab(None, "New Tab", TabKind::Blank);
    assert!(!app.tree().get_node(tab_id).unwrap().route_history.can_go_back());
    assert!(
        !app.tree()
            .get_node(tab_id)
            .unwrap()
            .route_history
            .can_go_forward()
    );

    // 2. Submit URL "g" -> replaces Blank in-place with /g/ Board (Page 1), pushing Blank onto back_stack
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("g".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    assert_eq!(app.active_tab_id(), Some(tab_id));
    assert!(matches!(
        app.chan_kind_of(tab_id),
        Some(TabKind::View(ChanRoute::Board { ref board_code, page: 1, .. })) if board_code == "g"
    ));
    assert!(app.tree().get_node(tab_id).unwrap().route_history.can_go_back());
    assert!(
        !app.tree()
            .get_node(tab_id)
            .unwrap()
            .route_history
            .can_go_forward()
    );

    // 3. Advance to Page 2 -> pushes Page 1 onto back_stack
    let _ = app.send(Message::Board(BoardMessage::NextPage));
    assert!(matches!(
        app.chan_kind_of(tab_id),
        Some(TabKind::View(ChanRoute::Board { ref board_code, page: 2, .. })) if board_code == "g"
    ));

    // 4. Toggle Catalog -> replaces in-place with /g/ Catalog, pushing Page 2 onto back_stack
    let _ = app.cmd(ChanCommand::ToggleCatalog);
    assert!(matches!(
        app.chan_kind_of(tab_id),
        Some(TabKind::View(ChanRoute::Catalog { ref board_code, .. })) if board_code == "g"
    ));

    // Render view with active back button enabled and forward button disabled
    let _ = app.view();

    // 5. Sidebar NavigateBack -> steps back to /g/ Board Page 2
    let _ = app.sidebar(SidebarMessage::NavigateBack);
    assert!(matches!(
        app.chan_kind_of(tab_id),
        Some(TabKind::View(ChanRoute::Board { ref board_code, page: 2, .. })) if board_code == "g"
    ));
    assert!(app.tree().get_node(tab_id).unwrap().route_history.can_go_back());
    assert!(
        app.tree()
            .get_node(tab_id)
            .unwrap()
            .route_history
            .can_go_forward()
    );

    // 6. ChanCommand::NavigateBack (Alt+[) -> steps back to /g/ Board Page 1
    let _ = app.shell_cmd(ShellCommand::NavigateBack);
    assert!(matches!(
        app.chan_kind_of(tab_id),
        Some(TabKind::View(ChanRoute::Board { ref board_code, page: 1, .. })) if board_code == "g"
    ));

    // 7. ShellCommand::NavigateBack -> steps all the way back to Blank
    let _ = app.shell_cmd(ShellCommand::NavigateBack);
    assert_eq!(app.chan_kind_of(tab_id), Some(TabKind::Blank));
    assert!(!app.tree().get_node(tab_id).unwrap().route_history.can_go_back());
    assert!(
        app.tree()
            .get_node(tab_id)
            .unwrap()
            .route_history
            .can_go_forward()
    );

    // Render Blank view and sidebar with forward enabled
    let _ = app.view();

    // 8. Sidebar NavigateForward + ChanCommand::NavigateForward (Alt+]) -> steps forward to Page 1 then Page 2
    let _ = app.sidebar(SidebarMessage::NavigateForward);
    assert!(matches!(
        app.chan_kind_of(tab_id),
        Some(TabKind::View(ChanRoute::Board { ref board_code, page: 1, .. })) if board_code == "g"
    ));
    let _ = app.shell_cmd(ShellCommand::NavigateForward);
    assert!(matches!(
        app.chan_kind_of(tab_id),
        Some(TabKind::View(ChanRoute::Board { ref board_code, page: 2, .. })) if board_code == "g"
    ));
    assert!(app.tree().get_node(tab_id).unwrap().route_history.can_go_back());
    assert!(
        app.tree()
            .get_node(tab_id)
            .unwrap()
            .route_history
            .can_go_forward()
    );
}

#[test]
fn test_url_visited_thread_uses_same_auto_default_title_as_catalog_and_board_index_and_preserves_custom_rename() {
    use scry_plugin_chan::model::api::catalog::CatalogThread;
    use scry_plugin_chan::model::api::{Post, Thread};

    let mut app = create_test_app();

    // Case 1: Thread with OP subject -> URL visit matches Board Index & Catalog title ("/g/ - Daily Rust Thread")
    let op_with_sub = Post {
        no: 610_000,
        resto: 0,
        time: 1_715_000_000,
        name: "Anonymous".to_string(),
        sub: Some("Daily Rust Thread".to_string()),
        com: Some("Discuss Rust crates and compilers.".to_string()),
        ..Default::default()
    };
    let cat_with_sub = CatalogThread {
        no: 610_000,
        time: 1_715_000_000,
        sub: op_with_sub.sub.clone(),
        com: op_with_sub.com.clone(),
        ..Default::default()
    };
    let board_expected_sub = format!("/g/ - {}", op_with_sub.tab_title());
    let catalog_expected_sub = format!("/g/ - {}", cat_with_sub.display_title());
    assert_eq!(board_expected_sub, "/g/ - Daily Rust Thread");
    assert_eq!(catalog_expected_sub, board_expected_sub);

    let _ = app.sidebar(SidebarMessage::UrlInputChanged(
        "https://boards.4chan.org/g/thread/610000".to_string(),
    ));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    let url_tab_sub = app.active_tab_id().unwrap();
    assert_eq!(app.tree().get_node(url_tab_sub).unwrap().title, "/g/ - #610000");

    let _ = app.send_thread_loaded(url_tab_sub, Ok(Thread::new(vec![op_with_sub.clone()])));
    assert_eq!(
        app.tree().get_node(url_tab_sub).unwrap().title,
        board_expected_sub,
        "URL-visited thread with subject must auto-update to match Catalog and Board Index title"
    );

    // Case 2: Thread with NO OP subject and long OP body (> 36 chars) -> preserves full untruncated body matching Board Index & Catalog (UI overflow ellipsis handles clipping)
    let op_body_only = Post {
        no: 610_001,
        resto: 0,
        time: 1_715_000_100,
        name: "Anonymous".to_string(),
        sub: None,
        com: Some(
            "Just bought a ThinkPad T480 and installed Debian 12 with XFCE, what are essential packages?"
                .to_string(),
        ),
        ..Default::default()
    };
    let cat_body_only = CatalogThread {
        no: 610_001,
        time: 1_715_000_100,
        sub: None,
        com: op_body_only.com.clone(),
        ..Default::default()
    };
    let board_expected_body = format!("/g/ - {}", op_body_only.tab_title());
    let catalog_expected_body = format!("/g/ - {}", cat_body_only.display_title());
    assert_eq!(
        board_expected_body,
        "/g/ - Just bought a ThinkPad T480 and installed Debian 12 with XFCE, what are essential packages?"
    );
    assert_eq!(catalog_expected_body, board_expected_body);

    let _ = app.sidebar(SidebarMessage::UrlInputChanged("/g/thread/610001".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    let url_tab_body = app.active_tab_id().unwrap();
    let _ = app.send_thread_loaded(url_tab_body, Ok(Thread::new(vec![op_body_only.clone()])));
    assert_eq!(
        app.tree().get_node(url_tab_body).unwrap().title,
        board_expected_body,
        "URL-visited thread without subject must preserve full untruncated OP comment matching Catalog and Board Index"
    );

    // Case 3: Manual user rename must NOT be overwritten by subsequent auto-updates
    let _ = app.shell.modify_focused_tab(scry_core::TabModifyOp::Rename {
        tab_id: url_tab_body,
        title: "Pinned ThinkPad Notes".to_string(),
    });
    assert_eq!(
        app.tree().get_node(url_tab_body).unwrap().title,
        "Pinned ThinkPad Notes"
    );
    let _ = app.send_thread_auto_updated(
        url_tab_body,
        "g",
        610_001,
        Ok(Thread::new(vec![
            op_body_only,
            Post {
                no: 610_002,
                resto: 610_001,
                time: 1_715_000_120,
                name: "Anonymous".to_string(),
                com: Some("New reply".to_string()),
                ..Default::default()
            },
        ])),
    );
    assert_eq!(
        app.tree().get_node(url_tab_body).unwrap().title,
        "Pinned ThinkPad Notes",
        "Auto-updates must preserve manual user tab renames"
    );

    // Case 4: Tabs opened from URL open as siblings to the current tab (not children),
    // both at root level (`parent_id == None`) and when nested under a parent tab (`parent_id == Some(parent)`),
    // while preserving `is_private` when submitted from a root PrivateTab!
    assert_eq!(
        app.tree().get_node(url_tab_sub).unwrap().parent_id,
        None,
        "Submitting URL from a root tab must open as a root sibling, not a child"
    );
    assert_eq!(
        app.tree().get_node(url_tab_body).unwrap().parent_id,
        None,
        "Submitting another URL from that root sibling must also stay at root level"
    );

    let nested_child = app.add_tab(
        Some(url_tab_sub),
        "/g/ - Child Thread",
        TabKind::thread("g", 610_500, "Child Thread", "4chan"),
    );
    assert_eq!(
        app.tree().get_node(nested_child).unwrap().parent_id,
        Some(url_tab_sub)
    );
    let _ = app.select_tab(nested_child);
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("/v/thread/777888".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    let sibling_of_nested = app.active_tab_id().unwrap();
    assert_ne!(sibling_of_nested, nested_child);
    assert_eq!(
        app.tree().get_node(sibling_of_nested).unwrap().parent_id,
        Some(url_tab_sub),
        "Submitting URL while a child tab is active must open as a sibling under the same parent, not a grandchild"
    );

    let root_priv = app.add_private_tab(
        None,
        "/g/ - Private Root",
        TabKind::board("g", "4chan"),
    );
    let _ = app.select_tab(root_priv);
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("/a/thread/333444".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);
    let sibling_priv = app.active_tab_id().unwrap();
    assert_ne!(sibling_priv, root_priv);
    let sibling_priv_node = app.tree().get_node(sibling_priv).unwrap();
    assert_eq!(
        sibling_priv_node.parent_id, None,
        "URL submitted from a root PrivateTab must open as a root sibling"
    );
    assert!(
        sibling_priv_node.is_private,
        "Sibling opened from a root PrivateTab must preserve private context"
    );
}

#[test]
fn test_close_child_tabs_and_close_404_threads_commands_keybinds_and_context_menu() {
    use scry_core::{
        CompiledKeybinds, DomainKeyCode, KeyPressInput, TabBadge, default_shell_keybinds,
    };

    // 1. Verify factory defaults (deduplicated canonical sequences):
    //    - CloseChildTabs -> ["X", "Ctrl+Alt+w"]
    //    - CloseSubtreeDeadTabs -> ["Alt+x"]
    //    - CloseWindowDeadTabs -> [] (unbound by default)
    let defaults = default_shell_keybinds();
    assert_eq!(
        defaults.get("close_child_tabs").cloned(),
        Some(vec!["X".to_string(), "Ctrl+Alt+w".to_string()])
    );
    assert_eq!(
        defaults.get("close_subtree_dead_tabs").cloned(),
        Some(vec!["Alt+x".to_string()])
    );
    assert_eq!(
        defaults.get("close_window_dead_tabs").cloned(),
        Some(Vec::<String>::new())
    );

    let compiled = CompiledKeybinds::<ShellCommand>::from_overrides(&Default::default());
    assert_eq!(
        compiled.match_single(
            &KeyPressInput::char("X", DomainKeyCode::KeyX).with_shift(),
            false,
        ),
        Some(ShellCommand::CloseChildTabs)
    );
    assert_eq!(
        compiled.match_single(
            &KeyPressInput::char("x", DomainKeyCode::KeyX).with_alt(),
            false,
        ),
        Some(ShellCommand::CloseSubtreeDeadTabs)
    );

    // 2. Context menu & keybind behavior in Iced BrowserShell:
    let mut app = create_test_app();
    app.reset_empty_tree();

    let board_tab = app.add_tab(None, "/g/ - Technology", TabKind::board("g", "4chan"));
    let dead_parent = app.add_tab(
        Some(board_tab),
        "/g/ - Dead Thread 1",
        TabKind::thread("g", 1001, "Dead Thread 1", "4chan"),
    );
    let live_grandchild = app.add_tab(
        Some(dead_parent),
        "/g/ - Live Child General",
        TabKind::thread("g", 1002, "Live Child General", "4chan"),
    );
    let dead_sibling = app.add_tab(
        Some(board_tab),
        "/g/ - Dead Thread 2",
        TabKind::thread("g", 1003, "Dead Thread 2", "4chan"),
    );
    let unrelated_dead_root = app.add_tab(
        None,
        "/v/ - Dead Root",
        TabKind::thread("v", 2001, "Dead Root", "4chan"),
    );

    let dead_badge = TabBadge {
        alert_label: Some("404".to_string()),
        ..Default::default()
    };
    for tid in [dead_parent, dead_sibling, unrelated_dead_root] {
        let _ = app.shell.modify_focused_tab(scry_core::TabModifyOp::SetBadge {
            tab_id: tid,
            badge: dead_badge.clone(),
        });
    }

    // Open right-click context menu on `board_tab` (renders both "Close Child Tabs" and "Close 404'd Threads")
    let _ = app.sidebar(SidebarMessage::TabContextMenu(board_tab));
    let _view = app.view();
    drop(_view);

    // Trigger "Close 404'd Threads" on `board_tab`'s subtree via context menu:
    // - `dead_parent` and `dead_sibling` close
    // - `live_grandchild` promotes up to become direct child of `board_tab`
    // - `unrelated_dead_root` stays open!
    let _ = app.sidebar(SidebarMessage::CloseSubtreeDeadTabs(board_tab));
    assert!(app.tree().get_node(dead_parent).is_none());
    assert!(app.tree().get_node(dead_sibling).is_none());
    assert_eq!(
        app.tree().get_node(board_tab).unwrap().children,
        vec![live_grandchild],
        "Live child of closed 404 thread must be promoted up to board_tab"
    );
    assert!(
        app.tree().get_node(unrelated_dead_root).is_some(),
        "Subtree 404 close on board_tab must not close unrelated root 404 tabs"
    );

    // Trigger CloseWindowDeadTabs command -> closes `unrelated_dead_root`!
    let _ = app.shell_cmd(ShellCommand::CloseWindowDeadTabs);
    assert!(app.tree().get_node(unrelated_dead_root).is_none());
    assert!(app.tree().get_node(live_grandchild).is_some());

    // Select `board_tab` and trigger `CloseChildTabs` (`X` / `Shift+x`) -> closes `live_grandchild`, keeps `board_tab`!
    let _ = app.select_tab(board_tab);
    let _ = app.shell.update(scry_iced::ShellMessage::KeyPressed {
        window_id: None,
        input: KeyPressInput::char("X", DomainKeyCode::KeyX).with_shift(),
        is_input_focused: false,
    });
    assert!(app.tree().get_node(live_grandchild).is_none());
    assert!(app.tree().get_node(board_tab).is_some());
    assert_eq!(app.active_tab_id(), Some(board_tab));
}

#[test]
fn test_sidebar_header_new_tab_container_and_tab_style_toggle() {
    let mut app = create_test_app();
    app.reset_empty_tree();

    let root = app.add_tab(
        None,
        "/g/ - Technology",
        TabKind::board("g", "4chan"),
    );
    assert_eq!(app.active_tab_id(), Some(root));

    // 1. Click `+` (NewTab(None)) in sidebar header -> opens as sibling of active root tab (`parent_id == None`)
    let _ = app.sidebar(SidebarMessage::NewTab(None));
    let new_blank = app.active_tab_id().unwrap();
    assert_ne!(new_blank, root);
    let blank_node = app.tree().get_node(new_blank).unwrap();
    assert_eq!(blank_node.parent_id, None);
    assert!(!blank_node.is_private);
    assert!(matches!(
        blank_node.kind,
        scry_core::ShellTabKind::Blank
    ));

    // 2. Click `📁` (NewContainer(None)) in sidebar header -> opens as sibling Container and starts inline rename
    let _ = app.select_tab(root);
    let _ = app.sidebar(SidebarMessage::NewContainer(None));
    let container_id = app.active_tab_id().unwrap();
    assert_ne!(container_id, root);
    assert_ne!(container_id, new_blank);
    let container_node = app.tree().get_node(container_id).unwrap();
    assert_eq!(container_node.parent_id, None);
    assert_eq!(
        app.tree().root_tabs,
        vec![root, container_id, new_blank],
        "Sibling creation must insert immediately after the active tab"
    );
    assert!(matches!(
        container_node.kind,
        scry_core::ShellTabKind::Container
    ));
    assert_eq!(
        app.focused_chrome().unwrap().renaming_tab,
        Some(container_id)
    );
    let _ = app.sidebar(SidebarMessage::RenameInputChanged(
        "Research Folder".to_string(),
    ));
    let _ = app.sidebar(SidebarMessage::RenameSubmitted);
    assert_eq!(
        app.tree().get_node(container_id).unwrap().title,
        "Research Folder"
    );

    // 3. Click `🕶️` (NewPrivateTab(None)) -> opens as sibling private tab (`parent_id == None`)
    let _ = app.sidebar(SidebarMessage::NewPrivateTab(None));
    let priv_sib = app.active_tab_id().unwrap();
    let priv_node = app.tree().get_node(priv_sib).unwrap();
    assert_eq!(priv_node.parent_id, None);
    assert!(priv_node.is_private);

    // 4. Right-click context menu "New Child Tab" (`NewTab(Some(container_id))`) creates a child, and
    //    subsequent `NewTab(None)` from that child creates a sibling inside `container_id`!
    let _ = app.sidebar(SidebarMessage::NewTab(Some(container_id)));
    let child1 = app.active_tab_id().unwrap();
    assert_eq!(
        app.tree().get_node(child1).unwrap().parent_id,
        Some(container_id)
    );
    let _ = app.sidebar(SidebarMessage::NewTab(None));
    let child2 = app.active_tab_id().unwrap();
    assert_eq!(
        app.tree().get_node(child2).unwrap().parent_id,
        Some(container_id),
        "NewTab while a child tab is active must open as a sibling under the same parent"
    );
    assert_eq!(
        app.tree().get_node(container_id).unwrap().children,
        vec![child1, child2]
    );

    // 5. Toggle SidebarTabStyle between Filled (default) and Minimal and verify view renders both
    assert_eq!(
        app.shell.settings().sidebar_tab_style,
        scry_core::SidebarTabStyle::Filled
    );
    let _ = app.view();
    app.shell
        .settings_mut()
        .set_sidebar_tab_style(scry_core::SidebarTabStyle::Minimal);
    assert_eq!(
        app.shell.settings().sidebar_tab_style,
        scry_core::SidebarTabStyle::Minimal
    );
    let _ = app.view();
}
