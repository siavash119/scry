#![cfg(feature = "iced")]

mod common;
use common::create_test_app;

use scry_plugin_chan::gui::app::Message;
use scry_plugin_chan::gui::components::thread_view::ThreadViewMode;
use scry_plugin_chan::model::tab::{ChanTabKindExt, TabKind};

#[test]
fn test_container_tab_jk_navigation_and_images() {
    let mut app = create_test_app();

    // 1. Create a container tab with a child thread tab so BrowserShell routes to ChanPlugin::view_container
    let c1 = app.add_container(None, "Merged Threads");
    let t1 = app.add_tab(
        Some(c1),
        "/g/ - #100",
        TabKind::thread(
            "g".to_string(),
            100,
            "Post 100".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(c1);

    {
        let state = app.tab_mut(c1);
        state.set_merged_container_thread_ids(vec![t1]);
        state.set_merged_posts(vec![
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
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
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 101,
                    resto: 100,
                    com: Some("Post 101 text only".to_string()),
                    ..Default::default()
                },
                board_code: "g".to_string(),
                thread_no: 100,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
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
        ]);
        state.focus_item(0);
    }

    // 2. Render view: confirms container view with images renders cleanly without panic
    let _ = app.view();

    // 3. Test 'j' navigation (NavigateNext) moves from index 0 -> 1
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateNext);
    assert_eq!(app.tab(c1).focused_idx(), 1);

    // 4. Test 'j' navigation moves from index 1 -> 2
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateNext);
    assert_eq!(app.tab(c1).focused_idx(), 2);

    // 5. Test 'k' navigation (NavigatePrev) moves from index 2 -> 1
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigatePrev);
    assert_eq!(app.tab(c1).focused_idx(), 1);

    // 6. Test 'G' navigation (NavigateBottom) moves to last post (index 2)
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateBottom);
    assert_eq!(app.tab(c1).focused_idx(), 2);

    // 7. Test 'g' navigation (NavigateTop) moves to first post (index 0)
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateTop);
    assert_eq!(app.tab(c1).focused_idx(), 0);

    // 8. Test clicking a post card in container selects it
    let _ = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::PostFocused(2),
    ));
    assert_eq!(app.tab(c1).focused_idx(), 2);

    // 9. Test toggling media expansion in container via click
    let _ = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::ToggleExpandMedia(vec![100]),
    ));
    assert!(app.tab(c1).is_media_path_expanded(&[100]));
    let _ = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::ToggleExpandMedia(vec![100]),
    ));
    assert!(!app.tab(c1).is_media_path_expanded(&[100]));

    // 10. Test 'e' keybind (ToggleInlineExpand) expands selected post media in container tab
    app.tab_mut(c1).focus_item(0); // Post 100
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::ToggleInlineExpand);
    assert!(
        app.tab(c1).is_media_path_expanded(&[100]),
        "'e' key must expand selected post media in container tab"
    );
    // Pressing 'e' again collapses it
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::ToggleInlineExpand);
    assert!(
        !app.tab(c1).is_media_path_expanded(&[100]),
        "'e' key must collapse expanded post media in container tab"
    );

    // 11. Test 'E' keybind (ToggleAllInlineExpand) expands all images in container tab
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::ToggleAllInlineExpand);
    assert!(app.tab(c1).is_media_path_expanded(&[100]));
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::ToggleAllInlineExpand);
    assert!(app.tab(c1).is_media_expansion_empty());

    // 12. Test GIF playback on container tab
    let gif_post = scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
        post: scry_plugin_chan::model::api::post::Post {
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
    {
        let mut posts = app.tab(c1).merged_posts().to_vec();
        posts.push(gif_post);
        app.tab_mut(c1).set_merged_posts(posts);
    }
    app.tab_mut(c1).set_media_expanded_at_path(&[300], true);

    // Check that subscription detects expanded GIF in container tab and creates animation ticker
    let _sub = app.subscription();
    // Simulate animation tick
    let _ = app.send(Message::AnimationTick);
    let _ = app.view();
}

