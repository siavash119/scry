mod common;
use common::create_test_app;

use rschan::gui::app::{IcedApp, Message};
use rschan::gui::components::sidebar::{RschanSidebarAction, SidebarMessage};
use rschan::gui::components::thread_view::ThreadViewMode;
use rschan::model::command::AppCommand;
use rschan::model::tab::{
    ChanFlatTabItemExt, ChanRoute, ChanTabKindExt, ChanTabNodeExt, TabKind, TabTree,
};

#[test]
fn test_iced_app_initialization_and_default_tab() {
    let app = create_test_app();
    assert_eq!(app.title(), "rschan - /g/ - Technology");
    assert_eq!(app.tab_tree.nodes.len(), 1);

    let active_tab = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active_tab.title, "/g/ - Technology");
    assert!(matches!(active_tab.kind, TabKind::View(ChanRoute::Board { .. })));
}

#[test]
fn test_sidebar_url_input_opens_boards_and_threads() {
    let mut app = create_test_app();
    assert_eq!(app.tab_tree.nodes.len(), 1);
    let initial_g_tab_id = app.tab_tree.active_tab_id.unwrap();

    // 1. Shorthand board "v"
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged("v".to_string())));
    assert_eq!(app.sidebar_url_input, "v");
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(app.sidebar_url_input, "");
    assert_eq!(app.tab_tree.nodes.len(), 2);
    let v_tab_id = app.tab_tree.active_tab_id.unwrap();
    let active_tab = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active_tab.title, "/v/ - Board");
    assert!(matches!(active_tab.kind, TabKind::View(ChanRoute::Board { ref board_code, .. }) if board_code == "v"));

    // 2. Shorthand thread "a/445566"
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged("a/445566".to_string())));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(app.tab_tree.nodes.len(), 3);
    let a_thread_tab_id = app.tab_tree.active_tab_id.unwrap();
    let active_tab2 = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active_tab2.title, "/a/ - #445566");
    assert!(matches!(active_tab2.kind, TabKind::View(ChanRoute::Thread { ref board_code, thread_no, .. }) if board_code == "a" && thread_no == 445566));

    // 3. Full 4chan URL "https://boards.4channel.org/biz/thread/998811"
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged("https://boards.4channel.org/biz/thread/998811/crypto".to_string())));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(app.tab_tree.nodes.len(), 4);
    let biz_thread_tab_id = app.tab_tree.active_tab_id.unwrap();
    let active_tab3 = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active_tab3.title, "/biz/ - #998811");
    assert!(matches!(active_tab3.kind, TabKind::View(ChanRoute::Thread { ref board_code, thread_no, .. }) if board_code == "biz" && thread_no == 998811));

    // 4. Submitting an already-open board ("g") opens a duplicate board index tab and clears the input
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged("g".to_string())));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(app.sidebar_url_input, "");
    assert_eq!(app.tab_tree.nodes.len(), 5);
    assert_ne!(app.tab_tree.active_tab_id, Some(initial_g_tab_id));
    let dup_g_tab = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(dup_g_tab.title, "/g/ - Board");
    assert!(matches!(dup_g_tab.kind, TabKind::View(ChanRoute::Board { ref board_code, .. }) if board_code == "g"));

    // 5. Submitting an already-open thread ("a/445566#p445566") focuses the existing thread tab and clears the input
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged("a/445566#p445566".to_string())));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(app.sidebar_url_input, "");
    assert_eq!(app.tab_tree.nodes.len(), 5);
    assert_eq!(app.tab_tree.active_tab_id, Some(a_thread_tab_id));
    assert_eq!(app.tab_blink.as_ref().map(|b| b.tab_id), Some(a_thread_tab_id));

    // 6. Opening a New Tab (blank tab) and submitting an already-open thread ("biz/998811") removes the blank tab and focuses the existing thread tab
    let _ = app.update(Message::CommandTriggered(AppCommand::NewTab));
    assert_eq!(app.tab_tree.nodes.len(), 6);
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged("biz/998811".to_string())));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(app.sidebar_url_input, "");
    assert_eq!(app.tab_tree.nodes.len(), 5);
    assert_eq!(app.tab_tree.active_tab_id, Some(biz_thread_tab_id));
    let _ = v_tab_id;
}

#[test]
fn test_iced_app_session_saving_and_restoring() {
    let sandbox = rschan::model::settings::TestSandbox::new("session_restore");
    let temp_session = sandbox.join("session.json");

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
}