#[test]
fn test_merged_container_invalidates_when_children_change() {
    let mut app = create_test_app();

    // 1. Create a container tab
    let container_id = app.add_container(None, "Test Container");

    // 2. Add first child thread under container
    let t1 = app.add_tab(
        Some(container_id),
        "Thread 1",
        TabKind::thread(
            "g".to_string(),
            100,
            "Thread 1".to_string(),
            "4chan".to_string(),
        ),
    );

    // Initial switch to container tab
    let _ = app.select_tab(container_id);
    let _ = app.send_merged_loaded(
        container_id,
        Ok(vec![
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 100,
                    resto: 0,
                    sub: Some("T1 OP".to_string()),
                    ..Default::default()
                },
                board_code: "g".to_string(),
                thread_no: 100,
            },
        ]),
    );

    app.tab_mut(container_id).set_merged_container_thread_ids(vec![t1]);
    assert_eq!(app.tab(container_id).merged_posts().len(), 1);

    // 3. Add second child thread under container
    let t2 = app.add_tab(
        Some(container_id),
        "Thread 2",
        TabKind::thread(
            "g".to_string(),
            200,
            "Thread 2".to_string(),
            "4chan".to_string(),
        ),
    );

    // 4. Verify that collect_child_threads now returns both t1 and t2
    let child_threads = scry_plugin_chan::ChanPlugin::collect_child_threads(app.chan_topology(), container_id);
    let child_ids: Vec<_> = child_threads.iter().map(|t| t.tab_id).collect();
    assert_eq!(child_ids, vec![t1, t2]);

    // 5. Switching back to the container tab detects that merged_container_thread_ids != [t1, t2]
    // so it invalidates the old merged_posts and executes fetch_container
    let state = app.tab(container_id);
    assert_ne!(
        state.merged_container_thread_ids(),
        child_ids.as_slice(),
        "Cache must be detected as stale"
    );
}

#[test]
fn test_container_reply_nesting_and_actions() {
    let mut app = create_test_app();

    // 1. Create a container tab with a child thread tab
    let c1 = app.add_container(None, "Merged Threads Container");
    let t1 = app.add_tab(
        Some(c1),
        "/g/ - #500",
        TabKind::thread(
            "g".to_string(),
            500,
            "OP 500".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(c1);

    {
        let state = app.tab_mut(c1);
        state.set_merged_container_thread_ids(vec![t1]);
        state.set_merged_posts(vec![
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 500,
                    resto: 0,
                    com: Some("Original OP in merged container".to_string()),
                    ..Default::default()
                },
                board_code: "g".to_string(),
                thread_no: 500,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 501,
                    resto: 500,
                    com: Some("Reply to OP >>500".to_string()),
                    ..Default::default()
                },
                board_code: "g".to_string(),
                thread_no: 500,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 600,
                    resto: 0,
                    com: Some("Second thread OP >>501 in container".to_string()),
                    ..Default::default()
                },
                board_code: "v".to_string(),
                thread_no: 600,
            },
        ]);
    }
    app.ensure_comment_contents(c1);

    // 2. Click quote backlink on post 500 to nest reply 501
    let _ = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
            path: vec![500],
            target: scry_plugin_chan::model::api::post::QuoteTarget::Local(501),
        },
    ));

    assert!(
        app.tab(c1).nested_quotes().contains(&(vec![500], 501)),
        "Container state must contain nested quote (vec![500], 501)"
    );

    // 3. Render container view with nested reply
    let _view = app.view();
    drop(_view);

    // 4. Click again to unnest
    let _ = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
            path: vec![500],
            target: scry_plugin_chan::model::api::post::QuoteTarget::Local(501),
        },
    ));
    assert!(
        !app.tab(c1).nested_quotes().contains(&(vec![500], 501)),
        "Container state must remove unnested quote"
    );

    // 5. Test 'c' keybind (TogglePostNesting) on post 500 in container view
    app.tab_mut(c1).focus_item(0); // Post 500
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::TogglePostNesting);
    assert!(
        app.tab(c1).nested_quotes().contains(&(vec![500], 501)),
        "'c' keybind must toggle nesting of replies for selected post in container"
    );

    // 6. Test 'c' keybind again collapses nested replies
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::TogglePostNesting);
    assert!(
        !app.tab(c1).nested_quotes().contains(&(vec![500], 501)),
        "'c' keybind must collapse nested replies when toggled again"
    );

    // 7. Test CommentAction::Click on quote link >>500 inside post 501
    let _ = app.send(scry_plugin_chan::ChanViewMessage::PostStreamCommentAction {
        path: vec![501],
        post_no: 501,
        action: iced::widget::text_editor::Action::Click(
            iced::Point::new(10.0, 0.0),
            iced::advanced::mouse::click::Kind::Single,
        ),
    });
    let _view = app.view();
}

#[test]
fn test_viewing_posts_in_merged_container_updates_child_tab_unread_counts() {
    let mut app = create_test_app();

    // 1. Create a container tab
    let c1 = app.add_container(None, "My Container");

    // 2. Add two child thread tabs under container
    let t1 = app.add_tab(
        Some(c1),
        "/g/ - #100",
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    let t2 = app.add_tab(
        Some(c1),
        "/v/ - #200",
        TabKind::thread("v".to_string(), 200, "".to_string(), "4chan".to_string()),
    );

    // Populate t1 state (3 posts, 2 unread)
    {
        let state_t1 = app.tab_mut(t1);
        state_t1.set_thread_data(Some(scry_plugin_chan::model::api::Thread {
            posts: vec![
                scry_plugin_chan::model::api::post::Post {
                    no: 100,
                    resto: 0,
                    ..Default::default()
                },
                scry_plugin_chan::model::api::post::Post {
                    no: 101,
                    resto: 100,
                    ..Default::default()
                },
                scry_plugin_chan::model::api::post::Post {
                    no: 102,
                    resto: 100,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }));
        state_t1.seed_unread_from_badge(2, 0);
    }
    app.set_primary_badge(t1, 2);

    // Populate t2 state (3 posts, 2 unread)
    {
        let state_t2 = app.tab_mut(t2);
        state_t2.set_thread_data(Some(scry_plugin_chan::model::api::Thread {
            posts: vec![
                scry_plugin_chan::model::api::post::Post {
                    no: 200,
                    resto: 0,
                    ..Default::default()
                },
                scry_plugin_chan::model::api::post::Post {
                    no: 201,
                    resto: 200,
                    ..Default::default()
                },
                scry_plugin_chan::model::api::post::Post {
                    no: 202,
                    resto: 200,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }));
        state_t2.seed_unread_from_badge(2, 0);
    }
    app.set_primary_badge(t2, 2);

    // Cumulative unread count of container in sidebar is 4
    assert_eq!(app.tree().total_primary_count(c1), 4);

    // 3. Switch to container tab and populate merged_posts
    let _ = app.select_tab(c1);
    {
        let state_c1 = app.tab_mut(c1);
        state_c1.set_merged_container_thread_ids(vec![t1, t2]);
        state_c1.set_merged_posts(vec![
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 100,
                    resto: 0,
                    ..Default::default()
                },
                board_code: "g".to_string(),
                thread_no: 100,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 200,
                    resto: 0,
                    ..Default::default()
                },
                board_code: "v".to_string(),
                thread_no: 200,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 101,
                    resto: 100,
                    ..Default::default()
                },
                board_code: "g".to_string(),
                thread_no: 100,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 201,
                    resto: 200,
                    ..Default::default()
                },
                board_code: "v".to_string(),
                thread_no: 200,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 102,
                    resto: 100,
                    ..Default::default()
                },
                board_code: "g".to_string(),
                thread_no: 100,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 202,
                    resto: 200,
                    ..Default::default()
                },
                board_code: "v".to_string(),
                thread_no: 200,
            },
        ]);
    }

    // 4. Focus on index 2 (post 101 of thread 100)
    let _ = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::PostFocused(2),
    ));

    // Thread 100 was read up to post 101 (index 1 of 3 -> 1 unread remaining)
    assert_eq!(app.tree().nodes[&t1].badge.primary_count, 1);
    assert_eq!(app.tab(t1).unread_count(), 1);
    // Thread 200 has only seen post 200 (index 0 of 3 -> 2 unread remaining)
    assert_eq!(app.tree().nodes[&t2].badge.primary_count, 2);
    assert_eq!(app.tab(t2).unread_count(), 2);
    // Container cumulative unread is now 1 + 2 = 3
    assert_eq!(app.tree().total_primary_count(c1), 3);

    // 5. Scroll all the way to the bottom of the container (scroll_y = 1500.0 >= 2000 - 500 - 60)
    {
        let state_c1 = app.tab_mut(c1);
        let vw = state_c1.viewport_width();
        state_c1.set_content_height(2000.0);
        state_c1.set_viewport_size(vw, 500.0);
        state_c1.set_scroll_y(1500.0);
    }
    app.recompute_container_unread_counts(c1);

    // Both threads must now have unread_count = 0
    assert_eq!(app.tree().nodes[&t1].badge.primary_count, 0);
    assert_eq!(app.tab(t1).unread_count(), 0);
    assert_eq!(app.tree().nodes[&t2].badge.primary_count, 0);
    assert_eq!(app.tab(t2).unread_count(), 0);
    // Container cumulative unread is now 0
    assert_eq!(app.tree().total_primary_count(c1), 0);
}