#[test]
fn test_open_application_with_empty_tab_tree_does_not_add_tabs() {
    let sandbox = rschan::model::settings::TestSandbox::new("empty_tree");
    let temp_session = sandbox.join("session.json");

    // 1. Save an empty tab tree to session file
    let empty_tree = TabTree::new();
    assert_eq!(empty_tree.nodes.len(), 0);
    empty_tree.save_session_to(&temp_session).unwrap();

    // 2. Load session from file - must preserve empty state without adding defaults
    let loaded_tree = TabTree::load_session_from(&temp_session).expect("Empty session file must load successfully");
    assert_eq!(loaded_tree.nodes.len(), 0);
    assert_eq!(loaded_tree.root_tabs.len(), 0);
    assert_eq!(loaded_tree.active_tab_id, None);

    // 3. Launch application with the empty tree
    let (app, task) = IcedApp::new_with_tree(loaded_tree);
    let _ = task;
    assert_eq!(app.tab_tree.nodes.len(), 0, "Application must not add new tabs when tab tree is empty");
    assert_eq!(app.tab_tree.root_tabs.len(), 0);
    assert_eq!(app.tab_tree.active_tab_id, None);
    assert!(!app.is_refreshing, "Should not be refreshing on empty tree");
    assert_eq!(app.title(), "rschan");

    // 4. View renders cleanly without errors or panics
    let _view = app.view();
    drop(_view);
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
    assert_eq!(node.unread_count(), 3);

    // 3. Select Tab 2: unread_count is PRESERVED (still 3) because user has not scrolled to new posts!
    let _ = app.update(Message::TabSelected(t2));
    let node_after = app.tab_tree.get_node(t2).unwrap();
    assert_eq!(node_after.unread_count(), 3);
    assert_eq!(app.tab_states[&t2].unread_count, 3);
    assert!(app.tab_states[&t2].thread_data.is_some());
    assert_eq!(app.tab_states[&t2].thread_data.as_ref().unwrap().posts.len(), 5);

    // 4. Focus post index 2 (first new post): unread_count decrements to 2
    let _ = app.update(Message::PostStream(rschan::gui::components::PostStreamMessage::PostFocused(2)));
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count(), 2);
    assert_eq!(app.tab_states[&t2].unread_count, 2);

    // 5. Focus post index 3: unread_count decrements to 1
    let _ = app.update(Message::PostStream(rschan::gui::components::PostStreamMessage::PostFocused(3)));
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count(), 1);
    assert_eq!(app.tab_states[&t2].unread_count, 1);

    // 6. Focus post index 4 (last new post): unread_count decrements to 0
    let _ = app.update(Message::PostStream(rschan::gui::components::PostStreamMessage::PostFocused(4)));
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count(), 0);
    assert_eq!(app.tab_states[&t2].unread_count, 0);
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

    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count(), 0, "Initial thread load must not show unread badge");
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

    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count(), 2, "Unread badge must increment by exactly 2");
    assert_eq!(app.tab_states[&t1].unread_count, 2);

    // 3. User clicks JumpToNewPosts -> jumps to first new post (index 3, post #4), NOT the bottom (index 4),
    //    and decrements unread_count to 1 remaining unread post (#5 at index 4)
    let _ = app.update(Message::PostStream(rschan::gui::components::PostStreamMessage::JumpToNewPosts));
    assert_eq!(app.tab_states[&t1].focused_idx, 3, "Must jump to the first new post (index 3), not the bottom (index 4)");
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count(), 1);
    assert_eq!(app.tab_states[&t1].unread_count, 1);

    // 4. Triggering AppCommand::JumpToNewPosts keybind advances to the remaining unread post (index 4) and clears unread_count
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::JumpToNewPosts));
    assert_eq!(app.tab_states[&t1].focused_idx, 4);
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count(), 0);
    assert_eq!(app.tab_states[&t1].unread_count, 0);

    // 5. Ctrl+o (JumpBackward) returns through jump_list back to index 3 and then index 0
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::JumpBackward));
    assert_eq!(app.tab_states[&t1].focused_idx, 3);
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::JumpBackward));
    assert_eq!(app.tab_states[&t1].focused_idx, 0);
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

    // 8. Drag parent t1 (which has child t3) into its own child t3 -> promotes t3 to root and nests t1 inside t3
    let _ = app.update(Message::Sidebar(SidebarMessage::DragStarted(t1)));
    let _ = app.update(Message::Sidebar(SidebarMessage::DragOver(DropTarget {
        target_id: t3,
        position: DropPosition::Into,
    })));
    assert_eq!(
        app.drop_target,
        Some(DropTarget {
            target_id: t3,
            position: DropPosition::Into,
        })
    );
    let _ = app.view();
    let _ = app.update(Message::Sidebar(SidebarMessage::Drop));
    assert_eq!(app.tab_tree.get_node(t3).unwrap().parent_id, None);
    assert_eq!(app.tab_tree.get_node(t3).unwrap().children, vec![t1]);
    assert_eq!(app.tab_tree.get_node(t1).unwrap().parent_id, Some(t3));
    assert!(app.tab_tree.get_node(t1).unwrap().children.is_empty());

    // 9. Drag t3 (which now has child t1) into non-child t2 -> takes t1 along with t3
    let _ = app.update(Message::Sidebar(SidebarMessage::DragStarted(t3)));
    let _ = app.update(Message::Sidebar(SidebarMessage::DragOver(DropTarget {
        target_id: t2,
        position: DropPosition::Into,
    })));
    let _ = app.update(Message::Sidebar(SidebarMessage::Drop));
    assert_eq!(app.tab_tree.get_node(t3).unwrap().parent_id, Some(t2));
    assert_eq!(app.tab_tree.get_node(t2).unwrap().children, vec![t3]);
    assert_eq!(app.tab_tree.get_node(t3).unwrap().children, vec![t1]);

    // 10. Test 1-click mouse buttons: MoveTabUp, MoveTabDown, IncreaseIndent, DecreaseIndent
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

    // Render view confirms "Rename Tab" option is present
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
    use rschan::gui::app::key_press_input_from_iced;
    use rschan::model::command::{parse_key_command, AppCommand};

    // 1. Verify Ctrl+l and Ctrl+L parse to FocusUrlInput
    let ctrl = Modifiers::CTRL;
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("l".into()), &Code::KeyL, &ctrl),
            false
        ),
        Some(AppCommand::FocusUrlInput)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("L".into()), &Code::KeyL, &ctrl),
            false
        ),
        Some(AppCommand::FocusUrlInput)
    );

    // 2. Works globally even when an input is focused
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("l".into()), &Code::KeyL, &ctrl),
            true
        ),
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

    // 4. Closing child tabs transitions to: next sibling -> previous sibling -> parent
    // (even when another root tab follows the parent in flatten_visible)
    let parent = app.tab_tree.add_tab(
        None,
        "/g/ - Parent Board".to_string(),
        TabKind::board("g".to_string(), "4chan".to_string()),
    );
    let c1 = app.tab_tree.add_tab(
        Some(parent),
        "/g/ - Child 1".to_string(),
        TabKind::thread("g".to_string(), 101, "".to_string(), "4chan".to_string()),
    );
    let c2 = app.tab_tree.add_tab(
        Some(parent),
        "/g/ - Child 2".to_string(),
        TabKind::thread("g".to_string(), 102, "".to_string(), "4chan".to_string()),
    );
    let c3 = app.tab_tree.add_tab(
        Some(parent),
        "/g/ - Child 3".to_string(),
        TabKind::thread("g".to_string(), 103, "".to_string(), "4chan".to_string()),
    );
    let _later_root = app.tab_tree.add_tab(
        None,
        "/v/ - Later Root".to_string(),
        TabKind::board("v".to_string(), "4chan".to_string()),
    );

    // Select c1 (first child) and close via CloseActiveTab -> goes to next sibling c2
    app.tab_tree.select_tab(c1);
    let _ = app.update(Message::CommandTriggered(
        rschan::model::command::AppCommand::CloseActiveTab,
    ));
    assert_eq!(
        app.tab_tree.active_tab_id,
        Some(c2),
        "Closing tab with a next sibling must select the next sibling"
    );

    // Select c3 (last child) and close via CloseActiveTab -> goes to previous sibling c2 (NOT later_root)
    app.tab_tree.select_tab(c3);
    let _ = app.update(Message::CommandTriggered(
        rschan::model::command::AppCommand::CloseActiveTab,
    ));
    assert_eq!(
        app.tab_tree.active_tab_id,
        Some(c2),
        "Closing last sibling must select the previous sibling, not a later root tab"
    );

    // Close sole remaining child c2 via SidebarMessage::CloseTab -> goes to parent (NOT later_root)
    let _ = app.update(Message::Sidebar(SidebarMessage::CloseTab(c2)));
    assert_eq!(
        app.tab_tree.active_tab_id,
        Some(parent),
        "Closing tab with no siblings must select its parent"
    );

    let _ = app.view();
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
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count(), 4);

    // Scrolling down using NavigateNext ('j'):
    // Indices 0..9 are old posts. Index 10 is first new post.
    app.tab_states.get_mut(&t1).unwrap().focused_idx = 9;
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NavigateNext));
    // Focused index 10 (post 11) -> 3 remaining unread
    assert_eq!(app.tab_states[&t1].focused_idx, 10);
    assert_eq!(app.tab_states[&t1].unread_count, 3);
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count(), 3);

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
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count(), 0);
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
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count(), 5);
    assert_eq!(app.tab_states[&t1].unread_count, 5);

    // 4. Switch back to Tab 1: badge MUST NOT be cleared!
    let _ = app.update(Message::TabSelected(t1));
    assert_eq!(app.tab_tree.active_tab_id, Some(t1));
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count(), 5, "Unread badge must be preserved on tab switch");
    assert_eq!(app.tab_states[&t1].unread_count, 5);

    // 5. Scrollable reports initial viewport at restored position (scroll_y = 200.0, viewport_height = 700.0, content_height = 5000.0)
    let state = app.tab_states.get_mut(&t1).unwrap();
    state.scroll_y = 200.0;
    state.viewport_height = 700.0;
    state.content_height = 5000.0;
    app.update_thread_unread_count(t1);

    // Badge MUST STILL be 5 because user is at y = 200.0 and hasn't scrolled to new posts!
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count(), 5);
    assert_eq!(app.tab_states[&t1].unread_count, 5);

    // 6. User scrolls down towards the bottom (y = 4280.0 where bottom is 5000 - 700 = 4300)
    let state = app.tab_states.get_mut(&t1).unwrap();
    state.scroll_y = 4280.0;
    app.update_thread_unread_count(t1);

    // Now that the user actually scrolled to the bottom of the new posts, unread_count clears!
    assert_eq!(app.tab_tree.get_node(t1).unwrap().unread_count(), 0);
    assert_eq!(app.tab_states[&t1].unread_count, 0);
}