#[test]
fn test_open_selected_from_container_focuses_correct_post_on_unvisited_thread() {
    let mut app = create_test_app();
    let temp_dir = app.chan().settings.storage_directory.clone();

    // 1. Create a container tab
    let c1 = app.add_container(None, "Container");

    // 2. Add a child thread tab under container that has NOT been visited yet
    let t1 = app.add_tab(
        Some(c1),
        "/g/ - #100",
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );

    // Save thread 100 to local archive cache with 3 posts: 100 (OP), 101, 102
    let thread_posts = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 100,
                resto: 0,
                sub: Some("OP".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 101,
                resto: 100,
                com: Some("Target Reply".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 102,
                resto: 100,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let json = serde_json::to_string(&thread_posts).unwrap();
    scry_plugin_chan::model::archive_store::ArchiveStore::new(&temp_dir).save_thread_json("g", 100, &json);

    // Ensure t1 has NOT been visited in tab_states (thread_data is None!)
    assert!(
        app.try_tab(t1)
            .map(|s| s.thread_data().is_none())
            .unwrap_or(true)
    );

    // 3. Select container tab c1 and populate merged_posts
    let _ = app.select_tab(c1);
    {
        let state_c1 = app.tab_mut(c1);
        state_c1.set_merged_container_thread_ids(vec![t1]);
        state_c1.set_merged_posts(vec![
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 100,
                    resto: 0,
                    ..Default::default()
                },
                board_code: "g".to_string(),
                thread_no: 100,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 101,
                    resto: 100,
                    ..Default::default()
                },
                board_code: "g".to_string(),
                thread_no: 100,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 102,
                    resto: 100,
                    ..Default::default()
                },
                board_code: "g".to_string(),
                thread_no: 100,
            },
        ]);

        // Focus post 101 (index 1) in container view
        state_c1.focus_item(1);
    }

    // 4. Press 'Shift+o' (OpenImageExternal) from container view to visit original post/thread
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::OpenImageExternal);

    // 5. Active tab must now be t1
    assert_eq!(app.active_tab_id(), Some(t1));

    // 6. Target post 101 must be focused (focused_idx = 1), NOT post 100 (focused_idx = 0)!
    let state_t1 = app.tab(t1);
    assert_eq!(state_t1.focused_idx(), 1, "focused_idx must be 1 for post 101!");
    assert_eq!(
        state_t1.thread_data().unwrap().posts[state_t1.focused_idx()].no,
        101
    );
}

#[test]
fn test_container_multi_level_nested_threads_unread_badge() {
    let mut tree = scry_plugin_chan::model::tab::TabTree::new();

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
    tree.nodes.get_mut(&t1).unwrap().badge.primary_count = 2;
    // t2 has 3 unread
    tree.nodes.get_mut(&t2).unwrap().badge.primary_count = 3;
    // t3 has 5 unread
    tree.nodes.get_mut(&t3).unwrap().badge.primary_count = 5;

    // Verify total_primary_count for each node:
    // t3 has no children -> 5
    assert_eq!(tree.total_primary_count(t3), 5);
    // t2 has t3 as child -> 3 + 5 = 8
    assert_eq!(tree.total_primary_count(t2), 8);
    // t1 has t2 as child -> 2 + 8 = 10
    assert_eq!(tree.total_primary_count(t1), 10);
    // Container c1 has all descendants -> 0 + 10 = 10
    assert_eq!(tree.total_primary_count(c1), 10);

    // Sidebar flattened representation check
    let flat = tree.flatten_visible();
    let flat_c1 = flat.iter().find(|item| item.id == c1).unwrap();
    assert_eq!(
        flat_c1.total_primary_count,
        10,
        "Container sidebar badge must show 10 across all nested levels"
    );

    let flat_t1 = flat.iter().find(|item| item.id == t1).unwrap();
    assert_eq!(flat_t1.total_primary_count, 10);

    let flat_t2 = flat.iter().find(|item| item.id == t2).unwrap();
    assert_eq!(flat_t2.total_primary_count, 8);
}

#[test]
fn test_container_unread_updates_when_past_child_thread_posts() {
    let mut app = create_test_app();

    // 1. Create a container tab
    let c1 = app.add_container(None, "My Container");

    // 2. Add two child thread tabs
    // t1: child thread whose posts end early
    let t1 = app.add_tab(
        Some(c1),
        "/g/ - #100",
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    // t2: child thread whose posts continue down
    let t2 = app.add_tab(
        Some(c1),
        "/v/ - #200",
        TabKind::thread("v".to_string(), 200, "".to_string(), "4chan".to_string()),
    );

    // Initial unread counts on nodes (unvisited tabs: tab_states have no thread_data)
    app.set_primary_badge(t1, 2);
    app.set_primary_badge(t2, 4);
    assert_eq!(app.tree().total_primary_count(c1), 6);

    // 3. Populate container merged posts:
    // Posts 100, 101 belong to t1 (all posts of t1)
    // Posts 200, 201, 202, 203 belong to t2
    let _ = app.select_tab(c1);
    {
        let state_c1 = app.tab_mut(c1);
        state_c1.set_merged_container_thread_ids(vec![t1, t2]);
        state_c1.set_merged_posts(vec![
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 100,
                    resto: 0,
                    ..Default::default()
                },
                board_code: "g".to_string(),
                thread_no: 100,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 101,
                    resto: 100,
                    ..Default::default()
                },
                board_code: "g".to_string(),
                thread_no: 100,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 200,
                    resto: 0,
                    ..Default::default()
                },
                board_code: "v".to_string(),
                thread_no: 200,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 201,
                    resto: 200,
                    ..Default::default()
                },
                board_code: "v".to_string(),
                thread_no: 200,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 202,
                    resto: 200,
                    ..Default::default()
                },
                board_code: "v".to_string(),
                thread_no: 200,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 203,
                    resto: 200,
                    ..Default::default()
                },
                board_code: "v".to_string(),
                thread_no: 200,
            },
        ]);
    }

    // 4. Focus post index 3 (post 201 of thread 200). We are way past all posts of t1 (posts 100, 101 are not in view)
    let _ = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::PostFocused(3),
    ));

    // t1 has no posts remaining after index 3 in the container -> unread_count MUST be 0 even if unvisited!
    assert_eq!(
        app.tree().nodes[&t1].badge.primary_count,
        0,
        "t1 unread count must update to 0 when we are past all its posts"
    );

    // t2 still has posts 202 and 203 remaining -> unread_count is 2
    assert_eq!(app.tree().nodes[&t2].badge.primary_count, 2);

    // Container cumulative unread is now 0 + 2 = 2
    assert_eq!(app.tree().total_primary_count(c1), 2);

    // 5. Press 'G' to go to the bottom of the container
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateBottom);
    app.recompute_container_unread_counts(c1);

    // All unreads must be 0
    assert_eq!(app.tree().nodes[&t1].badge.primary_count, 0);
    assert_eq!(app.tree().nodes[&t2].badge.primary_count, 0);
    assert_eq!(app.tree().total_primary_count(c1), 0);
}

#[test]
fn test_container_merged_view_images_only_gallery_mode_and_keybinds() {
    let mut app = create_test_app();

    // 1. Setup container with two child threads
    let c1 = app.add_container(None, "Tech Container");
    let t1 = app.add_tab(
        Some(c1),
        "/g/ - #100",
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    let t2 = app.add_tab(
        Some(c1),
        "/v/ - #200",
        TabKind::thread("v".to_string(), 200, "".to_string(), "4chan".to_string()),
    );

    let _ = app.select_tab(c1);
    {
        let state = app.tab_mut(c1);
        state.set_merged_container_thread_ids(vec![t1, t2]);
        state.set_merged_posts(vec![
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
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
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
                    no: 101,
                    resto: 100,
                    com: Some("Post 101 text only".to_string()),
                    ..Default::default()
                },
                board_code: "g".to_string(),
                thread_no: 100,
            },
            scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                post: scry_plugin_chan::model::api::post::Post {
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
        ]);
        state.focus_item(0);
    }

    // View renders cleanly with toolbar and search bar
    drop(app.view());

    // 2. Keybind 'o' (OpenSelected) expands inline
    assert!(app.tab(c1).is_media_expansion_empty());
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::OpenSelected);
    assert!(
        app.tab(c1).is_media_path_expanded(&[100]),
        "'o' key must expand selected post media inline in container"
    );
    // Pressing 'o' again collapses it
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::OpenSelected);
    assert!(
        !app.tab(c1).is_media_path_expanded(&[100]),
        "'o' key must collapse expanded media inline in container"
    );

    // 3. Keybind 'Shift+o' (OpenImageExternal) visits original post/thread
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::OpenImageExternal);
    assert_eq!(
        app.active_tab_id(),
        Some(t1),
        "'Shift+o' must visit and switch to the original thread tab"
    );
    assert_eq!(
        app.tab(t1).pending_target_post(),
        Some(100),
        "'Shift+o' must set pending target post to scroll to that post in thread view"
    );

    // Switch back to container tab
    let _ = app.select_tab(c1);

    // 4. Toggle Images Only ('i')
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::ToggleImagesOnly);
    assert_eq!(app.tab(c1).view_mode(), ThreadViewMode::ImagesOnly);

    // NavigateNext ('j') skips post 101 (text only) and steps directly to post 200 (index 2)
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateNext);
    assert_eq!(app.tab(c1).focused_idx(), 2);

    // 5. Toggle Gallery Mode ('v')
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::ToggleGallery);
    assert_eq!(app.tab(c1).view_mode(), ThreadViewMode::Gallery);

    // Gallery renders cleanly
    drop(app.view());

    // In Gallery mode, 'o' (OpenSelected) opens media in external application
    let _task = app.cmd(scry_plugin_chan::model::command::ChanCommand::OpenSelected);

    // In Gallery mode, 'Shift+o' visits original thread tab
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::OpenImageExternal);
    let active_now = app.tree().get_active_tab().unwrap();
    assert_eq!(active_now.title, "/v/ - #200");
}