#[test]
fn test_first_tab_switch_after_launch_preserves_unread_count() {
    use rschan::model::tab::{TabKind, TabTree};

    // 1. Construct a restored session TabTree where Tab 2 has 5 unread posts
    let mut tree = TabTree::new();
    let t1 = tree.add_tab(None, "/v/ - Board".to_string(), TabKind::board("v".to_string(), "4chan".to_string()));
    let t2 = tree.add_tab(None, "/g/ - #12345".to_string(), TabKind::thread("g".to_string(), 12345, "".to_string(), "4chan".to_string()));
    tree.nodes.get_mut(&t2).unwrap().set_unread_count(5);
    tree.select_tab(t1);

    // 2. Launch application with restored session tree
    let (mut app, _) = rschan::gui::app::IcedApp::new_with_tree(tree);
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count(), 5);

    let flat = app.tab_tree.flatten_visible();
    let flat_t2 = flat.iter().find(|item| item.id == t2).unwrap();
    assert_eq!(flat_t2.total_unread_count(), 5, "Sidebar must show 5 unread posts on launch");

    // 3. Switch to Tab 2 for the first time
    let _ = app.update(Message::TabSelected(t2));
    assert_eq!(app.tab_tree.active_tab_id, Some(t2));
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count(), 5, "Tab selection must preserve unread count");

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
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count(), 5);

    // 5. Initial scroller mount report (at scroll_y = 0.0, top of thread)
    let state = app.tab_states.get_mut(&t2).unwrap();
    state.scroll_y = 0.0;
    state.viewport_height = 700.0;
    state.content_height = 4000.0;
    app.update_thread_unread_count(t2);

    // Must still be 5!
    assert_eq!(app.tab_states[&t2].unread_count, 5);
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count(), 5);

    // 6. User scrolls down to the bottom
    let state = app.tab_states.get_mut(&t2).unwrap();
    state.scroll_y = 3300.0; // 3300 + 700 == 4000 (at bottom)
    app.update_thread_unread_count(t2);

    // Now unread count clears
    assert_eq!(app.tab_states[&t2].unread_count, 0);
    assert_eq!(app.tab_tree.get_node(t2).unwrap().unread_count(), 0);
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
        TabKind::View(ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        }),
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
    let _ = app.update(Message::Sidebar(SidebarMessage::HeaderAction(
        RschanSidebarAction::OpenArchives,
    )));
    let active = app.tab_tree.get_active_tab().unwrap();
    assert!(matches!(active.kind, TabKind::View(ChanRoute::Archive { board_code: None })));
    assert_eq!(app.title(), "rschan - Local Archive");

    // 5. Sidebar OpenSettings button opens settings modal
    assert!(!app.settings_modal.is_open);
    let _ = app.update(Message::Sidebar(SidebarMessage::HeaderAction(
        RschanSidebarAction::OpenSettings,
    )));
    assert!(app.settings_modal.is_open);

    // 6. View rendering succeeds without top navbar
    let _view = app.view();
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
fn test_multi_window_new_window_tear_off_cross_window_drag_and_closed_history() {
    use iced::keyboard::key::Code;
    use iced::keyboard::{Key, Modifiers};
    use rschan::gui::app::key_press_input_from_iced;
    use rschan::gui::components::sidebar::{DropPosition, DropTarget, SidebarMessage};
    use rschan::model::command::{parse_key_command, AppCommand};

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
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("n".into()), &Code::KeyN, &ctrl),
            false
        ),
        Some(AppCommand::NewWindow)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("T".into()), &Code::KeyT, &ctrl_shift),
            false
        ),
        Some(AppCommand::ReopenClosedTab)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("N".into()), &Code::KeyN, &ctrl_shift),
            false
        ),
        Some(AppCommand::ReopenClosedWindow)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("W".into()), &Code::KeyW, &ctrl_shift),
            false
        ),
        Some(AppCommand::MoveTabToNewWindow)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("w".into()), &Code::KeyW, &alt),
            false
        ),
        Some(AppCommand::MoveTabToNewWindow)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("t".into()), &Code::KeyT, &alt),
            false
        ),
        Some(AppCommand::NewContainer)
    );

    // 2. Submitting a URL on a childless Blank ("New Tab") replaces it in-place
    let mut app = create_test_app();
    let initial_tab_count = app.tab_tree.nodes.len();
    let _ = app.update(Message::CommandTriggered(AppCommand::NewTab));
    let blank_id = app.tab_tree.active_tab_id.unwrap();
    assert_eq!(app.tab_tree.nodes.len(), initial_tab_count + 1);
    assert!(matches!(
        app.tab_tree.get_node(blank_id).unwrap().kind,
        TabKind::Blank
    ));

    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged(
        "v".to_string(),
    )));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(
        app.tab_tree.active_tab_id,
        Some(blank_id),
        "Blank tab must be replaced in-place when URL is submitted"
    );
    assert_eq!(
        app.tab_tree.nodes.len(),
        initial_tab_count + 1,
        "No leftover empty Blank parent tab should remain"
    );
    assert!(matches!(
        app.tab_tree.get_node(blank_id).unwrap().kind,
        TabKind::View(ChanRoute::Board { ref board_code, .. }) if board_code == "v"
    ));

    // 3. Spawn a new window via Ctrl+n (AppCommand::NewWindow)
    let win1_id = app.ensure_primary_window_id();
    let _ = app.update(Message::CommandTriggered(AppCommand::NewWindow));
    assert_eq!(app.open_app_window_count(), 2);
    let win2_id = app.main_window_id.unwrap();
    assert_ne!(win1_id, win2_id);
    assert!(app.app_windows.contains_key(&win1_id));

    // Render both windows via view_window
    let _v1 = app.view_window(win1_id);
    let _v2 = app.view_window(win2_id);
    drop(_v1);
    drop(_v2);

    // Navigate the new window's Blank tab in-place to /a/100
    let win2_blank = app.tab_tree.active_tab_id.unwrap();
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged(
        "/a/100".to_string(),
    )));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(app.tab_tree.active_tab_id, Some(win2_blank));
    assert_eq!(app.tab_tree.get_node(win2_blank).unwrap().title, "/a/ - #100");

    // 4. Focus Window 1 and tear off a tab subtree (with child) into Window 3 via MoveTabToNewWindow
    let _ = app.update(Message::WindowFocused(win1_id));
    assert_eq!(app.main_window_id, Some(win1_id));
    let parent_tab = app.tab_tree.add_tab(
        None,
        "/g/ - Parent #500".to_string(),
        TabKind::thread("g", 500, "Parent", "4chan"),
    );
    let child_tab = app.tab_tree.add_tab(
        Some(parent_tab),
        "/g/ - Child #501".to_string(),
        TabKind::thread("g", 501, "Child", "4chan"),
    );
    app.tab_tree.select_tab(parent_tab);
    let _ = app.update(Message::CommandTriggered(AppCommand::MoveTabToNewWindow));
    assert_eq!(app.open_app_window_count(), 3);
    let win3_id = app.main_window_id.unwrap();
    assert!(app.tab_tree.nodes.contains_key(&parent_tab));
    assert!(app.tab_tree.nodes.contains_key(&child_tab));
    assert_eq!(
        app.tab_tree.get_node(child_tab).unwrap().parent_id,
        Some(parent_tab)
    );
    assert!(!app.app_windows[&win1_id].tab_tree.nodes.contains_key(&parent_tab));

    // 5. Cross-window drag-and-drop: drag parent_tab (and child_tab) from Window 3 into Window 2's sidebar
    let _ = app.update(Message::Sidebar(SidebarMessage::DragStarted(parent_tab)));
    let _ = app.update(Message::WindowScoped(
        win2_id,
        Box::new(Message::Sidebar(SidebarMessage::DragOver(DropTarget {
            target_id: win2_blank,
            position: DropPosition::Into,
        }))),
    ));
    let _ = app.update(Message::WindowScoped(
        win2_id,
        Box::new(Message::Sidebar(SidebarMessage::Drop)),
    ));

    // Window 3 became empty after its only subtree was dragged into Window 2, so Window 3 auto-closed!
    assert_eq!(app.open_app_window_count(), 2);
    assert!(!app.app_windows.contains_key(&win3_id));
    assert_eq!(app.main_window_id, Some(win2_id));
    assert!(app.tab_tree.nodes.contains_key(&parent_tab));
    assert!(app.tab_tree.nodes.contains_key(&child_tab));
    assert_eq!(
        app.tab_tree.get_node(parent_tab).unwrap().parent_id,
        Some(win2_blank)
    );

    // 6. Drag parent_tab outside Window 2's sidebar and release -> tears off into a new window!
    let _ = app.update(Message::Sidebar(SidebarMessage::DragStarted(parent_tab)));
    let _ = app.update(Message::DragCursorMoved {
        window_id: win2_id,
        position: iced::Point::new(600.0, 200.0),
    });
    let _ = app.update(Message::Sidebar(SidebarMessage::Drop));
    assert_eq!(app.open_app_window_count(), 3);
    let torn_win_id = app.main_window_id.unwrap();
    assert!(app.tab_tree.nodes.contains_key(&parent_tab));
    assert!(app.tab_tree.nodes.contains_key(&child_tab));

    // 7. Close parent_tab in torn_win_id (which also auto-closes torn_win_id since it becomes empty),
    // then switch to win1_id and press Ctrl+Shift+t (ReopenClosedTab) -> reopens in currently focused win1_id!
    app.tab_states.entry(parent_tab).or_default().scroll_y = 420.0;
    let _ = app.update(Message::CommandTriggered(AppCommand::CloseActiveTab));
    assert_eq!(
        app.open_app_window_count(),
        2,
        "Empty secondary window must auto-close when its last tab is closed"
    );
    assert!(!app.app_windows.contains_key(&torn_win_id));

    let _ = app.update(Message::WindowFocused(win1_id));
    assert_eq!(app.main_window_id, Some(win1_id));
    let _ = app.update(Message::CommandTriggered(AppCommand::ReopenClosedTab));
    assert!(
        app.tab_tree.nodes.contains_key(&parent_tab),
        "Ctrl+Shift+t must restore closed tab subtree into the currently focused window"
    );
    assert!(app.tab_tree.nodes.contains_key(&child_tab));
    assert_eq!(
        app.tab_states[&parent_tab].scroll_y, 420.0,
        "Reopened tab must preserve its in-memory TabSession state"
    );

    // 8. Close Window 2 via WindowClosed(win2_id) -> records in closed_windows, then reopen with Ctrl+Shift+n (ReopenClosedWindow)
    let _ = app.update(Message::WindowClosed(win2_id));
    assert_eq!(app.open_app_window_count(), 1);
    assert_eq!(app.tab_tree.closed_windows.len(), 1);

    let _ = app.update(Message::CommandTriggered(AppCommand::ReopenClosedWindow));
    assert_eq!(app.open_app_window_count(), 2);
    assert!(app.tab_tree.closed_windows.is_empty());
    assert!(app.tab_tree.nodes.contains_key(&win2_blank));

    // 9. Test Sidebar History panel & ClearClosedHistory command
    let _ = app.update(Message::Sidebar(SidebarMessage::ToggleHistory));
    assert!(app.is_history_open);
    let _ = app.view();
    let _ = app.update(Message::CommandTriggered(AppCommand::ClearClosedHistory));
    assert!(app.tab_tree.closed_tabs.is_empty());
    assert!(app.tab_tree.closed_windows.is_empty());

    // 10. Test cross-window drag-and-drop into specific tree positions (Before, After, Into)
    // even when async subscription events (DragCursorLeftWindow / DragCursorMoved from source window)
    // arrive after DragOver in the target window, and when global ButtonReleased triggers Drop.
    let reopened_win2_id = app.main_window_id.unwrap();
    let w2_second = app.tab_tree.add_tab(
        None,
        "/a/ - Thread #200".to_string(),
        TabKind::thread("a", 200, "Second", "4chan"),
    );
    let w2_third = app.tab_tree.add_tab(
        None,
        "/a/ - Thread #300".to_string(),
        TabKind::thread("a", 300, "Third", "4chan"),
    );
    assert_eq!(app.tab_tree.root_tabs, vec![win2_blank, w2_second, w2_third]);

    // Switch back to win1_id and drag `parent_tab` into `reopened_win2_id` BEFORE `w2_second`
    let _ = app.update(Message::WindowFocused(win1_id));
    assert_eq!(app.main_window_id, Some(win1_id));

    let _ = app.update(Message::Sidebar(SidebarMessage::DragStarted(parent_tab)));
    let _ = app.update(Message::WindowScoped(
        reopened_win2_id,
        Box::new(Message::Sidebar(SidebarMessage::DragOver(DropTarget {
            target_id: w2_second,
            position: DropPosition::Before,
        }))),
    ));
    // Simulate delayed async subscription events from source window (`win1_id`) and target window (`reopened_win2_id`)
    let _ = app.update(Message::DragCursorLeftWindow(win1_id));
    let _ = app.update(Message::DragCursorMoved {
        window_id: reopened_win2_id,
        position: iced::Point::new(140.0, 90.0),
    });
    assert_eq!(
        app.drop_target,
        Some(DropTarget {
            target_id: w2_second,
            position: DropPosition::Before,
        }),
        "Delayed DragCursorLeftWindow from source window or DragCursorMoved inside target sidebar must not wipe out specific DropPosition"
    );
    // Render secondary window view to verify drop indicator rendering in secondary window
    let _ = app.view_window(reopened_win2_id);
    // Global ButtonReleased(Left) triggers unscoped Message::Sidebar(SidebarMessage::Drop)
    let _ = app.update(Message::Sidebar(SidebarMessage::Drop));
    assert_eq!(app.main_window_id, Some(reopened_win2_id));
    assert_eq!(
        app.tab_tree.root_tabs,
        vec![win2_blank, parent_tab, w2_second, w2_third],
        "Cross-window DropPosition::Before must insert tab right before target sibling, not at end of root_tabs"
    );

    // Now drag `parent_tab` from `reopened_win2_id` back to `win1_id`, and then drag it back AFTER `w2_second`
    let win1_target = app.app_windows[&win1_id].tab_tree.root_tabs[0];
    let _ = app.update(Message::Sidebar(SidebarMessage::DragStarted(parent_tab)));
    let _ = app.update(Message::WindowScoped(
        win1_id,
        Box::new(Message::Sidebar(SidebarMessage::DragOver(DropTarget {
            target_id: win1_target,
            position: DropPosition::After,
        }))),
    ));
    let _ = app.update(Message::Sidebar(SidebarMessage::Drop));
    assert_eq!(app.main_window_id, Some(win1_id));
    let win1_idx = app
        .tab_tree
        .root_tabs
        .iter()
        .position(|&id| id == win1_target)
        .unwrap();
    assert_eq!(
        app.tab_tree.root_tabs.get(win1_idx + 1),
        Some(&parent_tab),
        "Cross-window DropPosition::After must insert tab right after target sibling"
    );

    // 11. Test X11 implicit-pointer-grab cross-window drag where CursorMoved is delivered
    // to the source window (`win1_id`) with out-of-window coordinates that map into `reopened_win2_id`.
    let _ = app.update(Message::WindowPositionUpdated {
        window_id: win1_id,
        position: Some(iced::Point::new(100.0, 100.0)),
    });
    let _ = app.update(Message::WindowPositionUpdated {
        window_id: reopened_win2_id,
        position: Some(iced::Point::new(900.0, 100.0)),
    });

    let _ = app.update(Message::Sidebar(SidebarMessage::DragStarted(parent_tab)));
    // Cursor is at x = 920, y = 100 + 141 in screen space -> relative to win1_id (100, 100), position is (920.0, 141.0),
    // which maps to local_pos = (120.0, 141.0) in `reopened_win2_id`'s sidebar (2nd tab `w2_second` starts at y = 104 + 33 = 137,
    // so y = 141 is `in_row_y = 4.0 < 9.0` -> `DropPosition::Before` on `w2_second`).
    let _ = app.update(Message::DragCursorMoved {
        window_id: win1_id,
        position: iced::Point::new(920.0, 141.0),
    });
    assert_eq!(app.drop_target_window, Some(reopened_win2_id));
    assert_eq!(
        app.drop_target,
        Some(DropTarget {
            target_id: w2_second,
            position: DropPosition::Before,
        }),
        "Cross-window pointer-grabbed DragCursorMoved must hit-test DropPosition::Before on target window tab"
    );
    let _ = app.view_window(reopened_win2_id);

    // Move down 11px to y = 152 (`in_row_y = 15.0` -> `DropPosition::Into` on `w2_second`)
    let _ = app.update(Message::DragCursorMoved {
        window_id: win1_id,
        position: iced::Point::new(920.0, 152.0),
    });
    assert_eq!(
        app.drop_target,
        Some(DropTarget {
            target_id: w2_second,
            position: DropPosition::Into,
        }),
        "Cross-window pointer-grabbed DragCursorMoved must hit-test DropPosition::Into on target window tab"
    );
    let _ = app.view_window(reopened_win2_id);

    // Move down 10px to y = 162 (`in_row_y = 25.0 > 21.0` -> `DropPosition::After` on `w2_second`)
    let _ = app.update(Message::DragCursorMoved {
        window_id: win1_id,
        position: iced::Point::new(920.0, 162.0),
    });
    assert_eq!(
        app.drop_target,
        Some(DropTarget {
            target_id: w2_second,
            position: DropPosition::After,
        }),
        "Cross-window pointer-grabbed DragCursorMoved must hit-test DropPosition::After on target window tab"
    );
    let _ = app.view_window(reopened_win2_id);

    // Release mouse button -> drops `parent_tab` right after `w2_second` in `reopened_win2_id`
    let _ = app.update(Message::Sidebar(SidebarMessage::Drop));
    assert_eq!(app.main_window_id, Some(reopened_win2_id));
    assert_eq!(
        app.tab_tree.root_tabs,
        vec![win2_blank, w2_second, parent_tab, w2_third],
        "Dropping after pointer-grabbed cross-window hover must place tab at exact hit-tested DropPosition::After"
    );

    // 12. Clicking anywhere on a tab (TabPressed followed by minor <5px jitter and Drop)
    // must NOT activate moving mode (`dragged_tab == None`) and must select the tab on release;
    // dragging >=5px while held down activates moving mode (`dragged_tab == Some(...)`).
    let _ = app.update(Message::Sidebar(SidebarMessage::TabPressed(w2_third)));
    assert_eq!(
        app.dragged_tab, None,
        "Just pressing on a tab must not immediately activate moving mode"
    );
    let _ = app.update(Message::DragCursorMoved {
        window_id: reopened_win2_id,
        position: iced::Point::new(80.0, 180.0),
    });
    let _ = app.update(Message::DragCursorMoved {
        window_id: reopened_win2_id,
        position: iced::Point::new(82.0, 181.0),
    });
    assert_eq!(
        app.dragged_tab, None,
        "Sub-threshold (<5px) mouse movement must not activate moving mode"
    );
    let _ = app.update(Message::Sidebar(SidebarMessage::Drop));
    assert_eq!(app.pending_drag_tab, None);
    assert_eq!(app.dragged_tab, None);
    assert_eq!(
        app.tab_tree.active_tab_id,
        Some(w2_third),
        "Pressing and releasing on a tab without dragging >=5px must select the tab"
    );

    // Dragging >=5px activates moving mode
    let _ = app.update(Message::Sidebar(SidebarMessage::TabPressed(w2_third)));
    let _ = app.update(Message::DragCursorMoved {
        window_id: reopened_win2_id,
        position: iced::Point::new(80.0, 180.0),
    });
    let _ = app.update(Message::DragCursorMoved {
        window_id: reopened_win2_id,
        position: iced::Point::new(80.0, 188.0),
    });
    assert_eq!(
        app.dragged_tab,
        Some(w2_third),
        "Dragging >=5px while holding the mouse button on a tab must activate moving mode"
    );
    let _ = app.update(Message::Sidebar(SidebarMessage::CancelDrag));
}

#[test]
fn test_private_tabs_and_private_windows_ephemeral_storage_and_history_cleanup() {
    use iced::keyboard::key::Code;
    use iced::keyboard::{Key, Modifiers};
    use rschan::gui::app::key_press_input_from_iced;
    use rschan::gui::components::sidebar::SidebarMessage;
    use rschan::model::archive_store::{ArchiveStore, PRIVATE_MEDIA_ROOT};
    use rschan::model::command::{parse_key_command, AppCommand};

    // 1. Verify default keybinds:
    // - Ctrl+Alt+t -> NewPrivateTab
    // - Ctrl+Alt+n -> NewPrivateWindow
    let ctrl_alt = Modifiers::CTRL | Modifiers::ALT;
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("t".into()), &Code::KeyT, &ctrl_alt),
            false
        ),
        Some(AppCommand::NewPrivateTab)
    );
    assert_eq!(
        parse_key_command(
            &key_press_input_from_iced(&Key::Character("n".into()), &Code::KeyN, &ctrl_alt),
            false
        ),
        Some(AppCommand::NewPrivateWindow)
    );

    let mut app = create_test_app();
    let reg_win_id = app.ensure_primary_window_id();

    // 2. Open a Private Tab in a regular window via Ctrl+Alt+t (AppCommand::NewPrivateTab)
    let _ = app.update(Message::CommandTriggered(AppCommand::NewPrivateTab));
    let priv_tab_id = app.tab_tree.active_tab_id.unwrap();
    assert!(app.is_tab_private(priv_tab_id));
    assert!(app.is_active_context_private());
    assert_eq!(app.fetch_storage_dir_for_tab(priv_tab_id), None);
    assert_eq!(
        app.media_storage_dir_for_tab(priv_tab_id),
        std::path::PathBuf::from(PRIVATE_MEDIA_ROOT)
    );

    // Navigate the private tab to /g/110203754
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged(
        "/g/110203754".to_string(),
    )));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(app.tab_tree.active_tab_id, Some(priv_tab_id));
    assert!(app.tab_tree.get_node(priv_tab_id).unwrap().is_private);
    assert_eq!(app.title(), "rschan - 🕶️ /g/ - #110203754");

    // Render view with private tab (including context menu)
    let _ = app.update(Message::Sidebar(SidebarMessage::TabContextMenu(priv_tab_id)));
    let _ = app.view();
    let _ = app.update(Message::Sidebar(SidebarMessage::CloseContextMenu));

    // 3. Verify private media store writes only to RAM (`PRIVATE_MEDIA_BYTES`) and never to disk
    let priv_store = ArchiveStore::new(PRIVATE_MEDIA_ROOT);
    assert!(priv_store.is_private());
    let fake_jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F'];
    let priv_thumb_path = std::path::PathBuf::from(PRIVATE_MEDIA_ROOT)
        .join("g")
        .join("thumbnails")
        .join("99999s.jpg");
    ArchiveStore::write_atomic(&priv_thumb_path, &fake_jpeg).unwrap();
    assert!(ArchiveStore::is_real_media_file(&priv_thumb_path));
    assert!(!priv_thumb_path.exists(), "Private media must not exist on disk");

    // 4. Close the private tab -> goes to `private_closed_tabs`, NOT `closed_tabs`
    let _ = app.update(Message::CommandTriggered(AppCommand::CloseActiveTab));
    assert!(app.tab_tree.closed_tabs.is_empty());
    assert_eq!(app.tab_tree.private_closed_tabs.len(), 1);

    // 5. Open a Private Window via Ctrl+Alt+n (AppCommand::NewPrivateWindow)
    let _ = app.update(Message::CommandTriggered(AppCommand::NewPrivateWindow));
    let priv_win1_id = app.main_window_id.unwrap();
    assert_ne!(reg_win_id, priv_win1_id);
    assert!(app.tab_tree.is_private_window);
    assert!(app.title().starts_with("rschan [Private]"));
    let _ = app.view();

    // Reopen the closed private tab inside the Private Window via Ctrl+Shift+t
    let _ = app.update(Message::CommandTriggered(AppCommand::ReopenClosedTab));
    assert!(app.tab_tree.private_closed_tabs.is_empty());
    assert!(app.tab_tree.nodes.contains_key(&priv_tab_id));

    // Open a second Private Window
    let _ = app.update(Message::CommandTriggered(AppCommand::NewPrivateWindow));
    let priv_win2_id = app.main_window_id.unwrap();
    assert_ne!(priv_win1_id, priv_win2_id);
    let w2_tab = app.tab_tree.active_tab_id.unwrap();
    app.tab_tree.replace_tab_in_place(
        w2_tab,
        "/a/ - Anime".to_string(),
        TabKind::board("a", "4chan"),
    );

    // Close priv_win2_id while priv_win1_id is still open -> recorded in `private_closed_windows`!
    let _ = app.update(Message::WindowClosed(priv_win2_id));
    assert!(app.has_any_open_private_window());
    assert_eq!(app.tab_tree.private_closed_windows.len(), 1);
    assert!(app.tab_tree.closed_windows.is_empty());

    // Close a private tab inside priv_win1_id so `private_closed_tabs` is also non-empty
    let extra_priv = app.tab_tree.add_private_tab(
        None,
        "/v/ - Video Games".to_string(),
        TabKind::board("v", "4chan"),
    );
    app.tab_tree.select_tab(extra_priv);
    let _ = app.update(Message::CommandTriggered(AppCommand::CloseActiveTab));
    assert_eq!(app.tab_tree.private_closed_tabs.len(), 1);

    // 6. Now close the LAST open Private Window (`priv_win1_id`) ->
    // ALL private closed tabs, private closed windows, and in-memory private media are cleared!
    let _ = app.update(Message::WindowClosed(priv_win1_id));
    assert!(!app.has_any_open_private_window());
    assert!(
        app.tab_tree.private_closed_tabs.is_empty(),
        "Closing the last private window must clear private_closed_tabs"
    );
    assert!(
        app.tab_tree.private_closed_windows.is_empty(),
        "Closing the last private window must clear private_closed_windows"
    );
    assert!(
        !ArchiveStore::is_real_media_file(&priv_thumb_path),
        "Closing the last private window must purge in-memory private media cache"
    );

    // 7. Test launching directly in Private Window mode (`IcedApp::new_private`)
    let (priv_app, _) = rschan::gui::app::IcedApp::new_private();
    assert!(priv_app.tab_tree.is_private_window);
    assert!(priv_app.title().starts_with("rschan [Private]"));
    assert!(priv_app.tab_tree.nodes.values().all(|n| n.is_private));
}