#[test]
fn test_container_shift_o_jumps_in_same_merged_view() {
    use scry_plugin_chan::gui::components::container_merged_view::MergedPostItem;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::command::ChanCommand;

    let mut app = create_test_app();
    let c_id = app.add_container(None, "Merged Container");
    let t200 = app.add_tab(
        Some(c_id),
        "/g/ - #200",
        TabKind::thread(
            "g".to_string(),
            200,
            "OP 200".to_string(),
            "4chan".to_string(),
        ),
    );
    let t300 = app.add_tab(
        Some(c_id),
        "/g/ - #300",
        TabKind::thread(
            "g".to_string(),
            300,
            "OP 300".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(c_id);

    let p200 = Post {
        no: 200,
        resto: 0,
        com: Some("OP 200".to_string()),
        ..Default::default()
    };
    let p205 = Post {
        no: 205,
        resto: 200,
        com: Some(">>200 Reply 205".to_string()),
        ..Default::default()
    };
    let p300 = Post {
        no: 300,
        resto: 0,
        com: Some("OP 300".to_string()),
        ..Default::default()
    };

    {
        let state = app.tab_mut(c_id);
        state.set_merged_container_thread_ids(vec![t200, t300]);
        state.set_merged_posts(vec![
            MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                board_code: "g".to_string(),
                thread_no: 200,
                post: p200,
            },
            MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                board_code: "g".to_string(),
                thread_no: 200,
                post: p205,
            },
            MergedPostItem {
                site_id: scry_plugin_chan::model::api::SiteId::four_chan(),
                board_code: "g".to_string(),
                thread_no: 300,
                post: p300,
            },
        ]);
        state.focus_item(0);
        let _ = state.toggle_quote_at_path(vec![200], 205);
        state.set_focused_nested_path(Some(vec![200, 205]));
    }

    // When nested reply [200, 205] is selected in merged view, Shift+o (OpenImageExternal)
    // should jump to post 205 directly in the same merged view without switching tabs!
    let _ = app.cmd(ChanCommand::OpenImageExternal);

    assert_eq!(
        app.active_tab_id(),
        Some(c_id),
        "Must remain on the merged container tab"
    );
    let state = app.tab(c_id);
    assert_eq!(
        state.focused_idx(),
        1,
        "Must jump to post 205 (index 1) in same merged container view"
    );
    assert_eq!(
        state.focused_nested_path(), None,
        "focused_nested_path must be reset after visiting"
    );

    // Jump list recorded the jump, so JumpBackward (Ctrl+o) returns to post 200 with nested path
    let _ = app.cmd(ChanCommand::JumpBackward);
    let state = app.tab(c_id);
    assert_eq!(state.focused_idx(), 0, "Must jump back to post 200");
    assert_eq!(
        state.focused_nested_path(),
        Some(&[200, 205][..]),
        "Must restore nested path selection"
    );

    // JumpForward (Ctrl+i) moves forward to post 205 again
    let _ = app.cmd(ChanCommand::JumpForward);
    let state = app.tab(c_id);
    assert_eq!(state.focused_idx(), 1, "Must jump forward to post 205");
}