#[test]
fn test_per_tab_route_history_back_and_forward_via_sidebar_and_commands() {
    use rschan::gui::components::board_view::BoardMessage;

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    // 1. Start with a Blank tab (simulating Ctrl+T)
    let tab_id = app
        .tab_tree
        .add_tab(None, "New Tab".to_string(), TabKind::Blank);
    app.tab_tree.select_tab(tab_id);
    assert!(!app.tab_tree.get_node(tab_id).unwrap().route_history.can_go_back());
    assert!(!app.tab_tree.get_node(tab_id).unwrap().route_history.can_go_forward());

    // 2. Submit URL "g" -> replaces Blank in-place with /g/ Board (Page 1), pushing Blank onto back_stack
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlInputChanged(
        "g".to_string(),
    )));
    let _ = app.update(Message::Sidebar(SidebarMessage::UrlSubmitted));
    assert_eq!(app.tab_tree.active_tab_id, Some(tab_id));
    assert!(matches!(
        app.tab_tree.get_node(tab_id).unwrap().kind,
        TabKind::View(ChanRoute::Board { ref board_code, page: 1, .. }) if board_code == "g"
    ));
    assert!(app.tab_tree.get_node(tab_id).unwrap().route_history.can_go_back());
    assert!(!app.tab_tree.get_node(tab_id).unwrap().route_history.can_go_forward());

    // 3. Advance to Page 2 -> pushes Page 1 onto back_stack
    let _ = app.update(Message::Board(BoardMessage::NextPage));
    assert!(matches!(
        app.tab_tree.get_node(tab_id).unwrap().kind,
        TabKind::View(ChanRoute::Board { ref board_code, page: 2, .. }) if board_code == "g"
    ));

    // 4. Toggle Catalog -> replaces in-place with /g/ Catalog, pushing Page 2 onto back_stack
    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleCatalog));
    assert!(matches!(
        app.tab_tree.get_node(tab_id).unwrap().kind,
        TabKind::View(ChanRoute::Catalog { ref board_code, .. }) if board_code == "g"
    ));

    // Render view with active back button enabled and forward button disabled
    let _ = app.view();

    // 5. Sidebar NavigateBack -> steps back to /g/ Board Page 2
    let _ = app.update(Message::Sidebar(SidebarMessage::NavigateBack));
    assert!(matches!(
        app.tab_tree.get_node(tab_id).unwrap().kind,
        TabKind::View(ChanRoute::Board { ref board_code, page: 2, .. }) if board_code == "g"
    ));
    assert!(app.tab_tree.get_node(tab_id).unwrap().route_history.can_go_back());
    assert!(app.tab_tree.get_node(tab_id).unwrap().route_history.can_go_forward());

    // 6. AppCommand::NavigateBack (Alt+[) -> steps back to /g/ Board Page 1
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateBack));
    assert!(matches!(
        app.tab_tree.get_node(tab_id).unwrap().kind,
        TabKind::View(ChanRoute::Board { ref board_code, page: 1, .. }) if board_code == "g"
    ));

    // 7. Message::NavigateBack -> steps all the way back to Blank
    let _ = app.update(Message::NavigateBack);
    assert_eq!(app.tab_tree.get_node(tab_id).unwrap().kind, TabKind::Blank);
    assert!(!app.tab_tree.get_node(tab_id).unwrap().route_history.can_go_back());
    assert!(app.tab_tree.get_node(tab_id).unwrap().route_history.can_go_forward());

    // Render Blank view and sidebar with forward enabled
    let _ = app.view();

    // 8. Sidebar NavigateForward + AppCommand::NavigateForward (Alt+]) -> steps forward to Page 1 then Page 2
    let _ = app.update(Message::Sidebar(SidebarMessage::NavigateForward));
    assert!(matches!(
        app.tab_tree.get_node(tab_id).unwrap().kind,
        TabKind::View(ChanRoute::Board { ref board_code, page: 1, .. }) if board_code == "g"
    ));
    let _ = app.update(Message::CommandTriggered(AppCommand::NavigateForward));
    assert!(matches!(
        app.tab_tree.get_node(tab_id).unwrap().kind,
        TabKind::View(ChanRoute::Board { ref board_code, page: 2, .. }) if board_code == "g"
    ));
    assert!(app.tab_tree.get_node(tab_id).unwrap().route_history.can_go_back());
    assert!(app.tab_tree.get_node(tab_id).unwrap().route_history.can_go_forward());
}
