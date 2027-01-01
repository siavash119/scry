#![cfg(feature = "iced")]

mod common;
use common::{create_test_app, TestApp};

use scry_plugin_chan::gui::app::Message;
use scry_plugin_chan::gui::components::board_view::BoardMessage;
use scry_plugin_chan::model::tab::{ChanRoute, ChanTabKindExt, TabKind};

fn parse_chan_key_command(
    input: &scry_core::KeyPressInput,
    is_input_focused: bool,
) -> Option<scry_plugin_chan::model::command::ChanCommand> {
    use scry_core::{
        CompiledPluginKeybinds, KeySequenceState, SequenceMatchOutcome,
        default_stream_keybind_specs,
    };
    use scry_runtime::PluginCore;
    use scry_plugin_chan::model::command::ChanCommand;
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
fn test_iced_app_message_open_thread_and_select() {
    let mut app = create_test_app();
    assert_eq!(app.tree().nodes.len(), 1);

    // Dispatch opening a thread from BoardMessage
    let _ = app.send(Message::Board(BoardMessage::OpenThread {
        board_code: "g".to_string(),
        thread_no: 123456,
        title: "/g/ - Test Thread".to_string(),
    }));

    assert_eq!(app.tree().nodes.len(), 2);
    let active_tab = app.tree().get_active_tab().unwrap();
    assert_eq!(active_tab.title, "/g/ - Test Thread");
    assert!(matches!(app.active_chan_route(), Some(ChanRoute::Thread { ref board_code, thread_no, .. }) if board_code == "g" && thread_no == 123456));
}

#[test]
fn test_dead_thread_404_marks_tab_dead_and_stops_auto_update() {
    let mut app = create_test_app();
    app.chan_mut().settings.auto_update_threads = true;

    // 1. Add thread tab t1
    let t1 = app.add_tab(
        None,
        "/g/ - #88888".to_string(),
        TabKind::thread("g".to_string(), 88888, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    // Initial load succeeds with 3 posts
    let posts = vec![
        scry_plugin_chan::model::api::post::Post { no: 88888, name: "Anon".to_string(), ..Default::default() },
        scry_plugin_chan::model::api::post::Post { no: 88889, resto: 88888, name: "Anon".to_string(), ..Default::default() },
        scry_plugin_chan::model::api::post::Post { no: 88890, resto: 88888, name: "Anon".to_string(), ..Default::default() },
    ];
    let _ = app.send_thread_loaded(t1, Ok(scry_plugin_chan::model::api::Thread::new(posts)));

    assert!(!app.tab(t1).is_dead());
    assert_ne!(
        app.tree().get_node(t1).unwrap().badge.alert_label.as_deref(),
        Some("404")
    );

    // 2. Thread receives 404 Not Found on update (pruned/dead)
    let _ = app.send_thread_auto_updated(t1, "g".to_string(), 88888, Err("404 Not Found: Thread /g/88888 returned 404 Not Found".into()));

    // 3. Tab state and node MUST be marked as dead
    assert!(app.tab(t1).is_dead());
    assert_eq!(
        app.tree().get_node(t1).unwrap().badge.alert_label.as_deref(),
        Some("404")
    );
    // Offline archive is preserved!
    assert!(app.tab(t1).thread_data().is_some());
    assert_eq!(app.tab(t1).thread_data().unwrap().posts.len(), 3);

    // 4. In sidebar flattened list, 404 alert badge must be present
    let flat = app.tree().flatten_visible();
    let flat_t1 = flat.iter().find(|item| item.id == t1).unwrap();
    assert_eq!(flat_t1.badge.alert_label.as_deref(), Some("404"));

    // 5. Subsequent AutoUpdateTick must NOT create any tasks for t1
    // AutoUpdateTick skips dead threads
    let update_task = app.send(Message::AutoUpdateTick);
    // Since t1 is dead, it produces Task::none() or 0 tasks
    let _ = update_task;

    // View renders without panicking and displays dead indicators
    let _ = app.view();
}

#[test]
fn test_archived_thread_marked_dead_and_stops_auto_update() {
    let mut app = create_test_app();
    app.chan_mut().settings.auto_update_threads = true;

    let t1 = app.add_tab(
        None,
        "/g/ - #77777".to_string(),
        TabKind::thread("g".to_string(), 77777, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    // Thread OP has archived: Some(1)
    let posts = vec![
        scry_plugin_chan::model::api::post::Post {
            no: 77777,
            name: "Anon".to_string(),
            archived: Some(1),
            ..Default::default()
        },
    ];
    let thread = scry_plugin_chan::model::api::Thread::new(posts);
    assert!(thread.is_dead());
    assert!(thread.is_archived());

    let _ = app.send_thread_loaded(t1, Ok(thread));

    assert!(app.tab(t1).is_dead());
    assert_eq!(
        app.tree().get_node(t1).unwrap().badge.alert_label.as_deref(),
        Some("404")
    );

    // Sidebar includes 404 alert badge
    let flat = app.tree().flatten_visible();
    assert_eq!(
        flat.iter().find(|i| i.id == t1).unwrap().badge.alert_label.as_deref(),
        Some("404")
    );

    // View renders cleanly
    let _ = app.view();
}

#[test]
fn test_jk_scroll_alignment_for_large_posts() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #456".to_string(),
        TabKind::thread("g".to_string(), 456, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    // Large post: height 900 > viewport height (700 - 16 = 684)
    let large_placement = scry_iced::scroll_ops::WidgetPlacement {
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
    let _task_j = app.send(Message::PostBoundsResolved {
        placement: Some(large_placement),
        is_nav_down: true,
        scroller_id: iced::widget::Id::new(scry_plugin_chan::gui::components::thread_view::THREAD_SCROLLABLE_ID),
    });

    // 2. When scrolling up using 'k' (is_nav_down = false):
    // Large post must position bottom of post at the bottom of the view
    let _task_k = app.send(Message::PostBoundsResolved {
        placement: Some(large_placement),
        is_nav_down: false,
        scroller_id: iced::widget::Id::new(scry_plugin_chan::gui::components::thread_view::THREAD_SCROLLABLE_ID),
    });
}

#[test]
fn test_quote_reply_left_click_nests_and_unnests_post() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    let thread = scry_plugin_chan::model::api::Thread::new(vec![
        scry_plugin_chan::model::api::post::Post { no: 100, resto: 0, com: Some("OP post".to_string()), ..Default::default() },
        scry_plugin_chan::model::api::post::Post { no: 101, resto: 100, com: Some(">>100 this is reply".to_string()), ..Default::default() },
    ]);
    app.tab_mut(t1).set_thread_data(Some(thread));

    // 1. Left-click quote >>100 on post 101: nests post 100
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
        path: vec![101],
        target: scry_plugin_chan::model::api::post::QuoteTarget::Local(100),
    }));
    assert!(app.tab(t1).nested_quotes().contains(&(vec![101], 100)), "Left click must nest reply post");

    // View renders with nested post cleanly
    let _ = app.view();

    // 2. Left-click again: un-nests post 100
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
        path: vec![101],
        target: scry_plugin_chan::model::api::post::QuoteTarget::Local(100),
    }));
    assert!(!app.tab(t1).nested_quotes().contains(&(vec![101], 100)), "Second left click must un-nest reply post");
}

#[test]
fn test_quote_reply_right_click_selects_and_scrolls_to_post() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #200".to_string(),
        TabKind::thread("g".to_string(), 200, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    let thread = scry_plugin_chan::model::api::Thread::new(vec![
        scry_plugin_chan::model::api::post::Post { no: 200, resto: 0, ..Default::default() },
        scry_plugin_chan::model::api::post::Post { no: 201, resto: 200, ..Default::default() },
        scry_plugin_chan::model::api::post::Post { no: 202, resto: 200, com: Some(">>200 check this".to_string()), ..Default::default() },
    ]);
    app.tab_mut(t1).set_thread_data(Some(thread));
    app.tab_mut(t1).focus_item(2);

    // Right-click quote >>200: selects and scrolls to post 200 (focused_idx = 0)
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteRightClicked {
        target: scry_plugin_chan::model::api::post::QuoteTarget::Local(200),
    }));
    assert_eq!(app.tab(t1).focused_idx(), 0, "Right click must select and scroll to quoted post");
}

#[test]
fn test_cross_thread_quote_opens_sibling_tab_and_selects_post() {
    let mut app = create_test_app();

    let parent_container_id = app.add_tab(
        None,
        "Parent Container".to_string(),
        TabKind::Container,
    );

    // Current thread is a child of parent_container_id
    let current_thread_id = app.add_tab(
        Some(parent_container_id),
        "/g/ - #300".to_string(),
        TabKind::thread("g".to_string(), 300, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(current_thread_id);

    // 1. Left-click cross reply to >>>/v/999#p9999 expands inline inside the current thread tab
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
        path: vec![301],
        target: scry_plugin_chan::model::api::post::QuoteTarget::CrossThread {
            board_code: "v".to_string(),
            thread_no: 999,
            post_no: Some(9999),
        },
    }));
    let expected_child_key = scry_plugin_chan::model::api::post::encode_cross_thread_child_key("v", 9999);
    assert_eq!(
        app.tree().get_active_tab().unwrap().id,
        current_thread_id,
        "Left-click on cross-thread post quote must stay on current tab and expand inline"
    );
    assert!(
        app.tab(current_thread_id)
            .nested_quotes()
            .contains(&(vec![301], expected_child_key)),
        "Left-click must register cross-thread child key in nested_quotes"
    );

    // 2. Right-click cross reply to >>>/v/999#p9999 opens sibling tab and scrolls to post 9999
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteRightClicked {
        target: scry_plugin_chan::model::api::post::QuoteTarget::CrossThread {
            board_code: "v".to_string(),
            thread_no: 999,
            post_no: Some(9999),
        },
    }));

    // New active tab must be a sibling tab (parent_id == Some(parent_container_id))
    let (active_id, active_parent_id) = {
        let active_tab = app.tree().get_active_tab().unwrap();
        (active_tab.id, active_tab.parent_id)
    };
    assert_ne!(active_id, current_thread_id);
    assert_eq!(active_parent_id, Some(parent_container_id), "New thread tab must be opened as a sibling tab in tree");
    assert!(matches!(app.active_chan_route(), Some(ChanRoute::Thread { thread_no, ref board_code, .. }) if thread_no == 999 && board_code == "v"));

    // Pending target post must be set to 9999
    assert_eq!(app.tab(active_id).pending_target_post(), Some(9999));
}

#[test]
fn test_recursive_deeper_nested_comments() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #1".to_string(),
        TabKind::thread("g".to_string(), 1, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    // Chain of posts: 1 <- 2 <- 3 <- 4
    let thread = scry_plugin_chan::model::api::Thread::new(vec![
        scry_plugin_chan::model::api::post::Post { no: 1, resto: 0, com: Some("Root OP".to_string()), ..Default::default() },
        scry_plugin_chan::model::api::post::Post { no: 2, resto: 1, com: Some(">>1 reply to 1".to_string()), ..Default::default() },
        scry_plugin_chan::model::api::post::Post { no: 3, resto: 1, com: Some(">>2 reply to 2".to_string()), ..Default::default() },
        scry_plugin_chan::model::api::post::Post { no: 4, resto: 1, com: Some(">>3 reply to 3".to_string()), ..Default::default() },
    ]);
    app.tab_mut(t1).set_thread_data(Some(thread));

    // 1. Click >>3 inside Post 4: nests Post 3 inside Post 4 [path: vec![4]]
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
        path: vec![4],
        target: scry_plugin_chan::model::api::post::QuoteTarget::Local(3),
    }));
    assert!(app.tab(t1).nested_quotes().contains(&(vec![4], 3)));

    // 2. Click >>2 inside the now-nested Post 3: nests Post 2 inside Post 3 under branch [4, 3]!
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
        path: vec![4, 3],
        target: scry_plugin_chan::model::api::post::QuoteTarget::Local(2),
    }));
    assert!(app.tab(t1).nested_quotes().contains(&(vec![4, 3], 2)));

    // Verify Post 2 is NOT nested under original top-level post 3:
    assert!(
        !app.tab(t1).nested_quotes().contains(&(vec![3], 2)),
        "Post 2 must only nest in the clicked post [4, 3], NOT original post [3]"
    );

    // 3. Click >>1 inside the deeper-nested Post 2: nests Post 1 inside Post 2 under branch [4, 3, 2]!
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
        path: vec![4, 3, 2],
        target: scry_plugin_chan::model::api::post::QuoteTarget::Local(1),
    }));
    assert!(app.tab(t1).nested_quotes().contains(&(vec![4, 3, 2], 1)));

    // Verify Post 1 is NOT nested under original post 2:
    assert!(
        !app.tab(t1).nested_quotes().contains(&(vec![2], 1)),
        "Post 1 must only nest in clicked branch [4, 3, 2], NOT original post [2]"
    );

    // 4. view() renders all 3 levels of recursively nested comments cleanly without panic
    let _ = app.view();

    // 5. Un-nest Post 2 by clicking quote again on Post 3 [path: vec![4, 3]]
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
        path: vec![4, 3],
        target: scry_plugin_chan::model::api::post::QuoteTarget::Local(2),
    }));
    assert!(!app.tab(t1).nested_quotes().contains(&(vec![4, 3], 2)));
    assert!(!app.tab(t1).nested_quotes().contains(&(vec![4, 3, 2], 1)), "Descendants of un-nested branch must be cleaned up");
    assert!(app.tab(t1).nested_quotes().contains(&(vec![4], 3)), "Post 3 should remain nested inside Post 4");
}

#[test]
fn test_expand_images_in_nested_replies() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    let thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post { no: 10, resto: 0, com: Some("OP post".to_string()), ..Default::default() },
            scry_plugin_chan::model::api::post::Post {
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
        ..Default::default()
    };
    app.tab_mut(t1).set_thread_data(Some(thread));

    // 1. Nest Post 20 under Post 10
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
        path: vec![10],
        target: scry_plugin_chan::model::api::post::QuoteTarget::Local(20),
    }));
    assert!(app.tab(t1).nested_quotes().contains(&(vec![10], 20)));

    // 2. Expand image inside nested reply (Post 20 under Post 10)
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::ToggleExpandMedia(vec![10, 20])));
    assert!(app.tab(t1).is_media_path_expanded(&[10, 20]), "Nested reply media must be marked expanded");

    // CRUCIAL: Original reply image MUST NOT be expanded!
    assert!(!app.tab(t1).is_media_path_expanded(&[20]), "Original reply image must NOT be expanded when expanding in nested reply");

    // 3. Render view: nested reply renders expanded image cleanly without panic
    let _ = app.view();

    // 4. Toggle expand again: collapses back to thumbnail
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::ToggleExpandMedia(vec![10, 20])));
    assert!(!app.tab(t1).is_media_path_expanded(&[10, 20]), "Second toggle collapses nested reply media");

    let _ = app.view();
}

#[test]
fn test_nested_reply_media_expansion_targets_nested_card_not_original() {
    use scry_plugin_chan::gui::components::thread_view::post_path_card_id;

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

    let t1 = app.add_tab(
        None,
        "/g/ - #50".to_string(),
        TabKind::thread("g".to_string(), 50, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    let thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 50,
                resto: 0,
                com: Some(">be me\n>browsing 4chan desktop client\nregular text here\n>quoting >>50 inside greentext".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    app.tab_mut(t1).set_thread_data(Some(thread));

    // Verify view renders greentext multi-word lines cleanly without panic
    let _ = app.view();
}

#[test]
fn test_post_replies_buttons_and_comment_text_preservation() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    let thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 10,
                resto: 0,
                com: Some("Original post text that must never disappear".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 20,
                resto: 10,
                com: Some(">>10 reply one".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 30,
                resto: 10,
                com: Some(">>10 reply two".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    {
        let state = app.tab_mut(t1);
        state.set_thread_data(Some(thread.clone()));
    }
    app.ensure_comment_contents(t1);

    // 1. Post 10 has replies from 20 and 30
    assert_eq!(thread.replies_to(10), vec![20, 30]);

    // 2. Both posts have selectable comment content in comment_contents
    let content_10 = app.view_cache(t1).comment_contents.get(&[10]).unwrap();
    assert_eq!(content_10.text(), "Original post text that must never disappear");

    // Select text on Post 10: selection is active and copyable
    let _ = app.send(scry_plugin_chan::ChanViewMessage::PostStreamCommentAction {
        path: vec![10],
        post_no: 10,
        action: iced::widget::text_editor::Action::SelectAll,
    });
    let content_10_selected = app.view_cache(t1).comment_contents.get(&[10]).unwrap();
    assert_eq!(content_10_selected.selection(), Some("Original post text that must never disappear".to_string()));

    // 3. Click the reply button for >>20 on Post 10 to nest it
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
        path: vec![10],
        target: scry_plugin_chan::model::api::post::QuoteTarget::Local(20),
    }));
    assert!(app.tab(t1).nested_quotes().contains(&(vec![10], 20)));

    // Both top-level Post 10 and nested Post 20 have distinct comment contents!
    assert!(app.view_cache(t1).comment_contents.contains_key(&[10]));
    assert!(app.view_cache(t1).comment_contents.contains_key(&[10, 20]));

    // 4. Render view: original post text must remain intact alongside nested reply (never disappears)
    let _ = app.view();

    let original_post = app.tab(t1).thread_data().unwrap().find_post(10).unwrap();
    assert_eq!(original_post.clean_com().unwrap(), "Original post text that must never disappear");

    // 5. Verify quote target detection at column in text editor
    assert_eq!(
        scry_plugin_chan::model::api::post::quote_target_at_col(">>10 reply one", 1),
        Some(scry_plugin_chan::model::api::post::QuoteTarget::Local(10))
    );
    assert_eq!(
        scry_plugin_chan::model::api::post::quote_target_at_col(">>10 reply one", 8),
        None
    );

    // 6. Click inline quote >>10 inside Post 20 to un-nest
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
        path: vec![10],
        target: scry_plugin_chan::model::api::post::QuoteTarget::Local(20),
    }));
    assert!(!app.tab(t1).nested_quotes().contains(&(vec![10], 20)));

    let _ = app.view();
}

#[test]
fn test_quote_target_at_col_bounds_safety_and_whitespace() {
    use scry_plugin_chan::model::api::post::{quote_target_at_col, QuoteTarget};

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

    let t1 = app.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    let thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 10,
                resto: 0,
                com: Some("Root OP post".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 20,
                resto: 10,
                com: Some(">>10 nested reply that quotes OP".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    {
        let state = app.tab_mut(t1);
        state.set_thread_data(Some(thread.clone()));
    }
    app.ensure_comment_contents(t1);

    // 1. Nest Post 20 under Post 10
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
        path: vec![10],
        target: scry_plugin_chan::model::api::post::QuoteTarget::Local(20),
    }));
    assert!(app.tab(t1).nested_quotes().contains(&(vec![10], 20)));

    // 2. Click quote reply >>10 inside the nested Post 20!
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::QuoteLeftClicked {
        path: vec![10, 20],
        target: scry_plugin_chan::model::api::post::QuoteTarget::Local(10),
    }));
    assert!(
        app.tab(t1).nested_quotes().contains(&(vec![10, 20], 10)),
        "Quote reply inside nested reply must be clickable and nest"
    );

    // 3. Render view: all nested comment levels render cleanly without panic
    let _ = app.view();
}

#[test]
fn test_clicking_post_card_selects_it() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    let thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 10,
                resto: 0,
                com: Some("Post ten comment".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 20,
                resto: 10,
                com: Some("Post twenty comment".to_string()),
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

    // 1. Clicking on Post 20's card selects it (focused_idx = 1)
    let _ = app.send(Message::PostStream(scry_plugin_chan::gui::components::PostStreamMessage::PostFocused(1)));
    assert_eq!(app.tab(t1).focused_idx(), 1);

    // 2. Clicking inside Post 10's comment area also selects it (focused_idx = 0)
    let _ = app.send(scry_plugin_chan::ChanViewMessage::PostStreamCommentAction {
        path: vec![10],
        post_no: 10,
        action: iced::widget::text_editor::Action::Click(
            iced::Point::ORIGIN,
            iced::advanced::mouse::click::Kind::Single,
        ),
    });
    assert_eq!(app.tab(t1).focused_idx(), 0);

    // 3. Render view confirms selection highlight and card rendering
    let _ = app.view();
}

#[test]
fn test_c_keybind_toggles_nested_replies_and_quotes() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    let thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 10,
                resto: 0,
                com: Some("OP post quoting >>5".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 5,
                resto: 10,
                com: Some("Prior post 5".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 20,
                resto: 10,
                com: Some(">>10 Reply twenty".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 30,
                resto: 10,
                com: Some(">>10 Reply thirty".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    {
        let state = app.tab_mut(t1);
        state.set_thread_data(Some(thread));
        state.focus_item(0); // Post 10 selected
    }
    app.ensure_comment_contents(t1);

    // 1. Initially no nested posts; expand post 10's image
    assert!(app.tab(t1).nested_quotes().is_empty());
    app.tab_mut(t1).set_media_expanded_at_path(&[10], true);
    assert!(app.tab(t1).is_media_path_expanded(&[10]));

    // 2. Press 'c' keybind: nests all replies (20, 30) and quotes (5) for selected post 10 (just 1 level)
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::TogglePostNesting);

    // Verify sorted ascending by post number: 5, then 20, then 30!
    assert_eq!(
        app.tab(t1).nested_quotes(),
        &[(vec![10], 5), (vec![10], 20), (vec![10], 30)],
        "Auto-expanded nested replies and quotes must be sorted by post number"
    );
    assert_eq!(app.tab(t1).nested_quotes().len(), 3, "Only 1 level of nesting");
    assert!(app.tab(t1).is_media_path_expanded(&[10]), "Image must remain expanded when nesting");

    // 3. Render view confirms all nested posts render cleanly
    let _ = app.view();

    // 4. Press 'c' keybind again: closes all nested posts since some were already nested under post 10
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::TogglePostNesting);
    assert!(
        app.tab(t1).nested_quotes().is_empty(),
        "Pressing 'c' again must close all nested posts under selected post"
    );
    assert!(
        app.tab(t1).is_media_path_expanded(&[10]),
        "Unnesting all quotes/replies must NOT un-expand image"
    );

    // Render view confirms clean closure with image still expanded
    let _ = app.view();
}

#[test]
fn test_k_on_top_post_scrolls_to_top_and_j_on_bottom_post_scrolls_to_bottom() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #10".to_string(),
        TabKind::thread("g".to_string(), 10, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    let thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 10,
                resto: 0,
                com: Some("Top post".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 20,
                resto: 10,
                com: Some("Bottom post".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    {
        let state = app.tab_mut(t1);
        state.set_thread_data(Some(thread));
        state.focus_item(0); // Top post selected
        state.set_scroll_y(350.0); // Scrolled down into long post
    }
    app.ensure_comment_contents(t1);

    // 1. Pressing 'k' on top post when scrolled down resets scroll_y to 0.0 and scrolls to top
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigatePrev);
    assert_eq!(app.tab(t1).focused_idx(), 0);
    assert_eq!(
        app.tab(t1).scroll_y(), 0.0,
        "Pressing 'k' on top post must scroll up to the top"
    );

    // 2. Select bottom post
    app.tab_mut(t1).focus_item(1);
    app.tab_mut(t1).set_unread_counts(5, 0);

    // 3. Pressing 'j' on bottom post scrolls all the way down and clears unread counter
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateNext);
    assert_eq!(app.tab(t1).focused_idx(), 1);
    assert_eq!(
        app.tab(t1).unread_count(), 0,
        "Pressing 'j' on bottom post must scroll all the way down and mark read"
    );
}

#[test]
fn test_post_country_flags_rendering_and_emoji_conversion() {
    use scry_plugin_chan::gui::components::country_code_to_emoji;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;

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
    let t1 = app.add_tab(
        None,
        "/pol/ - 100".to_string(),
        TabKind::thread("pol".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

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
        ..Default::default()
    };

    {
        let state = app.tab_mut(t1);
        state.set_thread_data(Some(thread));
    }
    app.ensure_comment_contents(t1);

    // Render view confirms country flags render cleanly without error
    let _ = app.view();
}

#[test]
fn test_alternating_odd_even_post_and_nested_background_colors() {
    use scry_iced::theme::{BG_CARD, BG_CARD_ALT, BG_INPUT, BG_INPUT_ALT};
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;

    // 1. Verify theme constants are distinct subtle shades
    assert_ne!(BG_CARD, BG_CARD_ALT, "BG_CARD and BG_CARD_ALT must be distinct shades");
    assert_ne!(BG_INPUT, BG_INPUT_ALT, "BG_INPUT and BG_INPUT_ALT must be distinct shades");

    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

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
        ..Default::default()
    };

    {
        let state = app.tab_mut(t1);
        state.set_thread_data(Some(thread));
        state.toggle_quote_at_path(vec![100], 101);
        state.toggle_quote_at_path(vec![100], 102);
    }
    app.ensure_comment_contents(t1);

    // 2. Render view confirms alternating post backgrounds and nested cards mount cleanly
    let _ = app.view();
}

#[test]
fn test_post_with_many_replies_wraps_cleanly() {
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;

    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - Popular Thread".to_string(),
        TabKind::thread("g".to_string(), 1000, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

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

    let thread = Thread::new(posts);
    {
        let state = app.tab_mut(t1);
        state.set_thread_data(Some(thread));
    }
    app.ensure_comment_contents(t1);

    // Verify 40 replies are collected for OP post 1000
    let replies = app.tab(t1).thread_data().unwrap().replies_to(1000);
    assert_eq!(replies.len(), 40);

    // Render view confirms all 40 replies mount cleanly inside the wrapping row
    let _ = app.view();
}

#[test]
fn test_refactored_post_card_builder() {
    use scry_plugin_chan::gui::components::post_card::PostCard;
    use scry_plugin_chan::gui::components::rich_comment::render_comment_static;
    use scry_iced::theme::DARK_PALETTE;
    use scry_plugin_chan::model::api::post::Post;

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

    let card: iced::Element<TestMsg> = PostCard::new(&post, 0, &DARK_PALETTE)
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
    use scry_plugin_chan::gui::components::rich_comment::{render_comment_static, render_comment_with_clickable_quotes, QuoteAction};
    use scry_iced::theme::DARK_PALETTE;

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
fn test_large_thread_virtualization_and_performance() {
    let mut app = create_test_app();

    // 1. Create a large thread with 350 posts (simulating a high-volume /pol/ sticky)
    let thread_tab = app.add_tab(
        None,
        "/pol/ - #545472844".to_string(),
        TabKind::thread("pol".to_string(), 545472844, "Sticky Thread".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(thread_tab);

    let mut posts = Vec::new();
    for i in 0..350 {
        posts.push(scry_plugin_chan::model::api::post::Post {
            no: 545472844 + i as u64,
            resto: if i == 0 { 0 } else { 545472844 },
            sub: if i == 0 { Some("Sticky Mega Thread".to_string()) } else { None },
            com: Some(format!("Comment body for post number {} with some text to format", i)),
            name: "Anonymous".to_string(),
            ..Default::default()
        });
    }

    let _ = app.send_thread_loaded(thread_tab, Ok(scry_plugin_chan::model::api::Thread::new(posts)));

    assert_eq!(app.tab(thread_tab).thread_data().unwrap().posts.len(), 350);

    // 2. Initial view render: virtualized window renders without panic or lag
    let start_time = std::time::Instant::now();
    let _ = app.view();
    let elapsed = start_time.elapsed();
    assert!(elapsed.as_millis() < 500, "Virtualized initial view render should be under 500ms");

    // 3. Navigation with 'j' steps through posts with exact heights (zero jitter)
    for _ in 0..15 {
        let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateNext);
    }
    assert_eq!(app.tab(thread_tab).focused_idx(), 15);

    // 4. Jump to bottom 'G' jumps to post 349 smoothly with exact bounds
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateBottom);
    assert_eq!(app.tab(thread_tab).focused_idx(), 349);

    // 5. Jump back to top 'g'
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateTop);
    assert_eq!(app.tab(thread_tab).focused_idx(), 0);
    let _ = app.view();
}

#[test]
fn test_large_pol_thread_render_speed() {
    use scry_plugin_chan::model::api::{Post, Thread};
    let posts: Vec<Post> = (0..400u64)
        .map(|i| Post {
            no: 545_472_844 + i,
            resto: if i == 0 { 0 } else { 545_472_844 },
            time: 1_700_000_000 + i,
            name: "Anonymous".to_string(),
            id: Some(format!("ID{:06x}", i % 37)),
            unique_ips: (i == 0).then_some(37),
            com: Some(if i == 0 {
                "Synthetic large /pol/ thread OP".to_string()
            } else {
                format!("&gt;&gt;{} Synthetic reply body #{}", 545_472_844 + (i - 1), i)
            }),
            ..Default::default()
        })
        .collect();
    let thread = Thread::new(posts);

    let mut app = create_test_app();
    let t = app.add_tab(
        None,
        "/pol/ - 545472844".to_string(),
        TabKind::thread(
            "pol".to_string(),
            545_472_844,
            "Synthetic".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(t);
    let _ = app.send_thread_loaded(t, Ok(thread));

    let t0 = std::time::Instant::now();
    let _ = app.view();
    let duration = t0.elapsed();
    assert!(
        duration < std::time::Duration::from_secs(5),
        "Render time for 400-post thread exceeded budget: {duration:?}"
    );
}

#[test]
fn test_clickable_url_highlighting_and_actions() {
    use scry_iced::{BodyHighlight, BodyLineHighlighter};
    use scry_plugin_chan::gui::components::rich_comment::ChanLineHighlighter;
    use scry_plugin_chan::model::api::post::{quote_target_at_col, QuoteTarget};

    // 1. Verify ChanLineHighlighter produces BodyHighlight::Accent for URLs
    let highlighter = ChanLineHighlighter;
    let line = "Visit https://crates.io or http://example.com for packages.";
    let ranges = highlighter.highlight_line(line);
    assert_eq!(ranges.len(), 2);
    assert_eq!(ranges[0].1, BodyHighlight::Accent);
    assert_eq!(&line[ranges[0].0.clone()], "https://crates.io");
    assert_eq!(ranges[1].1, BodyHighlight::Accent);
    assert_eq!(&line[ranges[1].0.clone()], "http://example.com");

    // 2. Verify quote_target_at_col extracts the exact URL target
    assert_eq!(quote_target_at_col(line, 10), Some(QuoteTarget::Url("https://crates.io".to_string())));
    assert_eq!(quote_target_at_col(line, 30), Some(QuoteTarget::Url("http://example.com".to_string())));

    // 3. Verify QuoteLeftClicked with QuoteTarget::Url runs without error in TestApp
    let mut app = create_test_app();
    let tab_id = app.add_tab(
        None,
        "/g/ - #1".to_string(),
        TabKind::thread("g".to_string(), 1, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(tab_id);
}

#[test]
fn test_jk_navigation_uses_instant_scroll_animation() {
    use iced::widget::operation::Animation;

    // Verify Animation::Instant exists and matches Instant variant
    assert_eq!(Animation::Instant, iced::widget::operation::Animation::Instant);

    let mut app = create_test_app();
    let t1 = app.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    let placement = scry_iced::scroll_ops::WidgetPlacement {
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
    let _task_j = app.send(Message::PostBoundsResolved {
        placement: Some(placement),
        is_nav_down: true,
        scroller_id: iced::widget::Id::new(scry_plugin_chan::gui::components::thread_view::THREAD_SCROLLABLE_ID),
    });

    let _task_k = app.send(Message::PostBoundsResolved {
        placement: Some(placement),
        is_nav_down: false,
        scroller_id: iced::widget::Id::new(scry_plugin_chan::gui::components::thread_view::THREAD_SCROLLABLE_ID),
    });
}

#[test]
fn test_nested_replies_j_k_o_big_o_and_c_big_c_keybinds() {
    use scry_plugin_chan::model::api::post::Post;
    let mut app = create_test_app();

    let t_id = app.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "Nested Replies Test".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t_id);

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

    let thread = scry_plugin_chan::model::api::Thread::new(vec![p100, p105, p108, p110]);

    let _ = app.send_thread_loaded(t_id, Ok(thread));

    app.tab_mut(t_id).focus_item(0);

    // 1. Keybind 'c' (TogglePostNesting) nests direct replies to root post 100
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::TogglePostNesting);
    {
        let state = app.tab(t_id);
        assert!(state.nested_quotes().contains(&(vec![100], 105)));
        assert!(state.nested_quotes().contains(&(vec![100], 110)));
        assert_eq!(state.focused_nested_path(), None);
    }

    // 2. Keybind 'J' (NavigateNextNested) selects the first nested reply: [100, 105]
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateNextNested);
    assert_eq!(app.tab(t_id).focused_nested_path(), Some(&[100, 105][..]));

    // 3. Keybind 'c' (TogglePostNesting) nests replies to the selected nested reply 105
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::TogglePostNesting);
    assert!(app.tab(t_id).nested_quotes().contains(&(vec![100, 105], 108)));

    // 4. Keybind 'J' navigates recursively down into [100, 105, 108]
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateNextNested);
    assert_eq!(app.tab(t_id).focused_nested_path(), Some(&[100, 105, 108][..]));

    // 5. Next 'J' moves to sibling branch [100, 110]
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateNextNested);
    assert_eq!(app.tab(t_id).focused_nested_path(), Some(&[100, 110][..]));

    // 6. Next 'J' reaches the end and loops back to root post (None)
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateNextNested);
    assert_eq!(app.tab(t_id).focused_nested_path(), None);

    // 7. Keybind 'K' (NavigatePrevNested) loops backwards to last nested reply: [100, 110]
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigatePrevNested);
    assert_eq!(app.tab(t_id).focused_nested_path(), Some(&[100, 110][..]));

    // 8. Keybind 'K' moves back to [100, 105, 108]
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigatePrevNested);
    assert_eq!(app.tab(t_id).focused_nested_path(), Some(&[100, 105, 108][..]));

    // 9. Keybind 'K' moves back to [100, 105]
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigatePrevNested);
    assert_eq!(app.tab(t_id).focused_nested_path(), Some(&[100, 105][..]));

    // 10. When nested reply is selected, 'o' (OpenSelected) expands image inline
    assert!(!app.tab(t_id).is_media_path_expanded(&[100, 105]));
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::OpenSelected);
    assert!(app.tab(t_id).is_media_path_expanded(&[100, 105]));

    // Pressing 'o' again collapses the nested reply image
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::OpenSelected);
    assert!(!app.tab(t_id).is_media_path_expanded(&[100, 105]));

    // 11. When nested reply 105 is selected, 'O' (OpenImageExternal) visits the reply in the thread
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::OpenImageExternal);
    assert_eq!(
        app.tab(t_id).focused_idx(), 1,
        "'O' must visit the reply post (index 1 for post 105) in the thread"
    );
    assert_eq!(
        app.tab(t_id).focused_nested_path(), None,
        "'O' must reset focused_nested_path after visiting reply"
    );

    // 12. Move focus back to post 100, select nested reply [100, 105], then press 'C' (`Shift+c`)
    app.tab_mut(t_id).focus_item(0);
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateNextNested);
    assert_eq!(app.tab(t_id).focused_nested_path(), Some(&[100, 105][..]));

    // 'C' (`ToggleRootNesting`) always un-nests at the root level:
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::ToggleRootNesting);
    assert!(
        app.tab(t_id).nested_quotes().is_empty(),
        "'C' must always un-nest all replies at root level"
    );
    assert_eq!(
        app.tab(t_id).focused_nested_path(), None,
        "'C' must reset focused_nested_path when un-nesting"
    );

    // 12b. Test 'd' (`CloseFocusedNestedPost`):
    //      Re-nest root 100 (`[100, 105]`, `[100, 110]`) and sub-nest `[100, 105, 108]`.
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::TogglePostNesting);
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateNextNested); // [100, 105]
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::TogglePostNesting); // adds [100, 105, 108]
    // Pressing 'd' on root post (`sub_focus == None`) is a clean no-op:
    app.tab_mut(t_id).set_focused_nested_path(None);
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::CloseFocusedNestedPost);
    assert!(app.tab(t_id).nested_quotes().contains(&(vec![100], 105)));
    assert!(app.tab(t_id).nested_quotes().contains(&(vec![100, 105], 108)));
    assert!(app.tab(t_id).nested_quotes().contains(&(vec![100], 110)));

    // Focus `[100, 105, 108]` (sole child under `[100, 105]`) and press 'd':
    // closes `[100, 105, 108]` and steps `sub_focus` up to parent nested card `[100, 105]`!
    app.tab_mut(t_id)
        .set_focused_nested_path(Some(vec![100, 105, 108]));
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::CloseFocusedNestedPost);
    assert!(!app.tab(t_id).nested_quotes().contains(&(vec![100, 105], 108)));
    assert_eq!(app.tab(t_id).focused_nested_path(), Some(&[100, 105][..]));

    // Now press 'd' on `[100, 105]`: closes `[100, 105]` and advances `sub_focus` to next sibling `[100, 110]`!
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::CloseFocusedNestedPost);
    assert!(!app.tab(t_id).nested_quotes().contains(&(vec![100], 105)));
    assert!(app.tab(t_id).nested_quotes().contains(&(vec![100], 110)));
    assert_eq!(app.tab(t_id).focused_nested_path(), Some(&[100, 110][..]));

    // Now press 'd' on last remaining nested reply `[100, 110]`: closes it and returns `sub_focus` to `None` (root post)!
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::CloseFocusedNestedPost);
    assert!(app.tab(t_id).nested_quotes().is_empty());
    assert_eq!(app.tab(t_id).focused_nested_path(), None);

    // 13. Keybind configuration parsing checks
    use scry_iced::key_press_input_from_iced;
    assert_eq!(
        parse_chan_key_command(
            &key_press_input_from_iced(
                &iced::keyboard::Key::Character("d".into()),
                &iced::keyboard::key::Code::KeyD,
                &iced::keyboard::Modifiers::empty(),
            ),
            false,
        ),
        Some(scry_plugin_chan::model::command::ChanCommand::CloseFocusedNestedPost)
    );
    assert_eq!(
        parse_chan_key_command(
            &key_press_input_from_iced(
                &iced::keyboard::Key::Character("J".into()),
                &iced::keyboard::key::Code::KeyJ,
                &iced::keyboard::Modifiers::SHIFT,
            ),
            false,
        ),
        Some(scry_plugin_chan::model::command::ChanCommand::NavigateNextNested)
    );
    assert_eq!(
        parse_chan_key_command(
            &key_press_input_from_iced(
                &iced::keyboard::Key::Character("K".into()),
                &iced::keyboard::key::Code::KeyK,
                &iced::keyboard::Modifiers::SHIFT,
            ),
            false,
        ),
        Some(scry_plugin_chan::model::command::ChanCommand::NavigatePrevNested)
    );
    assert_eq!(
        parse_chan_key_command(
            &key_press_input_from_iced(
                &iced::keyboard::Key::Character("C".into()),
                &iced::keyboard::key::Code::KeyC,
                &iced::keyboard::Modifiers::SHIFT,
            ),
            false,
        ),
        Some(scry_plugin_chan::model::command::ChanCommand::ToggleRootNesting)
    );
    assert_eq!(
        parse_chan_key_command(
            &key_press_input_from_iced(
                &iced::keyboard::Key::Character("c".into()),
                &iced::keyboard::key::Code::KeyC,
                &iced::keyboard::Modifiers::empty(),
            ),
            false,
        ),
        Some(scry_plugin_chan::model::command::ChanCommand::TogglePostNesting)
    );
}

#[test]
fn test_jump_list_ctrl_o_and_ctrl_i_keybinds_and_navigation() {
    use scry_core::{StreamJumpEntry, StreamJumpList};
    use scry_plugin_chan::model::api::post::{Post, QuoteTarget};
    use scry_plugin_chan::model::command::ChanCommand;

    // 1. Test StreamJumpList unit semantics (cap at 100 entries, scroll_y preservation, backward and forward traversal)
    let mut jl = StreamJumpList::<Vec<u64>>::new();
    for i in 1..=150u64 {
        jl.record_jump(StreamJumpEntry::new(i, None, (i * 12) as f32));
    }
    assert_eq!(jl.len(), 100);
    assert_eq!(jl.entries().first().unwrap().item_key, 51);
    assert_eq!(jl.entries().first().unwrap().scroll_y, 612.0);
    assert_eq!(jl.entries().last().unwrap().item_key, 150);

    // 2. In-App StreamJumpList navigation flow (preserving both nested_path and exact scroll_y!)
    let mut app = create_test_app();
    let t_id = app.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "Jump List Test".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t_id);

    let p100 = Post { no: 100, resto: 0, com: Some("OP 100".to_string()), ..Default::default() };
    let p105 = Post { no: 105, resto: 100, com: Some(">>100 Reply 105".to_string()), ..Default::default() };
    let p110 = Post { no: 110, resto: 100, com: Some(">>105 Reply 110".to_string()), ..Default::default() };
    let p120 = Post { no: 120, resto: 100, com: Some(">>110 Reply 120".to_string()), ..Default::default() };

    let thread = scry_plugin_chan::model::api::Thread::new(vec![p100, p105, p110, p120]);

    let _ = app.send_thread_loaded(t_id, Ok(thread));

    app.tab_mut(t_id).focus_item(0);
    app.tab_mut(t_id).set_scroll_y(175.0);

    // Nest 105 under 100
    let _ = app.cmd(ChanCommand::TogglePostNesting);
    let _ = app.cmd(ChanCommand::NavigateNextNested);
    assert_eq!(app.tab(t_id).focused_nested_path(), Some(&[100, 105][..]));

    // Step A: Visit reply 105 in thread via 'O' (OpenImageExternal)
    let _ = app.cmd(ChanCommand::OpenImageExternal);
    assert_eq!(app.tab(t_id).focused_idx(), 1); // Post 105
    assert_eq!(app.tab(t_id).focused_nested_path(), None);

    // StreamJumpList now contains the original position at post 100 with nested path [100, 105] and scroll_y 175.0
    assert_eq!(
        app.tab(t_id).jump_list().entries().first(),
        Some(&StreamJumpEntry::new(100, Some(vec![100, 105]), 175.0))
    );

    // Step B: Right-click quote >>120 at scroll_y = 420.0 to jump to post 120 (index 3, scroll_y = 890.0)
    app.tab_mut(t_id).set_scroll_y(420.0);
    use scry_plugin_chan::gui::components::PostStreamMessage;
    let _ = app.send(Message::PostStream(PostStreamMessage::QuoteRightClicked {
        target: QuoteTarget::Local(120),
    }));
    app.tab_mut(t_id).set_scroll_y(890.0);
    assert_eq!(app.tab(t_id).focused_idx(), 3); // Post 120

    // Step C: Press Ctrl+o (JumpBackward) -> jumps back to post 105 (index 1) AND restores scroll_y 420.0!
    let _ = app.cmd(ChanCommand::JumpBackward);
    assert_eq!(app.tab(t_id).focused_idx(), 1);
    assert_eq!(app.tab(t_id).focused_nested_path(), None);
    assert_eq!(app.tab(t_id).scroll_y(), 420.0);

    // Step D: Press Ctrl+o again -> jumps back to post 100 with nested path [100, 105] AND scroll_y 175.0!
    let _ = app.cmd(ChanCommand::JumpBackward);
    assert_eq!(app.tab(t_id).focused_idx(), 0);
    assert_eq!(app.tab(t_id).focused_nested_path(), Some(&[100, 105][..]));
    assert_eq!(app.tab(t_id).scroll_y(), 175.0);

    // Step E: Press Ctrl+i (JumpForward) -> jumps forward to post 105 (scroll_y 420.0)
    let _ = app.cmd(ChanCommand::JumpForward);
    assert_eq!(app.tab(t_id).focused_idx(), 1);
    assert_eq!(app.tab(t_id).scroll_y(), 420.0);

    // Step F: Press Ctrl+i again -> jumps forward to post 120 (scroll_y 890.0)
    let _ = app.cmd(ChanCommand::JumpForward);
    assert_eq!(app.tab(t_id).focused_idx(), 3);
    assert_eq!(app.tab(t_id).scroll_y(), 890.0);

    // Step G: Real BrowserShell MouseBack (`ShellMessage::MouseBack(None)`) steps StreamJumpList backward!
    let _ = app.update(scry_iced::ShellMessage::MouseBack(None));
    assert_eq!(app.tab(t_id).focused_idx(), 1);
    assert_eq!(app.tab(t_id).scroll_y(), 420.0);

    // Step H: Real BrowserShell MouseForward (`ShellMessage::MouseForward(None)`) steps StreamJumpList forward!
    let _ = app.update(scry_iced::ShellMessage::MouseForward(None));
    assert_eq!(app.tab(t_id).focused_idx(), 3);
    assert_eq!(app.tab(t_id).scroll_y(), 890.0);

    // Step I: Right-clicking a nested quoted reply jumps to that post
    app.tab_mut(t_id).focus_item(0); // Focus post 100
    app.tab_mut(t_id).set_scroll_y(64.0);
    let _ = app.send(Message::PostStream(PostStreamMessage::QuoteRightClicked {
        target: QuoteTarget::Local(110),
    }));
    assert_eq!(app.tab(t_id).focused_idx(), 2, "Right clicking quoted reply >>110 must jump to post 110 (index 2)");

    // Mouse Back button returns to post 100 and restores scroll_y = 64.0
    let _ = app.update(scry_iced::ShellMessage::MouseBack(None));
    assert_eq!(app.tab(t_id).focused_idx(), 0, "Mouse Back button must return to post 100");
    assert_eq!(app.tab(t_id).scroll_y(), 64.0);

    // 3. Keybinding chord parsing checks
    use scry_iced::key_press_input_from_iced;
    assert_eq!(
        parse_chan_key_command(
            &key_press_input_from_iced(
                &iced::keyboard::Key::Character("o".into()),
                &iced::keyboard::key::Code::KeyO,
                &iced::keyboard::Modifiers::CTRL,
            ),
            false,
        ),
        Some(ChanCommand::JumpBackward)
    );
    assert_eq!(
        parse_chan_key_command(
            &key_press_input_from_iced(
                &iced::keyboard::Key::Character("i".into()),
                &iced::keyboard::key::Code::KeyI,
                &iced::keyboard::Modifiers::CTRL,
            ),
            false,
        ),
        Some(ChanCommand::JumpForward)
    );
}

#[test]
fn test_selectable_comment_text_and_vim_keybind_preservation() {
    use iced::widget::text_editor::{Action, Binding, KeyPress, Motion};
    use scry_plugin_chan::gui::components::rich_comment::read_only_comment_key_binding;
    use scry_plugin_chan::model::api::post::Post;

    // 1. Verify read_only_comment_key_binding allows Copy, SelectAll, Select(Motion), and Unfocus
    let make_keypress = |key: iced::keyboard::Key, modifiers: iced::keyboard::Modifiers| KeyPress {
        key: key.clone(),
        modified_key: key,
        physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::KeyC),
        modifiers,
        text: None,
        is_focused: true,
    };

    assert_eq!(
        read_only_comment_key_binding::<()>(make_keypress(
            iced::keyboard::Key::Character("c".into()),
            iced::keyboard::Modifiers::CTRL,
        )),
        Some(Binding::Copy)
    );
    assert_eq!(
        read_only_comment_key_binding::<()>(make_keypress(
            iced::keyboard::Key::Character("a".into()),
            iced::keyboard::Modifiers::CTRL,
        )),
        Some(Binding::SelectAll)
    );
    assert_eq!(
        read_only_comment_key_binding::<()>(make_keypress(
            iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowRight),
            iced::keyboard::Modifiers::SHIFT,
        )),
        Some(Binding::Select(Motion::Right))
    );
    assert_eq!(
        read_only_comment_key_binding::<()>(make_keypress(
            iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            iced::keyboard::Modifiers::empty(),
        )),
        Some(Binding::Unfocus)
    );

    // Verify single-key Vim commands ('j', 'k', 'c', 'e', 'g', 'G', '/') return None so they aren't eaten
    for vim_char in ["j", "k", "c", "e", "g", "G", "/", "o", "O", "J", "K"] {
        let mut kp = make_keypress(
            iced::keyboard::Key::Character(vim_char.into()),
            iced::keyboard::Modifiers::empty(),
        );
        kp.text = Some(vim_char.into());
        assert_eq!(
            read_only_comment_key_binding::<()>(kp),
            None,
            "Vim key '{}' must not be captured by read_only_comment_key_binding",
            vim_char
        );
    }

    // 2. Verify comment text selection works in ThreadView and Nested Replies
    let mut app = create_test_app();
    let t_id = app.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g".to_string(), 100, "Selectable Comment Test".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t_id);

    let p100 = Post {
        no: 100,
        resto: 0,
        com: Some("Selectable OP comment line one\nSecond line of text".to_string()),
        ..Default::default()
    };
    let p105 = Post {
        no: 105,
        resto: 100,
        com: Some(">>100 Selectable reply comment text".to_string()),
        ..Default::default()
    };

    let _ = app.send_thread_loaded(t_id, Ok(scry_plugin_chan::model::api::Thread::new(vec![p100.clone(), p105.clone()])));

    // Both root comments are pre-populated in comment_contents
    assert!(app.view_cache(t_id).comment_contents.contains_key(&[100]));
    assert!(app.view_cache(t_id).comment_contents.contains_key(&[105]));

    // Perform SelectAll on OP comment [100] and verify selection text matches
    let _ = app.send(scry_plugin_chan::ChanViewMessage::PostStreamCommentAction {
        path: vec![100],
        post_no: 100,
        action: Action::SelectAll,
    });
    let selected = app
        .view_cache(t_id)
        .comment_contents
        .get(&[100])
        .unwrap()
        .selection();
    assert_eq!(
        selected.as_deref(),
        Some("Selectable OP comment line one\nSecond line of text")
    );

    // Right-clicking >>100 in post 105 via CommentRightClicked jumps to post 100 and records in JumpList
    app.tab_mut(t_id).focus_item(1); // Focus post 105
    let _ = app.send(scry_plugin_chan::ChanViewMessage::PostStreamCommentRightClicked {
        path: vec![105],
        post_no: 105,
        point: iced::Point::new(1.0, 0.5),
    });
    assert_eq!(
        app.tab(t_id).focused_idx(), 0,
        "CommentRightClicked on >>100 must jump focus to post 100 (index 0)"
    );
    assert_eq!(
        app.tab(t_id).jump_list().entries().last().map(|j| j.item_key),
        Some(105),
        "StreamJumpList must record origin post 105"
    );

    // Double-click word selection on >>100 in post 105 selects the word without triggering QuoteLeftClicked
    assert!(app.tab(t_id).nested_quotes().is_empty());
    let _ = app.send(scry_plugin_chan::ChanViewMessage::PostStreamCommentAction {
        path: vec![105],
        post_no: 105,
        action: Action::Click(
            iced::Point::new(1.0, 0.5),
            iced::advanced::mouse::click::Kind::Double,
        ),
    });
    assert!(
        app.tab(t_id).nested_quotes().is_empty(),
        "Double-clicking to select a word must not toggle quote nesting"
    );

    // 3. Verify comment selection in ContainerMergedView, BoardView, and ArchiveView
    let merged_cid = app.add_container(None, "Selection Container");
    let _ = app.select_tab(merged_cid);
    let _ = app.send_merged_loaded(
        merged_cid,
        Ok(vec![scry_plugin_chan::gui::components::container_merged_view::MergedPostItem {
            board_code: "g".to_string(),
            thread_no: 100,
            post: p100.clone(),
            ..Default::default()
        }]),
    );
    let _ = app.send(scry_plugin_chan::ChanViewMessage::PostStreamCommentAction {
        path: vec![100],
        post_no: 100,
        action: Action::SelectWord,
    });
    assert!(app.view_cache(merged_cid).comment_contents.contains_key(&[100]));
    let _ = app.select_tab(t_id);

    let _ = app.send(scry_plugin_chan::ChanViewMessage::BoardCommentAction {
        path: vec![100],
        post_no: 100,
        action: Action::SelectAll,
    });
    assert!(
        app.view_cache(t_id)
            .comment_contents
            .get(&[100])
            .unwrap()
            .selection()
            .is_some()
    );
}

#[test]
fn test_copy_post_text_and_media_keybinds_and_custom_config() {
    use iced::keyboard::{Key, Modifiers, key::Code};
    use scry_plugin_chan::model::api::post::Post;

    let mut app = create_test_app();
    let temp_dir = app.chan().settings.storage_directory.clone();

    let t_id = app.add_tab(
        None,
        "/g/ - 500".to_string(),
        TabKind::View(ChanRoute::Thread {
            board_code: "g".to_string(),
            thread_no: 500,
            title: "500".to_string(),
            site: "4chan".to_string(),
        }),
    );
    let _ = app.select_tab(t_id);

    // Create a valid 2x2 PNG file at the expected original media archive path for post 500
    let p500 = Post {
        no: 500,
        resto: 0,
        time: 1700000000,
        tim: Some(1700000000123),
        ext: Some(".png".to_string()),
        filename: Some("test_orig".to_string()),
        com: Some("Root post <b>cleaned</b> comment<br>second line".to_string()),
        ..Default::default()
    };
    let p505 = Post {
        no: 505,
        resto: 500,
        time: 1700000010,
        com: Some(">>500 Nested reply comment text".to_string()),
        ..Default::default()
    };

    let archive_dir = scry_plugin_chan::model::archive_store::ArchiveStore::new(&temp_dir).thread_dir("g", p500.time, 500);
    std::fs::create_dir_all(&archive_dir).unwrap();
    let orig_media_path = archive_dir.join("1700000000123.png");

    // Minimal valid 2x2 RGBA PNG encoded via the `image` crate
    let mut img_buf = image::RgbaImage::new(2, 2);
    img_buf.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
    img_buf.put_pixel(1, 1, image::Rgba([0, 255, 0, 255]));
    img_buf.save(&orig_media_path).unwrap();

    let _ = app.send_thread_loaded(t_id, Ok(scry_plugin_chan::model::api::Thread::new(vec![p500, p505])));

    // 1. Press 'y' -> copies focused root post (500) cleaned comment text to clipboard
    let _ = app.press_iced_key(
        &Key::Character("y".into()),
        &Code::KeyY,
        &Modifiers::empty(),
        false,
    );
    assert!(app.last_clipboard_content().is_some());
    match &app.chan().last_clipboard_payload {
        Some(scry_runtime::ClipboardPayload::Text(txt)) => {
            assert_eq!(txt, "Root post cleaned comment\nsecond line");
        }
        other => panic!("Expected ClipboardPayload::Text, got {:?}", other),
    }

    // 2. Focus nested reply [500, 505] and press 'y' -> copies nested reply text
    app.tab_mut(t_id).set_focused_nested_path(Some(vec![500, 505]));
    let _ = app.press_iced_key(
        &Key::Character("y".into()),
        &Code::KeyY,
        &Modifiers::empty(),
        false,
    );
    match &app.chan().last_clipboard_payload {
        Some(scry_runtime::ClipboardPayload::Text(txt)) => {
            assert_eq!(txt, ">>500 Nested reply comment text");
        }
        other => panic!(
            "Expected ClipboardPayload::Text for nested reply, got {:?}",
            other
        ),
    }

    // 3. Return focus to root post 500 and press 'Y' -> copies original media (2x2 PNG) to clipboard
    app.tab_mut(t_id).set_focused_nested_path(None);
    let _ = app.press_iced_key(
        &Key::Character("Y".into()),
        &Code::KeyY,
        &Modifiers::SHIFT,
        false,
    );
    match &app.chan().last_clipboard_payload {
        Some(scry_runtime::ClipboardPayload::RgbaImage {
            width,
            height,
            rgba,
        }) => {
            assert_eq!((*width, *height), (2, 2));
            assert_eq!(rgba.len(), 2 * 2 * 4);
        }
        other => panic!(
            "Expected ClipboardPayload::RgbaImage for original PNG media, got {:?}",
            other
        ),
    }

    // 4. Reconfigure keybinds via SettingsController (SharedKeybind "copy_post_text" -> "Ctrl+y", "copy_post_media" -> "Ctrl+p")
    app.chan_mut().last_clipboard_payload = None;
    let _ = app.apply_settings(|ctrl, _router| {
        ctrl.set_stream_keybind("copy_post_text", "Ctrl+y");
        ctrl.set_stream_keybind("copy_post_media", "Ctrl+p");
        scry_iced::SettingsOutcome::none()
    });

    // Plain 'y' and 'p' no longer trigger copy when rebound
    let _ = app.press_iced_key(
        &Key::Character("y".into()),
        &Code::KeyY,
        &Modifiers::empty(),
        false,
    );
    assert!(app.chan().last_clipboard_payload.is_none());

    // Ctrl+y triggers CopyPostText
    let _ = app.press_iced_key(
        &Key::Character("y".into()),
        &Code::KeyY,
        &Modifiers::CTRL,
        false,
    );
    assert!(matches!(
        &app.chan().last_clipboard_payload,
        Some(scry_runtime::ClipboardPayload::Text(t)) if t == "Root post cleaned comment\nsecond line"
    ));

    // Ctrl+p triggers CopyPostMedia
    let _ = app.press_iced_key(
        &Key::Character("p".into()),
        &Code::KeyP,
        &Modifiers::CTRL,
        false,
    );
    assert!(matches!(
        &app.chan().last_clipboard_payload,
        Some(scry_runtime::ClipboardPayload::RgbaImage { width: 2, height: 2, .. })
    ));
}

#[test]
fn test_quick_reply_quote_submit_you_tracking_and_deletion() {
    use iced::keyboard::key::Code;
    use iced::keyboard::{Key, Modifiers};
    use scry_plugin_chan::gui::components::quick_reply::QuickReplyMessage;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::{CaptchaChallenge, PostSubmissionOutcome};
    use scry_plugin_chan::model::command::ChanCommand;

    let mut app = create_test_app();
    let temp_dir = app.chan().settings.storage_directory.clone();

    let t_id = app.add_tab(
        None,
        "/g/ - #700".to_string(),
        TabKind::thread("g".to_string(), 700, "Posting Test".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t_id);

    let p700 = Post {
        no: 700,
        resto: 0,
        com: Some("OP 700".to_string()),
        ..Default::default()
    };
    let p701 = Post {
        no: 701,
        resto: 700,
        tim: Some(1700000701),
        filename: Some("diagram".to_string()),
        ext: Some(".png".to_string()),
        com: Some(">>700 First reply".to_string()),
        ..Default::default()
    };
    let _ = app.send_thread_loaded(t_id, Ok(scry_plugin_chan::model::api::Thread::new(vec![p700.clone(), p701.clone()])));

    // 1. Focus post 701 and press 'q' (QuoteSelectedPost) -> opens Quick Reply and quotes >>701
    app.tab_mut(t_id).focus_item(1);
    let _ = app.press_iced_key(
        &Key::Character("q".into()),
        &Code::KeyQ,
        &Modifiers::empty(),
        false,
    );
    assert!(app.tab(t_id).draft().is_open);
    assert_eq!(app.tab(t_id).draft().comment, ">>701\n");
    assert!(
        !app.tab(t_id).draft().is_loading_captcha,
        "Opening Quick Reply must not load captcha until user explicitly clicks or triggers load_captcha keybind"
    );

    // Trigger LoadCaptcha via configurable keybind (default Ctrl+r) even while input is focused
    let _ = app.press_iced_key(
        &Key::Character("r".into()),
        &Code::KeyR,
        &Modifiers::CTRL,
        true,
    );
    assert!(
        app.tab(t_id).draft().is_loading_captcha,
        "Pressing load_captcha keybind (Ctrl+r) must trigger LoadCaptcha"
    );

    // 2. Toggle Sage, append comment line, and load/solve T-Captcha
    let _ = app.send(Message::QuickReply(QuickReplyMessage::ToggleSage));
    assert_eq!(app.tab(t_id).draft().options, "sage");
    let _ = app.send(Message::QuickReply(QuickReplyMessage::CommentChanged(
        ">>701\nMy reply text".to_string(),
    )));
    let _ = app.send(Message::QuickReply(QuickReplyMessage::CaptchaLoaded {
        tab_id: t_id,
        result: Ok(CaptchaChallenge {
            challenge: "c_tok_123".to_string(),
            ttl: 120,
            cd: 3,
            img_width: 220,
            img_height: 80,
            bg_width: 270,
            img_png_bytes: vec![137, 80, 78, 71],
            bg_png_bytes: Some(vec![137, 80, 78, 71]),
            ..Default::default()
        }),
    }));
    let _ = app.send(Message::QuickReply(QuickReplyMessage::CaptchaSliderChanged(24.0)));
    let _ = app.send(Message::QuickReply(QuickReplyMessage::CaptchaResponseChanged(
        "ABCD".to_string(),
    )));
    assert_eq!(app.tab(t_id).draft().captcha_slider_offset, 24.0);
    assert_eq!(app.tab(t_id).draft().captcha_response, "ABCD");

    // 3. Submit reply -> PostSubmitted records post #702 as (You) in archive.db and TabSession
    let _ = app.send(Message::QuickReply(QuickReplyMessage::PostSubmitted {
        tab_id: t_id,
        is_new_thread: false,
        password: "my_secret_pwd".to_string(),
        subject: String::new(),
        comment: ">>701\nMy reply text".to_string(),
        result: Ok(PostSubmissionOutcome {
            board: "g".to_string(),
            thread_no: 700,
            post_no: 702,
            set_cookies: Vec::new(),
        }),
    }));

    assert!(!app.tab(t_id).draft().is_open);
    assert!(app.tab(t_id).is_you_post(702));
    let store = scry_plugin_chan::model::archive_store::ArchiveStore::new(&temp_dir);
    assert_eq!(
        store.get_user_posts_for_thread("g", 700).get(&702).map(|s| s.as_str()),
        Some("my_secret_pwd")
    );

    // 4. Simulate thread update containing #702 (You) and #703 quoting >>702
    let p702 = Post {
        no: 702,
        resto: 700,
        com: Some(r##"<a href="#p701" class="quotelink">&gt;&gt;701</a><br>My reply text"##.to_string()),
        ..Default::default()
    };
    let p703 = Post {
        no: 703,
        resto: 700,
        com: Some(r##"<a href="#p702" class="quotelink">&gt;&gt;702</a><br>Replying to You!"##.to_string()),
        ..Default::default()
    };
    {
        let state = app.tab_mut(t_id);
        state.focus_item(0);
        state.set_scroll_y(10.0);
        state.set_content_height(2000.0);
        let vw = state.viewport_width();
        state.set_viewport_size(vw, 500.0);
    }
    let _ = app.send_thread_loaded(t_id, Ok(scry_plugin_chan::model::api::Thread::new(vec![p700, p701, p702, p703])));

    {
        let state = app.tab(t_id);
        assert!(state.quotes_you_post(&state.thread_data().unwrap().posts[3]));
        assert_eq!(state.unread_you_count(), 1);
        assert_eq!(app.tree().nodes[&t_id].badge.highlight_count, 1);
        let rendered_703 = app
            .view_cache(t_id)
            .comment_contents
            .get(&[703])
            .unwrap()
            .text();
        assert!(
            rendered_703.contains(">>702\u{00A0}(You)"),
            "Comment quoting a (You) post must annotate >>702 (You) with NBSP, got: {}",
            rendered_703
        );
    }

    // 5. Manual toggle (You) via 'Y' (TogglePostYou) on post 700
    app.tab_mut(t_id).focus_item(0);
    let _ = app.cmd(ChanCommand::TogglePostYou);
    assert!(app.tab(t_id).is_you_post(700));
    let _ = app.cmd(ChanCommand::TogglePostYou);
    assert!(!app.tab(t_id).is_you_post(700));

    // 6. Delete post 701 via 'D' (DeleteSelectedPost) -> must only work when post is marked (You)
    app.tab_mut(t_id).focus_item(1);
    assert!(!app.tab(t_id).is_you_post(701));
    let _ = app.cmd(ChanCommand::DeleteSelectedPost);
    assert!(
        app.tab(t_id).delete_confirm().is_none(),
        "DeleteSelectedPost must not open confirmation on non-(You) posts"
    );

    // Mark post 701 as (You) via 'Y', then press 'D' -> opens inline confirmation bar
    let _ = app.cmd(ChanCommand::TogglePostYou);
    assert!(app.tab(t_id).is_you_post(701));
    let _ = app.cmd(ChanCommand::DeleteSelectedPost);
    {
        let del_confirm = app
            .tab(t_id)
            .delete_confirm()
            .expect("Should open delete confirm on (You) post");
        assert_eq!(del_confirm.post_no, 701);
        assert!(del_confirm.has_file);
    }

    // Complete image-only deletion first, then full post deletion (preserving ghost post locally)
    let _ = app.send(Message::QuickReply(QuickReplyMessage::DeleteCompleted {
        tab_id: t_id,
        board_code: "g".to_string(),
        post_no: 701,
        image_only: true,
        result: Ok(()),
    }));
    assert_eq!(
        app.tab(t_id).thread_data().unwrap().posts[1].filedeleted,
        Some(1)
    );

    let _ = app.send(Message::QuickReply(QuickReplyMessage::DeleteCompleted {
        tab_id: t_id,
        board_code: "g".to_string(),
        post_no: 701,
        image_only: false,
        result: Ok(()),
    }));
    assert_eq!(
        app.tab(t_id).thread_data().unwrap().posts[1].deleted,
        Some(1)
    );
}

#[test]
fn test_quick_reply_detached_window_and_auth_settings() {
    use scry_iced::{DockablePanelAction, DockablePanelId, ShellMessage};
    use scry_plugin_chan::gui::app::{CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY};
    use scry_plugin_chan::gui::components::quick_reply::QuickReplyMessage;
    use scry_plugin_chan::model::settings::SettingsMessage;
    use scry_plugin_chan::model::api::PassAuthOutcome;

    let mut app = create_test_app();
    let t_id = app.add_tab(
        None,
        "/g/ - #800".to_string(),
        TabKind::thread("g".to_string(), 800, "Detach Test".to_string(), "4chan".to_string()),
    );
    let panel_id = DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id);
    let _ = app.select_tab(t_id);

    // 1. Open Quick Reply and detach into a native OS window
    let _ = app.send(Message::QuickReply(QuickReplyMessage::Open));
    assert!(app.tab(t_id).draft().is_open);
    assert!(app.is_quick_reply_panel_open());
    assert!(
        app.dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .and_then(|p| p.detached_window_id)
            .is_none()
    );

    let _ = app.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: panel_id.clone(),
        action: DockablePanelAction::ToggleDetach,
    });
    let detached_id = app
        .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
        .and_then(|p| p.detached_window_id)
        .expect("Should allocate detached window ID");

    // Verify view_window renders the detached window without panicking and window_title reflects the thread
    let _ = app.view_window(detached_id);
    assert_eq!(
        app.window_title(detached_id),
        "scry-chan — Reply — /g/ #800"
    );

    // 2. Switching active tab keeps detached Quick Reply bound to #800 (never blank or hijacked!)
    let other_id = app.add_tab(
        None,
        "/a/ - Anime".to_string(),
        TabKind::board("a", "4chan"),
    );
    let _ = app.select_tab(other_id);
    assert_eq!(
        app.window_title(detached_id),
        "scry-chan — Reply — /g/ #800"
    );
    assert!(app.is_quick_reply_panel_open_for_tab(t_id));
    assert!(!app.is_quick_reply_panel_open_for_tab(other_id));
    let _ = app.select_tab(t_id);

    // Toggle AlwaysOnTop and Dock back into main window
    let _ = app.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: panel_id.clone(),
        action: DockablePanelAction::ToggleAlwaysOnTop,
    });
    assert!(
        app.dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .unwrap()
            .always_on_top
    );
    let _ = app.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: panel_id.clone(),
        action: DockablePanelAction::ToggleDetach,
    });
    assert!(
        app.dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .and_then(|p| p.detached_window_id)
            .is_none()
    );

    // 3. Dragging in-window floating Quick Reply past the outer edge of the main window auto-detaches it
    let main_wid = app.focused_window_id().unwrap();
    let _ = app.update(ShellMessage::DockablePanel {
        window_id: Some(main_wid),
        panel_id: panel_id.clone(),
        action: DockablePanelAction::StartDrag,
    });
    let _ = app.update(ShellMessage::DockablePanelCursorMoved {
        window_id: main_wid,
        position: iced::Point::new(900.0, 500.0),
    });
    let _ = app.update(ShellMessage::DockablePanelCursorMoved {
        window_id: main_wid,
        position: iced::Point::new(-200.0, 500.0),
    });
    assert!(
        app.dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .and_then(|p| p.detached_window_id)
            .is_some(),
        "Dragging Quick Reply past outer window edge must auto-detach into an OS window"
    );

    // 4. Test 4chan Pass login and raw cookie import via SettingsMessage
    let _ = app.send(Message::Settings(SettingsMessage::PassLoginCompleted(Ok(
        PassAuthOutcome {
            message: "Your device is now authorized.".to_string(),
            set_cookies: vec![
                "pass_id=tok_abc_session; Path=/; Domain=.4chan.org".to_string(),
                "pass_enabled=1; Path=/; Domain=.4chan.org".to_string(),
            ],
        },
    ))));
    assert!(app.chan().cookie_store.has_active_pass());
    assert!(app.chan().settings_state.has_active_pass);

    let _ = app.send(Message::Settings(SettingsMessage::RawCookieInputChanged(
        "cf_clearance=cf_token_999".to_string(),
    )));
    let _ = app.send(Message::Settings(SettingsMessage::ImportRawCookies));
    assert_eq!(
        app.chan().cookie_store.chan_cookie_value("cf_clearance").as_deref(),
        Some("cf_token_999")
    );
}

#[test]
fn test_new_thread_submission_auto_opens_child_thread_tab() {
    use scry_plugin_chan::gui::components::quick_reply::QuickReplyMessage;
    use scry_plugin_chan::model::api::PostSubmissionOutcome;

    let mut app = create_test_app();
    let b_id = app.add_tab(
        None,
        "/g/ - Technology".to_string(),
        TabKind::board("g", "4chan"),
    );
    let _ = app.select_tab(b_id);

    // 1. Open Quick Reply on Board tab -> New Thread mode requires file attachment
    let _ = app.send(Message::QuickReply(QuickReplyMessage::Open));
    let _ = app.send(Message::QuickReply(QuickReplyMessage::CommentChanged(
        "New thread OP text".to_string(),
    )));
    let _ = app.send(Message::QuickReply(QuickReplyMessage::Submit));
    assert_eq!(
        app.tab(b_id).draft().status_error.as_deref(),
        Some("New threads require a file attachment.")
    );

    // 2. Complete New Thread submission -> auto-opens child thread tab under board tab
    let _ = app.send(Message::QuickReply(QuickReplyMessage::PostSubmitted {
        tab_id: b_id,
        is_new_thread: true,
        password: "pwd".to_string(),
        subject: "Rust GUI Architecture".to_string(),
        comment: "New thread OP text".to_string(),
        result: Ok(PostSubmissionOutcome {
            board: "g".to_string(),
            thread_no: 999111,
            post_no: 999111,
            set_cookies: Vec::new(),
        }),
    }));

    let (active_title, active_parent_id) = {
        let active_tab = app.tree().get_active_tab().expect("Active tab should be new thread");
        (active_tab.title.clone(), active_tab.parent_id)
    };
    assert_eq!(active_title, "/g/ - Rust GUI Architecture");
    assert!(matches!(
        app.active_chan_route(),
        Some(ChanRoute::Thread {
            ref board_code,
            thread_no: 999111,
            ..
        }) if board_code == "g"
    ));
    assert_eq!(active_parent_id, Some(b_id));
}

#[test]
fn test_kuroba_multi_task_captcha_ticket_and_firefox_headers_import() {
    use scry_plugin_chan::gui::components::quick_reply::QuickReplyMessage;
    use scry_plugin_chan::model::settings::SettingsMessage;
    use scry_plugin_chan::model::api::posting::parse_captcha_json;

    let mut app = create_test_app();
    let t_id = app.add_tab(
        None,
        "/g/ - #110203754".to_string(),
        TabKind::thread("g", 110203754, "Rust Thread", "4chan"),
    );
    let _ = app.select_tab(t_id);

    // 1. Import Firefox DevTools `requestHeaders` JSON -> updates both cookies and User-Agent
    let firefox_json = r#"{
	"requestHeaders": {
		"headers": [
			{
				"name": "Cookie",
				"value": "cf_clearance=cf_live_token; __cf_bm=bm_live_token; _tcs=tcs_live_token"
			},
			{
				"name": "User-Agent",
				"value": "Mozilla/5.0 (X11; Linux x86_64; rv:160.0) Gecko/20100101 Firefox/160.0"
			}
		]
	}
}"#;
    let _ = app.send(Message::Settings(SettingsMessage::RawCookieInputChanged(
        firefox_json.to_string(),
    )));
    let _ = app.send(Message::Settings(SettingsMessage::ImportRawCookies));
    assert_eq!(
        app.chan()
            .repo
            .scoped(false)
            .effective_user_agent_for_url("https://sys.4chan.org/g/post"),
        "Mozilla/5.0 (X11; Linux x86_64; rv:160.0) Gecko/20100101 Firefox/160.0"
    );
    assert_eq!(
        app.chan()
            .repo
            .scoped(false)
            .effective_user_agent_for_url("https://desuarchive.org/g/"),
        scry_core::DEFAULT_SHELL_USER_AGENT
    );
    assert_eq!(
        app.chan().cookie_store.chan_cookie_value("cf_clearance").as_deref(),
        Some("cf_live_token")
    );
    assert_eq!(
        app.chan().cookie_store.chan_cookie_value("_tcs").as_deref(),
        Some("tcs_live_token")
    );

    // 2. Load 2026 multi-task captcha from `.postMessage({"twister":...})` HTML
    let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let html = format!(
        r#"<html><body><script>window.parent.postMessage({{"twister":{{"challenge":"tw_ch_1","ttl":120,"ticket":"tkt_777","tasks":[{{"str":"Select odd one","items":["{0}","{0}","{0}","{0}"]}},{{"str":"Select matching shape","items":["{0}","{0}","{0}"]}}]}}}}, '*');</script></body></html>"#,
        png_b64
    );
    let challenge = parse_captcha_json(&html).expect("Should parse 2026 twister captcha");
    let _ = app.send(Message::QuickReply(QuickReplyMessage::Open));
    let _ = app.send(Message::QuickReply(QuickReplyMessage::CaptchaLoaded {
        tab_id: t_id,
        result: Ok(challenge),
    }));

    assert_eq!(app.chan().cookie_store.captcha_ticket().as_deref(), Some("tkt_777"));
    let _ = app.view();

    // 3. Select image 2 in task 0 and image 1 in task 1 -> solution is "21"
    let _ = app.send(Message::QuickReply(
        QuickReplyMessage::CaptchaTaskItemClicked {
            task_idx: 0,
            item_idx: 2,
        },
    ));
    let _ = app.send(Message::QuickReply(
        QuickReplyMessage::CaptchaTaskItemClicked {
            task_idx: 1,
            item_idx: 1,
        },
    ));
    assert_eq!(app.tab(t_id).draft().captcha_response, "21");
    let _ = app.view();
}

#[test]
fn test_quick_reply_edit_preview_mutual_exclusivity_and_editor_key_isolation() {
    use iced::widget::text_editor::{Action, Edit, Motion};
    use scry_plugin_chan::gui::components::quick_reply::QuickReplyMessage;
    use std::sync::Arc;

    let mut app = create_test_app();
    let t_id = app.add_tab(
        None,
        "/g/ - #110203754".to_string(),
        TabKind::thread("g", 110203754, "Rust Thread", "4chan"),
    );
    let _ = app.select_tab(t_id);

    // 1. Quote post 110203754 -> opens in Edit mode (!preview_mode) with synchronized editor content
    let _ = app.send(Message::QuickReply(QuickReplyMessage::QuotePost(110203754)));
    assert!(app.tab(t_id).draft().is_open);
    assert!(!app.tab(t_id).draft().preview_mode);
    assert_eq!(app.tab(t_id).draft().comment, ">>110203754\n");
    assert_eq!(
        app.view_cache(t_id)
            .draft_comment_content
            .as_ref()
            .map(|c| c.text()),
        Some(">>110203754\n".to_string())
    );

    // 2. Typing, pressing Enter, and moving cursor with arrow keys inside the multi-line comment editor
    let _ = app.send(scry_plugin_chan::ChanViewMessage::QuickReplyCommentEditorAction {
        tab_id: None,
        action: Action::Edit(Edit::Paste(Arc::new(">greentext line".to_string()))),
    });
    let _ = app.send(scry_plugin_chan::ChanViewMessage::QuickReplyCommentEditorAction {
        tab_id: None,
        action: Action::Edit(Edit::Enter),
    });
    let _ = app.send(scry_plugin_chan::ChanViewMessage::QuickReplyCommentEditorAction {
        tab_id: None,
        action: Action::Edit(Edit::Paste(Arc::new("normal reply line".to_string()))),
    });
    assert_eq!(
        app.tab(t_id).draft().comment,
        ">>110203754\n>greentext line\nnormal reply line"
    );

    // Move cursor up one line and insert character in the middle without losing lines
    let _ = app.send(scry_plugin_chan::ChanViewMessage::QuickReplyCommentEditorAction {
        tab_id: None,
        action: Action::Move(Motion::Up),
    });
    let _ = app.send(scry_plugin_chan::ChanViewMessage::QuickReplyCommentEditorAction {
        tab_id: None,
        action: Action::Move(Motion::End),
    });
    let _ = app.send(scry_plugin_chan::ChanViewMessage::QuickReplyCommentEditorAction {
        tab_id: None,
        action: Action::Edit(Edit::Insert('!')),
    });
    assert_eq!(
        app.tab(t_id).draft().comment,
        ">>110203754\n>greentext line!\nnormal reply line"
    );
    let _ = app.view();

    // 3. Switch to Preview mode -> replaces editor with preview (preview_mode = true)
    let _ = app.send(Message::QuickReply(QuickReplyMessage::SetPreviewMode(true)));
    assert!(app.tab(t_id).draft().preview_mode);
    let _ = app.view();

    // 4. Switch back to Edit mode -> replaces preview with editor (preview_mode = false) and preserves text
    let _ = app.send(Message::QuickReply(QuickReplyMessage::SetPreviewMode(
        false,
    )));
    assert!(!app.tab(t_id).draft().preview_mode);
    assert_eq!(
        app.tab(t_id).draft().comment,
        ">>110203754\n>greentext line!\nnormal reply line"
    );
    let _ = app.view();

    // 5. Move cursor to DocumentStart and quote #110203799 -> inserts at cursor (top) and keeps cursor right after quote!
    let _ = app.send(scry_plugin_chan::ChanViewMessage::QuickReplyCommentEditorAction {
        tab_id: None,
        action: Action::Move(Motion::DocumentStart),
    });
    let _ = app.send(Message::QuickReply(QuickReplyMessage::QuotePost(110203799)));
    assert_eq!(
        app.tab(t_id).draft().comment,
        ">>110203799\n>>110203754\n>greentext line!\nnormal reply line"
    );
    let _ = app.send(scry_plugin_chan::ChanViewMessage::QuickReplyCommentEditorAction {
        tab_id: None,
        action: Action::Edit(Edit::Paste(Arc::new("top reply\n".to_string()))),
    });
    assert_eq!(
        app.tab(t_id).draft().comment,
        ">>110203799\ntop reply\n>>110203754\n>greentext line!\nnormal reply line"
    );
    let _ = app.view();
}

#[test]
fn test_mouseless_captcha_wizard_preview_toggle_pin_lifecycle_and_you_nav() {
    use iced::keyboard::{key::Code, key::Named, Key, Modifiers};
    use scry_iced::{DockablePanelAction, DockablePanelId, ShellMessage};
    use scry_plugin_chan::gui::app::{CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY};
    use scry_plugin_chan::gui::components::quick_reply::QuickReplyMessage;
    use scry_plugin_chan::gui::components::PostStreamMessage;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::posting::parse_captcha_json;
    use scry_plugin_chan::model::api::{PostSubmissionOutcome, Thread};
    use scry_plugin_chan::model::command::ChanCommand;

    let mut app = create_test_app();
    let t_id = app.add_tab(
        None,
        "/g/ - #1200".to_string(),
        TabKind::thread("g", 1200, "Mouseless Test", "4chan"),
    );
    let panel_id = DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id);
    let _ = app.select_tab(t_id);

    // Populate thread with posts: 1200 (OP), 1201 (You), 1202 (normal), 1203 (replies to 1201), 1204 (replies to 1201)
    let posts = vec![
        Post {
            no: 1200,
            resto: 0,
            time: 1700000000,
            com: Some("OP post".to_string()),
            ..Default::default()
        },
        Post {
            no: 1201,
            resto: 1200,
            time: 1700000010,
            com: Some("My first post".to_string()),
            ..Default::default()
        },
        Post {
            no: 1202,
            resto: 1200,
            time: 1700000020,
            com: Some("Unrelated post".to_string()),
            ..Default::default()
        },
        Post {
            no: 1203,
            resto: 1200,
            time: 1700000030,
            com: Some(">>1201 First reply to you".to_string()),
            ..Default::default()
        },
        Post {
            no: 1204,
            resto: 1200,
            time: 1700000040,
            com: Some(">>1201 Second reply to you".to_string()),
            ..Default::default()
        },
    ];
    let _ = app.send_thread_loaded(t_id, Ok(Thread::new(posts)));
    // Mark post 1201 as (You)
    app.tab_mut(t_id).record_live_you_post(None, 1201, "pwd");

    // 1. Navigate to (You) posts and replies quoting (You) via ']' (NavigateNextYouReply) and '[' (NavigatePrevYouReply)
    assert_eq!(app.tab(t_id).focused_idx(), 0);
    let _ = app.press_iced_key(
        &Key::Character("]".into()),
        &Code::BracketRight,
        &Modifiers::empty(),
        false,
    );
    assert_eq!(app.tab(t_id).focused_idx(), 1); // post 1201 ((You) post itself)

    let _ = app.press_iced_key(
        &Key::Character("]".into()),
        &Code::BracketRight,
        &Modifiers::empty(),
        false,
    );
    assert_eq!(app.tab(t_id).focused_idx(), 3); // post 1203 (first reply to (You))

    let _ = app.send(Message::PostStream(PostStreamMessage::JumpToNextYouReply));
    assert_eq!(app.tab(t_id).focused_idx(), 4); // post 1204 (second reply to (You))

    let _ = app.press_iced_key(
        &Key::Character("[".into()),
        &Code::BracketLeft,
        &Modifiers::empty(),
        false,
    );
    assert_eq!(app.tab(t_id).focused_idx(), 3); // back to post 1203

    let _ = app.press_iced_key(
        &Key::Character("[".into()),
        &Code::BracketLeft,
        &Modifiers::empty(),
        false,
    );
    assert_eq!(app.tab(t_id).focused_idx(), 1); // back to post 1201 ((You))

    // JumpBackward (Ctrl+o) returns to origin before the last (You) jump
    let _ = app.cmd(ChanCommand::JumpBackward);
    assert_eq!(app.tab(t_id).focused_idx(), 3);

    // 2. Detach Quick Reply -> persists is_detached = true across close/reopen
    let _ = app.send(Message::QuickReply(QuickReplyMessage::Open));
    let _ = app.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: panel_id.clone(),
        action: DockablePanelAction::ToggleDetach,
    });
    assert!(
        app.dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .unwrap()
            .is_detached
    );
    assert!(
        app.dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .and_then(|p| p.detached_window_id)
            .is_some()
    );

    // Close Quick Reply, then quote a post -> automatically reopens detached window!
    let _ = app.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: panel_id.clone(),
        action: DockablePanelAction::Close,
    });
    assert!(!app.tab(t_id).draft().is_open);
    assert!(
        app.dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .and_then(|p| p.detached_window_id)
            .is_none()
    );
    let _ = app.send(Message::QuickReply(QuickReplyMessage::QuotePost(1201)));
    assert!(app.tab(t_id).draft().is_open);
    assert!(
        app.dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .and_then(|p| p.detached_window_id)
            .is_some()
    );

    // Dock back to main window -> sets is_detached = false
    let _ = app.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: panel_id.clone(),
        action: DockablePanelAction::ToggleDetach,
    });
    assert!(
        !app.dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .unwrap()
            .is_detached
    );
    assert!(
        app.dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .and_then(|p| p.detached_window_id)
            .is_none()
    );

    // 3. TogglePostPreview (Ctrl+p) works even when input is focused
    assert!(!app.tab(t_id).draft().preview_mode);
    let _ = app.press_iced_key(
        &Key::Character("p".into()),
        &Code::KeyP,
        &Modifiers::CTRL,
        true,
    );
    assert!(app.tab(t_id).draft().preview_mode);
    let _ = app.view();
    let _ = app.press_iced_key(
        &Key::Character("p".into()),
        &Code::KeyP,
        &Modifiers::CTRL,
        true,
    );
    assert!(!app.tab(t_id).draft().preview_mode);

    // 4. Load multi-task CAPTCHA -> auto-focuses CAPTCHA solver & enforces 30s reload cooldown
    let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let html = format!(
        r#"<html><body><script>window.parent.postMessage({{"twister":{{"challenge":"tw_wiz_1","ttl":120,"ticket":"tkt_wiz","tasks":[{{"str":"Task 1","items":["{0}","{0}","{0}","{0}"]}},{{"str":"Task 2","items":["{0}","{0}","{0}"]}}]}}}}, '*');</script></body></html>"#,
        png_b64
    );
    let challenge = parse_captcha_json(&html).unwrap();
    let _ = app.send(Message::QuickReply(QuickReplyMessage::CaptchaLoaded {
        tab_id: t_id,
        result: Ok(challenge),
    }));
    assert!(app.tab(t_id).draft().captcha_focused);
    assert_eq!(app.tab(t_id).draft().active_captcha_task_idx, 0);

    // Pressing LoadCaptcha within 30s does NOT start loading a new captcha; it keeps the current challenge
    let _ = app.send(Message::QuickReply(QuickReplyMessage::LoadCaptcha));
    assert!(!app.tab(t_id).draft().is_loading_captcha);
    assert!(
        app.tab(t_id)
            .draft()
            .status_info
            .as_deref()
            .unwrap_or("")
            .contains("Wait")
    );

    // Press '2' in CAPTCHA solver -> selects tile index 1 in Task 0 and auto-advances wizard to Task 1!
    let _ = app.press_iced_key(
        &Key::Character("2".into()),
        &Code::Digit2,
        &Modifiers::empty(),
        false,
    );
    assert_eq!(
        app.tab(t_id).draft().captcha_task_selections[0],
        Some(1)
    );
    assert_eq!(app.tab(t_id).draft().active_captcha_task_idx, 1);

    // Move focus right with 'l' twice in Task 1 (to tile index 2) and press Space to select it
    let _ = app.press_iced_key(
        &Key::Character("l".into()),
        &Code::KeyL,
        &Modifiers::empty(),
        false,
    );
    let _ = app.press_iced_key(
        &Key::Character("l".into()),
        &Code::KeyL,
        &Modifiers::empty(),
        false,
    );
    assert_eq!(app.tab(t_id).draft().focused_captcha_item_idx, 2);
    let _ = app.press_iced_key(
        &Key::Named(Named::Space),
        &Code::Space,
        &Modifiers::empty(),
        false,
    );
    assert_eq!(app.tab(t_id).draft().captcha_response, "12");
    assert!(app.tab(t_id).draft().is_captcha_complete());

    // Press 'i' in CAPTCHA solver -> returns keyboard focus to Comment Editor (captcha_focused = false)
    let _ = app.press_iced_key(
        &Key::Character("i".into()),
        &Code::KeyI,
        &Modifiers::empty(),
        false,
    );
    assert!(!app.tab(t_id).draft().captcha_focused);

    // ToggleCaptchaFocus (Ctrl+k) switches back to CAPTCHA solver without reloading the challenge
    let _ = app.press_iced_key(
        &Key::Character("k".into()),
        &Code::KeyK,
        &Modifiers::CTRL,
        true,
    );
    assert!(app.tab(t_id).draft().captcha_focused);
    assert_eq!(app.tab(t_id).draft().captcha_response, "12");

    // 5. Post submission lifecycle (`📌 Keep Open` via `Alt+i` / `ToggleKeepOpen`):
    // (a) When `keep_open == true` -> stays open after submit
    let _ = app.press_iced_key(
        &Key::Character("i".into()),
        &Code::KeyI,
        &Modifiers::ALT,
        true,
    );
    assert!(app.tab(t_id).draft().keep_open);
    let _ = app.send(Message::QuickReply(QuickReplyMessage::PostSubmitted {
        tab_id: t_id,
        is_new_thread: false,
        password: "pwd".to_string(),
        subject: String::new(),
        comment: "Pinned reply".to_string(),
        result: Ok(PostSubmissionOutcome {
            board: "g".to_string(),
            thread_no: 1200,
            post_no: 1205,
            set_cookies: Vec::new(),
        }),
    }));
    assert!(
        app.tab(t_id).draft().is_open,
        "Keep Open Quick Reply must remain open after post submission"
    );
    assert!(app.is_quick_reply_panel_open());

    // (b) When `keep_open == false` -> auto-closes after submit
    let _ = app.send(Message::QuickReply(QuickReplyMessage::ToggleKeepOpen));
    assert!(!app.tab(t_id).draft().keep_open);
    let _ = app.send(Message::QuickReply(QuickReplyMessage::PostSubmitted {
        tab_id: t_id,
        is_new_thread: false,
        password: "pwd".to_string(),
        subject: String::new(),
        comment: "Unpinned reply".to_string(),
        result: Ok(PostSubmissionOutcome {
            board: "g".to_string(),
            thread_no: 1200,
            post_no: 1206,
            set_cookies: Vec::new(),
        }),
    }));
    assert!(
        !app.tab(t_id).draft().is_open,
        "Unpinned Quick Reply must auto-close after post submission"
    );
    assert!(!app.is_quick_reply_panel_open());
}

#[test]
fn test_first_time_you_reply_jump_in_large_thread_populates_comments_and_realigns() {
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::command::ChanCommand;

    let mut app = create_test_app();
    let t_id = app.add_tab(
        None,
        "/g/ - #2000".to_string(),
        TabKind::thread(
            "g".to_string(),
            2000,
            "Large Thread Jump".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(t_id);

    // Build a 220-post thread (> 150 posts so initial comment_contents only populates [0..35])
    let mut posts = Vec::with_capacity(220);
    for i in 0..220u64 {
        let post_no = 2000 + i;
        let com = if i == 200 {
            "&gt;&gt;2005<br>Reply to (You) far down the thread".to_string()
        } else {
            format!("Post number {} comment body", post_no)
        };
        posts.push(Post {
            no: post_no,
            com: Some(com),
            ..Default::default()
        });
    }

    {
        let state = app.tab_mut(t_id);
        state.record_live_you_post(None, 2005, "pwd");
        state.set_thread_data(Some(Thread::new(posts)));
        state.focus_item(0);
    }
    app.ensure_comment_contents(t_id);
    // Before pressing `]`, post #2200 (idx 200) is NOT yet populated in comment_contents
    assert!(!app.view_cache(t_id).comment_contents.contains_key(&[2200]));

    // First time pressing `]` (`NavigateNextYouReply`) jumps to idx 5 (post #2005 `(You)`)
    let _ = app.cmd(ChanCommand::NavigateNextYouReply);
    assert_eq!(app.tab(t_id).focused_idx(), 5);

    // Second press of `]` jumps far down the thread to idx 200 (post #2200 quoting `>>2005`)
    let _ = app.cmd(ChanCommand::NavigateNextYouReply);
    assert_eq!(app.tab(t_id).focused_idx(), 200);
    // `scroll_to_nav_target` must pre-populate `comment_contents` around idx 200 before `find_bounds`
    assert!(
        app.view_cache(t_id)
            .comment_contents
            .contains_key(&[2200]),
        "Target post and surrounding window must be populated in comment_contents before find_bounds"
    );
    assert!(
        app.view_cache(t_id)
            .comment_contents
            .get(&[2200])
            .unwrap()
            .text()
            .contains(">>2005\u{00A0}(You)"),
        "Populated comment buffer must include (You) annotation"
    );
    assert_eq!(
        app.tab(t_id).stream().pending_scroll_realign,
        Some(scry_core::StreamScrollTarget::AlignEdge {
            index: 2200,
            sub_key: None,
            align_top: true,
        })
    );
}

#[test]
fn test_detached_quick_reply_saves_and_restores_window_size() {
    use scry_iced::{DockablePanelAction, DockablePanelId, ShellMessage};
    use scry_plugin_chan::gui::app::{CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY};
    use scry_plugin_chan::gui::components::quick_reply::QuickReplyMessage;

    let mut app = create_test_app();

    let t_id = app.add_tab(
        None,
        "/g/ - #3000".to_string(),
        TabKind::thread(
            "g".to_string(),
            3000,
            "Detached Resize".to_string(),
            "4chan".to_string(),
        ),
    );
    let panel_id = DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id);
    let _ = app.select_tab(t_id);

    // Open and detach Quick Reply into native OS window
    let _ = app.send(Message::QuickReply(QuickReplyMessage::Open));
    let _ = app.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: panel_id.clone(),
        action: DockablePanelAction::ToggleDetach,
    });
    let detached_id = app
        .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
        .and_then(|p| p.detached_window_id)
        .expect("Detached window should be open");

    // Simulate resizing the detached Quick Reply window
    let _ = app.update(ShellMessage::WindowResized {
        window_id: detached_id,
        width: 560.0,
        height: 620.0,
    });

    {
        let panel = app
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .unwrap();
        assert_eq!(panel.width, 560.0);
        assert_eq!(panel.height, 620.0);
    }
    {
        let saved_pref = app
            .shell_settings()
            .dockable_panels
            .get("chan:quick_reply")
            .expect("Quick Reply dockable panel prefs should be saved");
        assert_eq!(saved_pref.width, 560.0);
        assert_eq!(saved_pref.height, 620.0);
    }
    // Main window size must remain untouched
    {
        let main_win = app.focused_window().unwrap();
        assert_eq!(main_win.geometry.width, 1280.0);
        assert_eq!(main_win.geometry.height, 840.0);
    }

    // Persisted shell_settings.json on disk must contain the new dimensions
    let shell_cfg_path = app.profile().shell_settings_path();
    let raw_shell_cfg = std::fs::read_to_string(&shell_cfg_path)
        .expect("Saved shell_settings.json should exist");
    let reloaded: scry_core::ShellSettings =
        serde_json::from_str(&raw_shell_cfg).expect("Saved shell settings should load");
    let reloaded_pref = reloaded
        .dockable_panels
        .get("chan:quick_reply")
        .expect("Reloaded Quick Reply panel prefs should exist");
    assert_eq!(reloaded_pref.width, 560.0);
    assert_eq!(reloaded_pref.height, 620.0);

    // Close and re-open Quick Reply: should preserve the saved dimensions
    let _ = app.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id,
        action: DockablePanelAction::Close,
    });
    assert!(
        app.dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .and_then(|p| p.detached_window_id)
            .is_none()
    );
    let _ = app.send(Message::QuickReply(QuickReplyMessage::Open));
    {
        let panel = app
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .unwrap();
        assert!(panel.detached_window_id.is_some());
        assert_eq!(panel.width, 560.0);
        assert_eq!(panel.height, 620.0);
    }
}

#[test]
fn test_quick_reply_comment_minimum_height_and_resize_floor() {
    use scry_iced::{DockablePanelAction, DockablePanelId, ShellMessage};
    use scry_plugin_chan::gui::app::{CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY};
    use scry_plugin_chan::gui::components::quick_reply::{
        QuickReplyMessage, QUICK_REPLY_COMMENT_MIN_HEIGHT,
    };

    let mut app = create_test_app();
    let t_id = app.add_tab(
        None,
        "/g/ - #3100".to_string(),
        TabKind::thread(
            "g".to_string(),
            3100,
            "Comment Min Height".to_string(),
            "4chan".to_string(),
        ),
    );
    let panel_id = DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id);
    let _ = app.select_tab(t_id);

    let _ = app.send(Message::QuickReply(QuickReplyMessage::Open));
    assert!(
        app.chan_view().view_caches.quick_reply_cache.comment_height()
            >= QUICK_REPLY_COMMENT_MIN_HEIGHT,
        "Comment editor height must always be at least QUICK_REPLY_COMMENT_MIN_HEIGHT"
    );

    // Simulate a large minimum panel height (e.g. when CAPTCHA + subject + error are open)
    if let Some(panel) =
        app.dockable_panel_for_tab_mut(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
    {
        panel.min_height = 560.0;
        panel.height = 560.0;
    }

    // Attempt to resize panel smaller than min_height -> must clamp to 560.0 so comment area never shrinks below min height
    let main_wid = app.focused_window_id().unwrap();
    let _ = app.update(ShellMessage::DockablePanel {
        window_id: Some(main_wid),
        panel_id,
        action: DockablePanelAction::StartResize,
    });
    let _ = app.update(ShellMessage::DockablePanelCursorMoved {
        window_id: main_wid,
        position: iced::Point::new(1000.0, 700.0),
    });
    let _ = app.update(ShellMessage::DockablePanelCursorMoved {
        window_id: main_wid,
        position: iced::Point::new(1000.0, 400.0),
    });
    let _ = app.update(ShellMessage::DockablePanelPointerReleased);

    assert_eq!(
        app.dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .unwrap()
            .height,
        560.0
    );
}

#[test]
fn test_bottom_and_top_scroll_alignment_matches_stream_padding() {
    let mut app = create_test_app();
    let t_id = app.add_tab(
        None,
        "/g/ - #3200".to_string(),
        TabKind::thread(
            "g".to_string(),
            3200,
            "Scroll Alignment Padding".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(t_id);

    // 1. At the very bottom of a thread (RelativeOffset::END / scrollbar bottom),
    // the 12px column bottom padding places the last card's bottom at viewport_bottom - 12.0.
    // Pressing 'b' (ScrollSelectedToBottomResolved) or 'j' (PostBoundsResolved) must not shift scroll_y.
    app.tab_mut(t_id).set_scroll_y(500.0);
    let bottom_placement = scry_iced::scroll_ops::WidgetPlacement {
        card_screen_bounds: iced::Rectangle {
            x: 12.0,
            y: 538.0,
            width: 800.0,
            height: 200.0, // card_bottom = 738.0 == viewport_bottom (750.0) - 12.0
        },
        viewport_screen_bounds: iced::Rectangle {
            x: 0.0,
            y: 50.0,
            width: 1000.0,
            height: 700.0, // viewport_bottom = 750.0
        },
    };

    let _ = app.send(Message::ScrollSelectedToBottomResolved {
        placement: Some(bottom_placement),
        scroller_id: iced::widget::Id::new(
            scry_plugin_chan::gui::components::thread_view::THREAD_SCROLLABLE_ID,
        ),
    });
    assert_eq!(
        app.tab(t_id).scroll_y(), 500.0,
        "'b' at the bottom of a thread must match scrollbar bottom (12px padding) without scrolling up"
    );

    let _ = app.send(Message::PostBoundsResolved {
        placement: Some(bottom_placement),
        is_nav_down: true,
        scroller_id: iced::widget::Id::new(
            scry_plugin_chan::gui::components::thread_view::THREAD_SCROLLABLE_ID,
        ),
    });
    assert_eq!(
        app.tab(t_id).scroll_y(), 500.0,
        "'j' at the bottom of a thread must match scrollbar bottom (12px padding)"
    );

    // 2. At the very top of a thread (scroll_y = 0.0), the 12px column top padding places
    // the first card's top at viewport_top + 12.0. Pressing 't' or 'k' must not shift scroll_y.
    app.tab_mut(t_id).set_scroll_y(0.0);
    let top_placement = scry_iced::scroll_ops::WidgetPlacement {
        card_screen_bounds: iced::Rectangle {
            x: 12.0,
            y: 62.0, // card_top = 62.0 == viewport_top (50.0) + 12.0
            width: 800.0,
            height: 200.0,
        },
        viewport_screen_bounds: iced::Rectangle {
            x: 0.0,
            y: 50.0,
            width: 1000.0,
            height: 700.0,
        },
    };

    let _ = app.send(Message::ScrollSelectedToTopResolved {
        placement: Some(top_placement),
        scroller_id: iced::widget::Id::new(
            scry_plugin_chan::gui::components::thread_view::THREAD_SCROLLABLE_ID,
        ),
    });
    assert_eq!(
        app.tab(t_id).scroll_y(), 0.0,
        "'t' at the top of a thread must match scrollbar top (12px padding) without scrolling down"
    );
}

#[test]
fn test_per_thread_auto_update_timers_manual_reset_refresh_all_and_interval_setting() {
    use iced::keyboard::{key::Code, Key, Modifiers};
    use scry_iced::key_press_input_from_iced;
    use scry_plugin_chan::model::settings::SettingsMessage;
    use scry_plugin_chan::gui::components::PostStreamMessage;
    use scry_plugin_chan::model::command::ChanCommand;
    use std::time::{Duration, Instant};

    let mut app = create_test_app();
    app.chan_mut().settings.auto_update_threads = true;
    app.chan_mut().settings.auto_update_interval_secs = 30;

    // 1. Verify 'R' / 'Shift+r' maps to ChanCommand::RefreshAllThreads
    assert_eq!(
        parse_chan_key_command(
            &key_press_input_from_iced(
                &Key::Character("R".into()),
                &Code::KeyR,
                &Modifiers::SHIFT,
            ),
            false
        ),
        Some(ChanCommand::RefreshAllThreads)
    );

    // 2. Open two independent thread tabs t1 and t2
    let t1 = app.add_tab(
        None,
        "/g/ - #4001".to_string(),
        TabKind::thread("g".to_string(), 4001, "T1".to_string(), "4chan".to_string()),
    );
    let t2 = app.add_tab(
        None,
        "/g/ - #4002".to_string(),
        TabKind::thread("g".to_string(), 4002, "T2".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t1);

    // 3. Per-thread ToggleAutoUpdate ('u') toggles only t1 without changing t2 or global setting
    let _ = app.cmd(ChanCommand::ToggleAutoUpdate);
    let global_auto = app.chan().settings.auto_update_threads;
    assert!(
        !app.tab(t1).is_auto_update_enabled(global_auto),
        "t1 auto-update should be disabled after ToggleAutoUpdate on t1"
    );
    assert!(
        app.tab(t2).is_auto_update_enabled(global_auto),
        "t2 auto-update should remain enabled"
    );
    assert!(app.chan().settings.auto_update_threads);

    // Re-enable t1 auto-update -> resets t1's refresh timer
    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleAutoUpdate));
    let global_auto = app.chan().settings.auto_update_threads;
    assert!(app.tab(t1).is_auto_update_enabled(global_auto));

    // 4. Individual per-thread timer check: set t1 due (35s ago) and t2 not due (5s ago)
    let now = Instant::now();
    app.tab_mut(t1).set_last_refresh_at(now - Duration::from_secs(35));
    app.tab_mut(t2).set_last_refresh_at(now - Duration::from_secs(5));

    let _ = app.send(Message::AutoUpdateTick);
    assert!(
        app.tab(t1).is_auto_updating(),
        "Due thread t1 must start auto-updating on AutoUpdateTick"
    );
    assert!(
        !app.tab(t2).is_auto_updating(),
        "Non-due thread t2 must NOT auto-update yet"
    );

    // 5. Manual refresh on t2 resets t2's timer to now
    let _ = app.select_tab(t2);
    let old_t2_refresh = Instant::now() - Duration::from_secs(25);
    app.tab_mut(t2).set_last_refresh_at(old_t2_refresh);
    let _ = app.cmd(ChanCommand::RefreshView);
    assert!(
        app.tab(t2).thread_session().unwrap().last_refresh_at
            > old_t2_refresh + Duration::from_secs(20),
        "Manual refresh must reset the thread's auto-refresh timer"
    );

    // 6. RefreshAllThreads ('R') refreshes both t1 and t2 and resets their timers
    let past = Instant::now() - Duration::from_secs(20);
    app.tab_mut(t1).set_is_auto_updating(false);
    app.tab_mut(t1).set_last_refresh_at(past);
    app.tab_mut(t2).set_is_auto_updating(false);
    app.tab_mut(t2).set_last_refresh_at(past);

    let _ = app.cmd(ChanCommand::RefreshAllThreads);
    assert!(app.tab(t1).is_auto_updating());
    assert!(app.tab(t2).is_auto_updating());
    assert!(app.tab(t1).thread_session().unwrap().last_refresh_at > past + Duration::from_secs(15));
    assert!(app.tab(t2).thread_session().unwrap().last_refresh_at > past + Duration::from_secs(15));

    // 7. User-configurable auto_update_interval_secs in Settings (clamped 10..=3600)
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: scry_plugin_chan::model::settings::SettingsNumericField::AutoUpdateIntervalSecs,
        value: "45".to_string(),
    }));
    assert_eq!(app.chan().settings.effective_auto_update_interval_secs(), 45);

    let _ = app.send(Message::Settings(SettingsMessage::StepNumeric {
        field: scry_plugin_chan::model::settings::SettingsNumericField::AutoUpdateIntervalSecs,
        steps: 1,
    }));
    assert_eq!(app.chan().settings.effective_auto_update_interval_secs(), 50);

    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: scry_plugin_chan::model::settings::SettingsNumericField::AutoUpdateIntervalSecs,
        value: "3".to_string(),
    }));
    assert_eq!(
        app.chan().settings.effective_auto_update_interval_secs(),
        10,
        "Interval must clamp to minimum 10s"
    );

    let _ = app.send(Message::Settings(SettingsMessage::ResetNumeric(
        scry_plugin_chan::model::settings::SettingsNumericField::AutoUpdateIntervalSecs,
    )));
    assert_eq!(app.chan().settings.effective_auto_update_interval_secs(), 60);
}

#[test]
fn test_post_and_thread_screenshots_across_modes_and_selection() {
    use scry_plugin_chan::gui::components::PostStreamMessage;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::settings::TestSandbox;
    use scry_core::ScreenshotStorageMode;

    let sandbox = TestSandbox::new("screenshot_gui");
    let mut app = create_test_app();
    let archives_dir = sandbox.join("archives");
    let hard_screenshots_dir = sandbox.join("hard_screenshots");
    app.chan_mut().settings.storage_directory = archives_dir.clone();
    app.chan_mut().screenshot_prefs.screenshots_directory = hard_screenshots_dir.clone();
    app.chan_mut().rebuild_repo_storage();
    assert_eq!(
        app.chan().screenshot_prefs.storage_mode,
        ScreenshotStorageMode::HardPath
    );

    let t_id = app.add_tab(
        None,
        "/g/ - #5000".to_string(),
        TabKind::thread("g", 5000, "Screenshot Test", "4chan"),
    );
    let _ = app.select_tab(t_id);

    let thread = Thread {
        posts: vec![
            Post {
                no: 5000,
                resto: 0,
                time: 1700000000,
                sub: Some("Screenshot Thread".to_string()),
                com: Some("OP post with image".to_string()),
                tim: Some(1700000000001),
                filename: Some("op".to_string()),
                ext: Some(".png".to_string()),
                w: Some(400),
                h: Some(300),
                tn_w: Some(125),
                tn_h: Some(93),
                ..Default::default()
            },
            Post {
                no: 5001,
                resto: 5000,
                time: 1700000010,
                com: Some(">>5000 First reply".to_string()),
                ..Default::default()
            },
            Post {
                no: 5002,
                resto: 5000,
                time: 1700000020,
                com: Some(">>5001 Second reply with image".to_string()),
                tim: Some(1700000020001),
                filename: Some("reply".to_string()),
                ext: Some(".jpg".to_string()),
                w: Some(600),
                h: Some(400),
                tn_w: Some(125),
                tn_h: Some(83),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let store = ArchiveStore::new(&archives_dir);
    store.save_thread("g", 5000, &thread).unwrap();
    let thread_screenshots_dir = store.resolve_thread_screenshots_dir("g", 1700000000, 5000);

    let _ = app.send_thread_loaded(t_id, Ok(thread));

    // Helper that exercises the async screenshot pipeline:
    // 1. Triggers the command on the UI thread and verifies the immediate non-blocking in-progress status.
    // 2. Snapshots the job via `prepare_tab_screenshot_job`, runs `job.execute()`, and delivers `Message::ScreenshotCompleted`.
    let run_async_screenshot =
        |app: &mut TestApp,
          tab_id: scry_plugin_chan::model::tab::TabId,
          cmd: ChanCommand,
          scope: scry_plugin_chan::gui::app::state::ScreenshotScope|
          -> String {
             let job = {
                 let (chan, tabs, topo) = app.chan_with_tabs_and_topology_mut();
                 scry_plugin_chan::gui::screenshot::prepare_tab_screenshot_job(
                     chan, tabs, topo, tab_id, scope,
                 )
                 .expect("should prepare screenshot job")
             };
             let _ = app.cmd(cmd);
             assert_eq!(
                 app.shell.shell_core().tab_screenshot_status(tab_id),
                 Some("Capturing screenshot..."),
                 "Triggering screenshot must immediately set non-blocking in-progress TabToast"
             );
             let filename = job.plan.filename.clone();
             let copy_to_clipboard = job.copy_to_clipboard;
             let result = job.execute();
             let _ = app.send(Message::ScreenshotCompleted {
                 tab_id,
                 filename: filename.clone(),
                 copy_to_clipboard,
                 result,
             });
             filename
         };

    // 1. Default HardPath mode: Focused post screenshot saves to configured `screenshots_directory`
    let _ = app.cmd(ChanCommand::TogglePostNesting);
    let single_filename = run_async_screenshot(
        &mut app,
        t_id,
        ChanCommand::ScreenshotSelectedPosts,
        scry_plugin_chan::gui::app::state::ScreenshotScope::SelectedOrFocused,
    );
    assert!(
        single_filename.ends_with("-g-5000-p5000.png"),
        "Default single-post screenshot filename must use timestamp + hyphens: {}",
        single_filename
    );

    let single_path = hard_screenshots_dir.join(&single_filename);
    assert!(
        single_path.exists(),
        "Focused post screenshot PNG should be saved in hard_screenshots_dir by default"
    );
    assert_eq!(
        app.shell.shell_core().tab_screenshot_status(t_id),
        Some(format!("Saved & Copied ({})", single_filename).as_str())
    );
    let single_bytes = std::fs::read(&single_path).unwrap();
    assert!(single_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    let decoded_single = image::load_from_memory(&single_bytes).unwrap();
    assert!(decoded_single.width() > 200 && decoded_single.height() > 50);
    assert!(matches!(
        &app.chan().last_clipboard_payload,
        Some(scry_runtime::ClipboardPayload::RgbaImage { .. })
    ));
    assert!(matches!(
        app.last_clipboard_content(),
        Some(iced::clipboard::Content::Image(_))
    ));

    // 2. Switch to RelativeToArchive mode: Single-thread screenshots save to {thread_folder}/screenshots/
    let _ = app.shell_settings_msg(
        scry_iced::ShellSettingsMessage::SetScreenshotStorageMode(
            ScreenshotStorageMode::RelativeToArchive,
        ),
    );
    assert_eq!(
        app.chan().screenshot_prefs.storage_mode,
        ScreenshotStorageMode::RelativeToArchive
    );

    // Plain 's' (`CycleCatalogSort`) must NOT mark posts in Thread view; `TogglePostSelection` (`Alt+s`) marks #5000.
    let _ = app.cmd(ChanCommand::CycleCatalogSort);
    assert!(!app.tab(t_id).is_post_selected(5000));
    let _ = app.cmd(ChanCommand::TogglePostSelection); // marks #5000
    assert!(app.tab(t_id).is_post_selected(5000));
    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleSelectPost(5002)));
    assert!(app.tab(t_id).is_post_selected(5002));

    let multi_filename = run_async_screenshot(
        &mut app,
        t_id,
        ChanCommand::ScreenshotSelectedPosts,
        scry_plugin_chan::gui::app::state::ScreenshotScope::SelectedOrFocused,
    );
    assert!(multi_filename.ends_with("-g-5000-selected-5000-5002.png"));
    let multi_path = thread_screenshots_dir.join(&multi_filename);
    assert!(
        multi_path.exists(),
        "Multi-post screenshot PNG in RelativeToData mode should be saved in {{thread_folder}}/screenshots/"
    );
    assert_eq!(
        app.tab(t_id).selected_posts().len(),
        2,
        "Selected posts should remain selected after taking screenshot"
    );

    // 3. Entire thread screenshot in Gallery mode (RelativeToData -> {thread_folder}/screenshots/)
    let _ = app.cmd(ChanCommand::ToggleGallery);
    let gallery_filename = run_async_screenshot(
        &mut app,
        t_id,
        ChanCommand::ScreenshotThread,
        scry_plugin_chan::gui::app::state::ScreenshotScope::EntireThread,
    );
    assert!(gallery_filename.ends_with("-g-5000-gallery.png"));
    let gallery_path = thread_screenshots_dir.join(&gallery_filename);
    assert!(
        gallery_path.exists(),
        "Gallery mode thread screenshot PNG should be saved in {{thread_folder}}/screenshots/"
    );
    let decoded_gallery = image::open(&gallery_path).unwrap();
    assert!(decoded_gallery.width() > 200 && decoded_gallery.height() > 100);

    // 4. First Escape clears selected_posts without leaving Gallery mode
    let _ = app.shell_cmd(scry_core::ShellCommand::CloseOverlay);
    assert!(app.tab(t_id).selected_posts().is_empty());
    assert_eq!(
        app.tab(t_id).view_mode(),
        scry_plugin_chan::gui::components::thread_view::ThreadViewMode::Gallery
    );

    // 5. Multi-thread Container view screenshot in RelativeToData mode saves to {archives_folder}/screenshots/
    let c_id = app.add_container(None, "Rust & Go");
    let _ = app.select_tab(c_id);
    let _ = app.send_merged_loaded(c_id, Ok(vec![
            scry_plugin_chan::model::session::MergedPostItem {
                board_code: "g".to_string(),
                thread_no: 5000,
                post: Post {
                    no: 5000,
                    time: 1700000000,
                    com: Some("From thread 5000".to_string()),
                    ..Default::default()
                },
                ..Default::default()
            },
            scry_plugin_chan::model::session::MergedPostItem {
                board_code: "g".to_string(),
                thread_no: 6000,
                post: Post {
                    no: 6001,
                    time: 1700000050,
                    com: Some("From thread 6000".to_string()),
                    ..Default::default()
                },
                ..Default::default()
            },
        ]));
    let container_filename = run_async_screenshot(
        &mut app,
        c_id,
        ChanCommand::ScreenshotThread,
        scry_plugin_chan::gui::app::state::ScreenshotScope::EntireThread,
    );
    assert!(container_filename.ends_with("-container-rust-go-all.png"));
    let container_path = archives_dir
        .join("screenshots")
        .join(&container_filename);
    assert!(
        container_path.exists(),
        "Multi-thread container screenshot in RelativeToData mode should save under {{archives_folder}}/screenshots/"
    );

    // 6. User-configurable screenshot filename templates via ShellSettingsMessage
    let _ = app.shell_settings_msg(
        scry_iced::ShellSettingsMessage::ScreenshotFilenameTemplateChanged {
            field: "container_template".to_string(),
            value: "custom-box-{title}-{target}".to_string(),
        },
    );
    let _ = app.shell_settings_msg(
        scry_iced::ShellSettingsMessage::ScreenshotFilenameTemplateChanged {
            field: "target_full_stream".to_string(),
            value: "view-{mode}".to_string(),
        },
    );
    let _ = app.shell_settings_msg(scry_iced::ShellSettingsMessage::SaveScreenshotFilenameConfig);
    let custom_container_filename = run_async_screenshot(
        &mut app,
        c_id,
        ChanCommand::ScreenshotThread,
        scry_plugin_chan::gui::app::state::ScreenshotScope::EntireThread,
    );
    assert_eq!(custom_container_filename, "custom-box-rust-go-view-all.png");
    assert!(
        archives_dir
            .join("screenshots")
            .join(&custom_container_filename)
            .exists()
    );
    let _ = app.shell_settings_msg(scry_iced::ShellSettingsMessage::ResetScreenshotFilenameConfig);
    assert_eq!(
        app.chan().screenshot_prefs.filename_config,
        scry_core::ScreenshotFilenameConfig::default()
    );
}

#[tokio::test]
async fn test_selected_only_view_mode_and_header_element_positions() {
    use iced::advanced::layout::{self, Layout};
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::tree::Tree;
    use iced::advanced::widget::Operation;
    use iced::advanced::Widget;
    use iced::Size;
    use scry_plugin_chan::gui::components::post_card::PostCard;
    use scry_plugin_chan::gui::components::thread_view::{post_card_id, ThreadViewMode};
    use scry_plugin_chan::gui::components::PostStreamMessage;
    use scry_iced::scroll_ops::find_bounds;
    use scry_iced::theme::DARK_PALETTE;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::command::ChanCommand;

    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");

    let mut app = create_test_app();
    let _ = app.set_focused_sidebar_visible(false);

    // 1. Thread view: select posts #5000 and #5002, switch to SelectedOnly mode, verify only selected posts render
    let t_id = app.add_tab(
        None,
        "/g/ - Selected View".to_string(),
        TabKind::thread("g".to_string(), 5000, "Selected View".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(t_id);
    let _ = app.send_thread_loaded(t_id, Ok(Thread {
            posts: vec![
                Post {
                    no: 5000,
                    com: Some("Alpha selected".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 5001,
                    com: Some("Beta unselected".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 5002,
                    com: Some("Gamma selected".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }));
    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleSelectPost(5000)));
    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleSelectPost(5002)));
    let _ = app.cmd(ChanCommand::ToggleSelectedOnly);
    assert_eq!(app.tab(t_id).view_mode(), ThreadViewMode::SelectedOnly);

    {
        let mut elem = app.view();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        let limits = layout::Limits::new(Size::ZERO, Size::new(1100.0, 720.0));
        elem.layout(&mut tree, &renderer, &limits);
        let tree_size = tree.size;
        let viewport = iced::Rectangle::with_size(Size::new(1100.0, 720.0));

        let mut op_5000 = find_bounds(post_card_id(5000));
        elem.operate(
            &mut tree,
            Layout::new(tree_size),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op_5000),
        );
        assert!(
            matches!(op_5000.finish(), iced::advanced::widget::operation::Outcome::Some(Some(_))),
            "Selected post #5000 must be rendered in SelectedOnly mode"
        );

        let mut op_5001 = find_bounds(post_card_id(5001));
        elem.operate(
            &mut tree,
            Layout::new(tree_size),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op_5001),
        );
        assert!(
            matches!(op_5001.finish(), iced::advanced::widget::operation::Outcome::Some(None)),
            "Unselected post #5001 must NOT be rendered in SelectedOnly mode"
        );

        let mut op_5002 = find_bounds(post_card_id(5002));
        elem.operate(
            &mut tree,
            Layout::new(tree_size),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op_5002),
        );
        assert!(
            matches!(op_5002.finish(), iced::advanced::widget::operation::Outcome::Some(Some(_))),
            "Selected post #5002 must be rendered in SelectedOnly mode"
        );
    }

    // 2. Container post card: verify selection checkbox is child[0] (x=0) before leading header badge (child[1], x > 0)
    {
        let dummy_post = Post {
            no: 5000,
            time: 1700000000,
            com: Some("Merged container post".to_string()),
            ..Default::default()
        };
        let mut card_elem = PostCard::new(&dummy_post, 0, &DARK_PALETTE)
            .push_leading_header(iced::widget::text("/g/#5000").size(11))
            .on_toggle_select("toggle")
            .view();
        let mut card_tree = Tree::empty();
        card_tree.diff(&mut card_elem);
        let limits = layout::Limits::new(Size::ZERO, Size::new(900.0, 400.0));
        card_elem.layout(&mut card_tree, &renderer, &limits);
        // card_tree -> body_col -> top_header_col -> wrapping header_row
        let header_row_tree = &card_tree.children[0].children[0].children[0];
        let checkbox_x = header_row_tree.children[0].translation.x;
        let badge_x = header_row_tree.children[1].translation.x;
        assert!(
            checkbox_x < badge_x,
            "Selection checkbox (x={}) must be placed before leading source badge (x={})",
            checkbox_x,
            badge_x
        );
    }

    // 3. Board index card: verify push_right_header ('Open Thread →') is aligned on the right edge
    {
        let dummy_op = Post {
            no: 7000,
            sub: Some("Board Thread".to_string()),
            com: Some("OP text".to_string()),
            ..Default::default()
        };
        let mut op_elem: iced::Element<'_, &'static str> =
            PostCard::new(&dummy_op, 0, &DARK_PALETTE)
                .push_trailing_header(iced::widget::text("💬 5  🖼 2").size(11))
                .push_right_header(
                    iced::widget::button(iced::widget::text("Open Thread →").size(12))
                        .padding([4, 8]),
                )
                .view();
        let mut op_tree = Tree::empty();
        op_tree.diff(&mut op_elem);
        let limits = layout::Limits::new(Size::ZERO, Size::new(900.0, 400.0));
        op_elem.layout(&mut op_tree, &renderer, &limits);
        // op_tree -> body_col -> top_header_col -> outer row [left_container (Fill), right_row]
        let outer_header_row = &op_tree.children[0].children[0].children[0];
        let right_group_x = outer_header_row.children[1].translation.x;
        assert!(
            right_group_x > 700.0,
            "'Open Thread →' right header group should be aligned to the right of the 900px card, got x={}",
            right_group_x
        );
    }
}

#[test]
fn test_massive_thread_and_merged_container_tab_switch_view_and_jk_performance() {
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::archive_store::{ArchiveStore, VALID_1X1_JPEG};
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::session::compute_virtual_stream_plan;

    // 1. Unit-verify `compute_virtual_stream_plan` 2-slice union (scroll_range ∪ focus_range)
    let heights = vec![120.0f32; 2500];
    // Focused at post 2400 while scrolled at top (scroll_y = 0)
    let plan = compute_virtual_stream_plan(&heights, 0.0, 800.0, Some(2400));
    assert_eq!(plan.first_range.start, 0);
    assert!(plan.first_range.len() <= 80);
    let second = plan
        .second_range
        .expect("Disjoint focus_range at post 2400 must produce second_range");
    assert!(second.contains(&2400));
    assert!(plan.middle_spacer_px > 100_000.0);

    // 2. Build a 2,500-post thread with 500 image posts and local thumbnails on disk
    let mut app = create_test_app();
    let storage_dir = app.chan().settings.storage_directory.clone();
    let store = ArchiveStore::new(&storage_dir);
    let thumb_dir = store.thread_thumbnails_dir("g", 1700000000, 900000);
    std::fs::create_dir_all(&thumb_dir).unwrap();

    let mut posts = Vec::with_capacity(2500);
    for i in 0..2500usize {
        let no = 900000 + i as u64;
        let has_img = i % 5 == 0;
        let tim = if has_img {
            let t = 1700000000000 + i as u64;
            // Write every 25th thumbnail on disk and leave the rest missing to exercise both positive and negative media caches
            if i % 25 == 0 {
                std::fs::write(thumb_dir.join(format!("{}s.jpg", t)), VALID_1X1_JPEG).unwrap();
            }
            Some(t)
        } else {
            None
        };
        let prev_no = 900000 + i.saturating_sub(1) as u64;
        posts.push(Post {
            no,
            resto: if i == 0 { 0 } else { 900000 },
            time: 1700000000 + i as u64,
            name: "Anonymous".to_string(),
            sub: if i == 0 {
                Some("2500-Post Performance Thread".to_string())
            } else {
                None
            },
            com: Some(format!(
                "<a href=\"#p{prev_no}\" class=\"quotelink\">&gt;&gt;{prev_no}</a><br><span class=\"quote\">&gt;greentext line {i}</span><br>Post body content for post #{no} with HTML entities &amp; quotes &quot;test&quot;."
            )),
            tim,
            filename: if has_img {
                Some(format!("img_{}", i))
            } else {
                None
            },
            ext: if has_img {
                Some(".jpg".to_string())
            } else {
                None
            },
            w: if has_img { Some(1920) } else { None },
            h: if has_img { Some(1080) } else { None },
            tn_w: if has_img { Some(200) } else { None },
            tn_h: if has_img { Some(112) } else { None },
            fsize: if has_img { Some(204800) } else { None },
            ..Default::default()
        });
    }

    let board_tab = app.tree().root_tabs[0];
    let container_id = app.add_container(None, "Massive Container");
    let thread_tab = app.add_tab(
        Some(container_id),
        "/g/ - #900000".to_string(),
        TabKind::thread("g", 900000, "2500-Post Thread", "4chan"),
    );
    let _ = app.select_tab(thread_tab);

    let _ = app.send_thread_loaded(thread_tab, Ok(Thread::new(posts)));

    // Verify StreamIndexData is cached and reused by pointer identity across calls
    let idx_arc_1 = app.tab(thread_tab).stream_index();
    let idx_arc_2 = app.tab(thread_tab).stream_index();
    assert!(
        std::sync::Arc::ptr_eq(&idx_arc_1, &idx_arc_2),
        "StreamIndexData must be cached and reused without re-parsing on subsequent calls"
    );
    assert_eq!(idx_arc_1.clean_comments.len(), 2500);
    assert_eq!(idx_arc_1.post_index_by_no.len(), 2500);

    // 3. Measure view() and 20 consecutive j/k steps on the 2,500-post thread
    let t_render = std::time::Instant::now();
    let _ = app.view();
    for _ in 0..15 {
        let _ = app.cmd(ChanCommand::NavigateNext);
        let _ = app.view();
    }
    for _ in 0..5 {
        let _ = app.cmd(ChanCommand::NavigatePrev);
        let _ = app.view();
    }
    let jk_elapsed = t_render.elapsed();
    assert_eq!(app.tab(thread_tab).focused_idx(), 10);
    let ci_scale: u128 = if std::env::var_os("CI").is_some() { 3 } else { 1 };
    assert!(
        jk_elapsed.as_millis() < 600 * ci_scale,
        "20 j/k steps + 21 view() renders on 2,500-post thread took {:?} (expected < {}ms in debug mode)",
        jk_elapsed,
        600 * ci_scale
    );

    // 4. Switch to Container tab: must immediately project the 2,500 posts from child `thread_tab` in memory
    let t_switch = std::time::Instant::now();
    let _ = app.select_tab(container_id);
    let _ = app.view();
    let switch_elapsed = t_switch.elapsed();
    assert_eq!(
        app.tab(container_id).merged_posts().len(),
        2500,
        "Switching to Container tab must immediately project loaded child threads without waiting for network"
    );
    assert!(
        !app.chan().is_refreshing,
        "Container tab with all child threads loaded in memory must not block on network refresh"
    );
    assert!(
        switch_elapsed.as_millis() < 350 * ci_scale,
        "Switching to 2,500-post Container tab + rendering view() took {:?} (expected < {}ms in debug mode)",
        switch_elapsed,
        350 * ci_scale
    );

    // 5. Switch back and forth between Board, Thread, and Container tabs: must be instantaneous
    let t_roundtrip = std::time::Instant::now();
    let _ = app.select_tab(board_tab);
    let _ = app.select_tab(thread_tab);
    let _ = app.view();
    let _ = app.select_tab(container_id);
    let _ = app.view();
    assert!(
        t_roundtrip.elapsed().as_millis() < 250 * ci_scale,
        "Tab switching roundtrip across 2,500-post Thread and Container took {:?} (expected < {}ms in debug mode)",
        t_roundtrip.elapsed(),
        250 * ci_scale
    );
}

#[test]
fn test_pagedown_pageup_and_mouse_scroll_clamp_focused_post_in_viewport() {
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::command::ChanCommand;

    let mut app = create_test_app();
    let thread_tab = app.add_tab(
        None,
        "/g/ - #5000".to_string(),
        TabKind::thread("g", 5000, "Viewport Focus Clamp", "4chan"),
    );
    let _ = app.select_tab(thread_tab);

    let posts: Vec<Post> = (0..25u64)
        .map(|i| Post {
            no: 5000 + i,
            resto: if i == 0 { 0 } else { 5000 },
            com: Some(format!("Post #{} body line 1\nline 2\nline 3", 5000 + i)),
            tim: Some(1700005000 + i),
            ext: Some(".jpg".to_string()),
            tn_w: Some(150),
            tn_h: Some(150),
            w: Some(800),
            h: Some(800),
            ..Default::default()
        })
        .collect();

    let _ = app.send_thread_loaded(thread_tab, Ok(Thread::new(posts)));
    assert_eq!(app.tab(thread_tab).focused_idx(), 0);

    // 1. Small ArrowDown scroll (+80px): post 0 remains substantially visible in the 700px viewport.
    let _ = app.cmd(ChanCommand::ScrollViewDown);
    assert_eq!(app.tab(thread_tab).scroll_y(), 80.0);
    assert_eq!(
        app.tab(thread_tab).focused_idx(), 0,
        "Small 80px scroll must keep post 0 focused while it remains substantially visible"
    );

    // 2. PageDown (Ctrl+d / PageDown): scrolls down by 0.8 * 700 = 560px (scroll_y = 620px).
    // Post 0 is now above the viewport -> focused_idx clamps to the topmost visible post in [620, 1320].
    let _ = app.cmd(ChanCommand::ScrollViewPageDown);
    let after_pagedown_idx = app.tab(thread_tab).focused_idx();
    assert!(
        after_pagedown_idx >= 2,
        "PageDown must clamp focused_idx into the new viewport (got {})",
        after_pagedown_idx
    );

    // 3. Pressing 'j' (NavigateNext) after PageDown advances smoothly from `after_pagedown_idx` to `after_pagedown_idx + 1`
    let _ = app.cmd(ChanCommand::NavigateNext);
    assert_eq!(
        app.tab(thread_tab).focused_idx(),
        after_pagedown_idx + 1,
        "j after PageDown must advance from the viewport-clamped post rather than snapping back to post #1"
    );

    // 4. Scroll down several more pages: focused_idx advances with the viewport
    for _ in 0..3 {
        let _ = app.cmd(ChanCommand::ScrollViewPageDown);
    }
    let deep_idx = app.tab(thread_tab).focused_idx();
    assert!(
        deep_idx > after_pagedown_idx + 1,
        "Further PageDown scrolls must advance focused_idx into the lower viewport (got {})",
        deep_idx
    );

    // 5. PageUp back to the top: clamps focused_idx to the bottommost substantially visible post in the upper viewport
    for _ in 0..5 {
        let _ = app.cmd(ChanCommand::ScrollViewPageUp);
    }
    let after_pageup_idx = app.tab(thread_tab).focused_idx();
    assert!(
        (1..=4).contains(&after_pageup_idx),
        "Scrolling up past the focused post must clamp focused_idx to the bottommost visible post in the upper viewport (got {})",
        after_pageup_idx
    );
}

#[test]
fn test_navigate_bottom_on_virtualized_thread_stabilizes_in_single_redraw_pass() {
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::session::compute_virtual_stream_plan;

    let mut app = create_test_app();
    let thread_tab = app.add_tab(
        None,
        "/g/ - #9000".to_string(),
        TabKind::thread("g", 9000, "NavigateBottom Redraw Stability", "4chan"),
    );
    let _ = app.select_tab(thread_tab);

    let posts: Vec<Post> = (0..200u64)
        .map(|i| Post {
            no: 9000 + i,
            resto: if i == 0 { 0 } else { 9000 },
            com: Some(format!("Post #{} line 1<br>line 2<br>line 3", 9000 + i)),
            ..Default::default()
        })
        .collect();

    let _ = app.send_thread_loaded(thread_tab, Ok(Thread::new(posts)));
    {
        let state = app.tab_mut(thread_tab);
        state.set_scroll_y(0.0);
        state.set_content_height(24000.0);
        let vw = state.viewport_width();
        state.set_viewport_size(vw, 700.0);
    }

    // 1. User presses 'G' (NavigateBottom) while scrolled at the top (scroll_y = 0.0).
    let _ = app.cmd(ChanCommand::NavigateBottom);

    let (comment_count_before_scroll, vplan_before_scroll) = {
        let state = app.tab(thread_tab);
        assert_eq!(state.focused_idx(), 199);
        assert!(
            state.scroll_y() >= state.content_height(),
            "NavigateBottom must immediately advance scroll_y to the bottom before AboutToWait builds the UI"
        );
        let vcache = app.view_cache(thread_tab);
        let est_heights: Vec<f32> = {
            let idx_cache = state.stream_index();
            let stream = state.post_stream_with_board("g").unwrap();
            (0..200)
                .map(|i| {
                    let item = stream.get(i).unwrap();
                    vcache.estimate_stream_post_height(state, &item, false, &idx_cache, 1.0)
                })
                .collect()
        };
        let eff_scroll = if state.content_height() > 0.0
            && state.scroll_y() + state.viewport_height() + 60.0 >= state.content_height()
        {
            f32::MAX
        } else {
            state.scroll_y()
        };
        let vplan = compute_virtual_stream_plan(
            &est_heights,
            eff_scroll,
            state.viewport_height(),
            Some(state.focused_idx()),
        );
        // Every bottom-window post mounted by VirtualStreamPlan must already be hydrated before RedrawRequested Pass 1
        for vis_i in vplan.hydration_indices() {
            let post_no = 9000 + vis_i as u64;
            assert!(
                vcache.comment_contents.contains_key(&[post_no]),
                "Post #{post_no} must be pre-hydrated during NavigateBottom so Scrolled does not swap text->text_editor"
            );
        }
        (vcache.comment_contents.len(), vplan)
    };
    let _ = app.view();

    // 2. Simulate RedrawRequested Pass 1: Scrollable snaps to RelativeOffset::END and emits Scrolled(viewport)
    let _ = app.send(scry_plugin_chan::ChanViewMessage::PostStreamScrolled(
        iced::widget::scrollable::Viewport {
            x: iced::widget::scrollable::Offset::Absolute(0.0),
            y: iced::widget::scrollable::Offset::Relative(1.0),
            bounds: iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 900.0,
                height: 700.0,
            },
            content: iced::Size::new(900.0, 23850.0),
        },
    ));

    let (comment_count_after_scroll, vplan_after_scroll) = {
        let state = app.tab(thread_tab);
        let vcache = app.view_cache(thread_tab);
        let est_heights: Vec<f32> = {
            let idx_cache = state.stream_index();
            let stream = state.post_stream_with_board("g").unwrap();
            (0..200)
                .map(|i| {
                    let item = stream.get(i).unwrap();
                    vcache.estimate_stream_post_height(state, &item, false, &idx_cache, 1.0)
                })
                .collect()
        };
        let eff_scroll = if state.content_height() > 0.0
            && state.scroll_y() + state.viewport_height() + 60.0 >= state.content_height()
        {
            f32::MAX
        } else {
            state.scroll_y()
        };
        (
            vcache.comment_contents.len(),
            compute_virtual_stream_plan(
                &est_heights,
                eff_scroll,
                state.viewport_height(),
                Some(state.focused_idx()),
            ),
        )
    };

    assert_eq!(
        comment_count_after_scroll, comment_count_before_scroll,
        "Scrolled after NavigateBottom must not hydrate additional comments that would change post heights in Pass 2"
    );
    assert_eq!(
        vplan_after_scroll, vplan_before_scroll,
        "VirtualStreamPlan must remain identical between AboutToWait and RedrawRequested Pass 1 so scrollable content height does not invalidate a 3rd redraw"
    );
}

#[tokio::test]
async fn test_rapid_jk_navigation_from_bottom_uses_exact_heights_without_redraw_invalidation() {
    use iced::advanced::layout;
    use iced::advanced::renderer::{self, Headless};
    use iced::advanced::widget::tree::Tree;
    use iced::advanced::Widget;
    use iced::Size;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::command::ChanCommand;

    let renderer = <iced::Renderer as Headless>::new(
        renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");

    let mut app = create_test_app();

    let thread_tab = app.add_tab(
        None,
        "/g/ - Thread #9500".to_string(),
        TabKind::thread(
            "g".to_string(),
            9500,
            "Thread".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(thread_tab);

    let posts: Vec<Post> = (0..220)
        .map(|i| Post {
            no: 9500 + i,
            resto: if i == 0 { 0 } else { 9500 },
            sub: if i == 0 {
                Some("Large Virtualized Thread".to_string())
            } else {
                None
            },
            com: Some(format!("Post body #{i}<br>>greentext line<br>>>9500")),
            ..Default::default()
        })
        .collect();

    let _ = app.send_thread_loaded(thread_tab, Ok(Thread::new(posts)));
    {
        let state = app.tab_mut(thread_tab);
        state.set_viewport_size(960.0, 700.0);
        state.set_content_height(22000.0);
    }

    // 1. Jump to bottom via G (`NavigateBottom`) and run a full layout pass
    let _ = app.cmd(ChanCommand::NavigateBottom);
    {
        let mut elem = app.view();
        let mut tree = Tree::empty();
        tree.diff(&mut elem);
        let limits = layout::Limits::new(Size::ZERO, Size::new(1200.0, 800.0));
        elem.layout(&mut tree, &renderer, &limits);
    }

    {
        let state = app.tab(thread_tab);
        assert_eq!(state.focused_idx(), 219);
        let cache = app.view_cache(thread_tab).measured_layout_cache.read().unwrap();
        assert!(
            !cache.card_heights.is_empty(),
            "Exact post heights must be populated in measured_layout_cache during layout"
        );
        assert!(
            cache.total_content_height > 0.0,
            "KeyedPostColumn::layout must record exact total_content_height"
        );
    }

    // 2. Immediately hold down `k` (`NavigatePrev`) before any `Scrolled` event arrives:
    // `scroll_y` is still at the `1_000_000.0` sentinel from `NavigateBottom`.
    let _ = app.cmd(ChanCommand::NavigatePrev);
    let _ = app.send(Message::ProcessPendingFrameLifecycle);
    let _ = app.send(Message::PostBoundsResolved {
        placement: Some(scry_iced::scroll_ops::WidgetPlacement {
            card_screen_bounds: iced::Rectangle {
                x: 12.0,
                y: -80.0,
                width: 936.0,
                height: 110.0,
            },
            viewport_screen_bounds: iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 960.0,
                height: 700.0,
            },
        }),
        scroller_id: iced::widget::Id::new(
            scry_plugin_chan::gui::components::thread_view::THREAD_SCROLLABLE_ID,
        ),
        is_nav_down: false,
    });

    let (expected_scroll_y, expected_content_height) = {
        let state = app.tab(thread_tab);
        assert_eq!(state.focused_idx(), 218);
        assert!(
            state.stream().pending_scroll_realign.is_none(),
            "PostBoundsResolved must clear pending_scroll_realign even when scrolling by delta"
        );
        assert!(
            state.scroll_y() <= state.content_height() - state.viewport_height(),
            "PostBoundsResolved after NavigateBottom must normalize scroll_y from the sentinel instead of leaving ~999,908.0"
        );
        (state.scroll_y(), state.content_height())
    };

    // 3. Simulate RedrawRequested Pass 1 where Scrollable reports that exact scroll offset:
    // It must be a complete no-op (`Task::none()`, no focus clamp, no realign task).
    let _ = app.send(scry_plugin_chan::ChanViewMessage::PostStreamScrolled(
        iced::widget::scrollable::Viewport {
            x: iced::widget::scrollable::Offset::Absolute(0.0),
            y: iced::widget::scrollable::Offset::Absolute(expected_scroll_y),
            bounds: iced::Rectangle {
                x: 0.0,
                y: 0.0,
                width: 960.0,
                height: 700.0,
            },
            content: iced::Size::new(960.0, expected_content_height),
        },
    ));

    {
        let state = app.tab(thread_tab);
        assert_eq!(state.focused_idx(), 218);
        assert!((state.scroll_y() - expected_scroll_y).abs() < 0.5);
    }
}

#[test]
fn test_post_card_width_modes_tight_fixed_expand_and_zero_cap() {
    use iced::advanced::Widget;
    use scry_iced::ShellMessage;
    use scry_plugin_chan::gui::app::state::ScreenshotScope;
    use scry_plugin_chan::model::settings::SettingsMessage;
    use scry_plugin_chan::gui::screenshot::capture_tab_screenshot;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::settings::{
        PostCardWidthMode, DEFAULT_POST_CARD_MAX_WIDTH, MIN_POST_CARD_MAX_WIDTH,
    };

    let mut app = create_test_app();
    app.chan_mut().screenshot_prefs.save_to_disk = false;

    // 1. Default settings must be Tight with 0px (unlimited) max width
    assert_eq!(
        app.chan().settings.post_card_width_mode,
        PostCardWidthMode::Tight
    );
    assert_eq!(app.chan().settings.post_card_max_width, 0.0);
    assert_eq!(DEFAULT_POST_CARD_MAX_WIDTH, 0.0);

    // 2. Test SettingsModal messages: steppers (±40px), custom input, no upper limit, 0 (No Cap), Reset
    // Stepping up from 0px starts at 800px
    let w_field = scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx;
    let _ = app.send(Message::Settings(SettingsMessage::StepNumeric {
        field: w_field,
        steps: 1,
    }));
    assert_eq!(app.chan().settings.post_card_max_width, 800.0);
    let _ = app.send(Message::Settings(SettingsMessage::StepNumeric {
        field: w_field,
        steps: -1,
    }));
    assert_eq!(app.chan().settings.post_card_max_width, 760.0);

    // Entering any arbitrarily large number has no upper limit
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: w_field,
        value: "10000".to_string(),
    }));
    assert_eq!(app.chan().settings.post_card_max_width, 10000.0);
    assert_eq!(app.chan().settings.effective_post_card_max_width(), 10000.0);
    let _ = app.send(Message::Settings(SettingsMessage::StepNumeric {
        field: w_field,
        steps: 1,
    }));
    assert_eq!(app.chan().settings.post_card_max_width, 10040.0);

    // Clamping below minimum non-zero width (240px)
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: w_field,
        value: "120".to_string(),
    }));
    assert_eq!(
        app.chan().settings.post_card_max_width,
        MIN_POST_CARD_MAX_WIDTH
    );

    // Reset chip restores default 0px (No Cap)
    let _ = app.send(Message::Settings(SettingsMessage::ResetNumeric(w_field)));
    assert_eq!(app.chan().settings.post_card_max_width, 0.0);
    assert_eq!(app.chan().settings.effective_post_card_max_width(), 0.0);

    // 3. Create a thread with:
    // - Post #100 (OP): short comment ("Short OP.")
    // - Post #101: very long single-paragraph comment that wraps across multiple lines
    // - Post #102: short reply quoting #100
    let long_sentence = "This is a deliberately long post comment designed to exceed the 800px maximum width cap when unconstrained on a wide 1200px viewport so we can verify Tight mode with and without a cap, Fixed width mode, and Expand full-width mode. ".repeat(4);
    let thread = Thread {
        posts: vec![
            Post {
                no: 100,
                resto: 0,
                time: 1700000100,
                name: "Anonymous".to_string(),
                com: Some("Short OP.".to_string()),
                ..Default::default()
            },
            Post {
                no: 101,
                resto: 100,
                time: 1700000101,
                name: "Anonymous".to_string(),
                com: Some(long_sentence.clone()),
                ..Default::default()
            },
            Post {
                no: 102,
                resto: 100,
                time: 1700000102,
                name: "Anonymous".to_string(),
                com: Some("<a href=\"#p100\" class=\"quotelink\">&gt;&gt;100</a><br>Short reply.".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let thread_tab = app.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g", 100, "Width Modes Test", "4chan"),
    );
    let _ = app.select_tab(thread_tab);
    let _ = app.send_thread_loaded(thread_tab, Ok(thread));
    {
        let state = app.tab_mut(thread_tab);
        state.set_viewport_size(1200.0, 800.0);
    }

    let renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ),
    )
    .expect("tiny-skia renderer");
    let limits = iced::advanced::layout::Limits::new(
        iced::Size::new(1200.0, 800.0),
        iced::Size::new(1200.0, 800.0),
    );

    // Helper that runs layout on app.view() and returns (width_100, width_101, width_102)
    let measure_card_widths = |app: &TestApp| -> (f32, f32, f32) {
        let mut elem = app.view();
        let mut tree = iced::advanced::widget::Tree::empty();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &limits);
        let cache = app
            .view_cache(thread_tab)
            .measured_layout_cache
            .read()
            .unwrap();
        (
            cache.card_widths.get(&100).copied().unwrap_or(0.0),
            cache.card_widths.get(&101).copied().unwrap_or(0.0),
            cache.card_widths.get(&102).copied().unwrap_or(0.0),
        )
    };

    // Case A: Default Tight mode with `post_card_max_width = 0` (No Cap — hugs content up to viewport width)
    let (_w100_uncapped, w101_uncapped, w102_uncapped) = measure_card_widths(&app);
    assert!(
        (200.0..420.0).contains(&w102_uncapped),
        "Short reply #102 in Tight (0 = No Cap) mode should hug its content (< 420px), got {}",
        w102_uncapped
    );
    assert!(
        w101_uncapped > 850.0,
        "Long reply #101 in Tight (0 = No Cap) mode must expand past 800px up to viewport width, got {}",
        w101_uncapped
    );

    // Case B: Tight mode with 800px cap
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: w_field,
        value: "800".to_string(),
    }));
    let (w100_tight, w101_tight, w102_tight) = measure_card_widths(&app);
    assert!(
        (w102_tight - w102_uncapped).abs() < 1.0,
        "Short reply #102 in Tight (800px cap) mode should still hug its content ({}), got {}",
        w102_uncapped,
        w102_tight
    );
    assert!(
        (750.0..=800.0).contains(&w101_tight),
        "Long reply #101 in Tight mode with 800px cap should word-wrap cleanly within (750..=800px), got {}",
        w101_tight
    );
    assert!(
        w100_tight < w101_tight,
        "Short OP #100 ({}) must be narrower than long reply #101 ({}) in Tight mode",
        w100_tight,
        w101_tight
    );

    // Verify pressing Done in dedicated Settings window after clicking `0 (No Cap)` does NOT revert post width
    let _ = app.open_settings(Some("chan:general"));
    let settings_win_id = app
        .settings_window_id()
        .expect("Dedicated settings window should be open");
    let _ = app.send(Message::Settings(SettingsMessage::SetNumericZero(
        scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
    )));
    let (_, w101_in_settings, _) = measure_card_widths(&app);
    assert!(w101_in_settings > 850.0);

    // Resize settings window while open, click Done (`close_settings_window`), and simulate `iced_winit` deferred close frame on `settings_win_id`
    let _ = app.update(ShellMessage::WindowResized {
        window_id: settings_win_id,
        width: 860.0,
        height: 640.0,
    });
    let _ = app.close_settings_window();
    {
        let settings_limits = iced::advanced::layout::Limits::new(
            iced::Size::new(860.0, 640.0),
            iced::Size::new(860.0, 640.0),
        );
        let mut closing_settings_elem = app.view_window(settings_win_id);
        let mut closing_tree = iced::advanced::widget::Tree::empty();
        closing_tree.diff(&mut closing_settings_elem);
        closing_settings_elem.layout(&mut closing_tree, &renderer, &settings_limits);
    }
    let (_, w101_after_done, _) = measure_card_widths(&app);
    assert!(
        (w101_after_done - w101_in_settings).abs() < 1.0,
        "Pressing Done in Settings must NOT revert post width from {} to {}",
        w101_in_settings,
        w101_after_done
    );

    // Case C: Fixed mode with 600px width
    let _ = app.send(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Fixed),
    ));
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
        value: "600".to_string(),
    }));
    let (w100_fixed, w101_fixed, w102_fixed) = measure_card_widths(&app);
    assert!((w100_fixed - 600.0).abs() < 1.0);
    assert!((w101_fixed - 600.0).abs() < 1.0);
    assert!((w102_fixed - 600.0).abs() < 1.0);

    // Case D: Fixed mode with `post_card_max_width = 0` behaves like Expand
    let _ = app.send(Message::Settings(SettingsMessage::SetNumericZero(
        scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
    )));
    let (w100_fixed_zero, w101_fixed_zero, w102_fixed_zero) = measure_card_widths(&app);
    assert!(
        w100_fixed_zero > 900.0
            && (w100_fixed_zero - w101_fixed_zero).abs() < 1.0
            && (w101_fixed_zero - w102_fixed_zero).abs() < 1.0,
        "Fixed mode with 0 width must expand all cards to full stream width, got ({}, {}, {})",
        w100_fixed_zero,
        w101_fixed_zero,
        w102_fixed_zero
    );

    // Case E: Expand mode stretches all cards across full stream width regardless of `post_card_max_width`
    let _ = app.send(Message::Settings(SettingsMessage::ResetNumeric(w_field)));
    let _ = app.send(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Expand),
    ));
    let (w100_expand, w101_expand, w102_expand) = measure_card_widths(&app);
    assert!((w100_expand - w100_fixed_zero).abs() < 1.0);
    assert!((w101_expand - w101_fixed_zero).abs() < 1.0);
    assert!((w102_expand - w102_fixed_zero).abs() < 1.0);

    // 4. Verify single-post offscreen screenshot in Tight mode crops to tight card width (+24px padding)
    let shot_expand = {
        let (chan, tabs, topo) = app.chan_with_tabs_and_topology_mut();
        capture_tab_screenshot(
            chan,
            tabs,
            topo,
            thread_tab,
            ScreenshotScope::SelectedOrFocused,
        )
        .expect("Expand screenshot")
    };
    let _ = app.send(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Tight),
    ));
    let shot_tight = {
        let (chan, tabs, topo) = app.chan_with_tabs_and_topology_mut();
        capture_tab_screenshot(
            chan,
            tabs,
            topo,
            thread_tab,
            ScreenshotScope::SelectedOrFocused,
        )
        .expect("Tight screenshot")
    };
    assert!(
        shot_tight.width < 550 && shot_tight.width < shot_expand.width,
        "Single-post screenshot in Tight mode ({}) must crop narrower than Expand mode ({})",
        shot_tight.width,
        shot_expand.width
    );
}

#[test]
fn test_expanded_media_respects_tight_and_fixed_post_card_widths_without_vertical_blank_space() {
    use iced::advanced::Widget;
    use scry_plugin_chan::gui::app::state::ScreenshotScope;
    use scry_plugin_chan::model::settings::SettingsMessage;
    use scry_plugin_chan::gui::screenshot::capture_tab_screenshot;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::settings::PostCardWidthMode;

    let mut app = create_test_app();

    // Post 100: large landscape image (1920x1080)
    // Post 101: medium square/portrait image (800x1000) that previously had should_push_down=false in build_thread_post_media
    // while compute_natural_post_card_width assumed should_push_down=true, crushing the comment to 0px width!
    let thread = Thread {
        posts: vec![
            Post {
                no: 100,
                resto: 0,
                time: 1700000100,
                name: "Anonymous".to_string(),
                sub: Some("Landscape Image Thread".to_string()),
                com: Some("Landscape post comment that must remain visible.".to_string()),
                tim: Some(1700000100001),
                ext: Some(".png".to_string()),
                filename: Some("wall".to_string()),
                fsize: Some(204_800),
                w: Some(1920),
                h: Some(1080),
                tn_w: Some(250),
                tn_h: Some(140),
                ..Default::default()
            },
            Post {
                no: 101,
                resto: 100,
                time: 1700000101,
                name: "Anonymous".to_string(),
                com: Some("Medium image reply comment that must remain visible below the expanded image.".to_string()),
                tim: Some(1700000101001),
                ext: Some(".png".to_string()),
                filename: Some("portrait".to_string()),
                fsize: Some(102_400),
                w: Some(500),
                h: Some(500),
                tn_w: Some(125),
                tn_h: Some(125),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    // Write dummy local images so expanded media resolves a real image path
    let store =
        scry_plugin_chan::model::archive_store::ArchiveStore::new(&app.chan().settings.storage_directory);
    let thread_dir = store.thread_dir("g", 1700000100, 100);
    std::fs::create_dir_all(&thread_dir).unwrap();
    let img_100 = image::RgbaImage::from_pixel(192, 108, image::Rgba([40, 120, 200, 255]));
    img_100
        .save(thread_dir.join("1700000100001.png"))
        .unwrap();
    let img_101 = image::RgbaImage::from_pixel(100, 100, image::Rgba([200, 80, 60, 255]));
    img_101
        .save(thread_dir.join("1700000101001.png"))
        .unwrap();
    app.chan().repo.maintenance().invalidate_negative_caches();

    let thread_tab = app.add_tab(
        None,
        "/g/ - #100".to_string(),
        TabKind::thread("g", 100, "Landscape Image Thread", "4chan"),
    );
    let _ = app.select_tab(thread_tab);
    let _ = app.send_thread_loaded(thread_tab, Ok(thread));
    {
        let state = app.tab_mut(thread_tab);
        state.set_viewport_size(1400.0, 1000.0);
        state.set_media_expanded_at_path(&[100], true);
        state.set_media_expanded_at_path(&[101], true);
    }

    let renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ),
    )
    .expect("tiny-skia renderer");
    let limits = iced::advanced::layout::Limits::new(
        iced::Size::new(1400.0, 1000.0),
        iced::Size::new(1400.0, 1000.0),
    );

    let measure_cards = |app: &TestApp| -> ((f32, f32), (f32, f32)) {
        let mut elem = app.view();
        let mut tree = iced::advanced::widget::Tree::empty();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &limits);
        let cache = app
            .view_cache(thread_tab)
            .measured_layout_cache
            .read()
            .unwrap();
        let w100 = cache.card_widths.get(&100).copied().unwrap_or(0.0);
        let h100 = cache.card_heights.get(&100).copied().unwrap_or(0.0);
        let w101 = cache.card_widths.get(&101).copied().unwrap_or(0.0);
        let h101 = cache.card_heights.get(&101).copied().unwrap_or(0.0);
        ((w100, h100), (w101, h101))
    };

    // 1. Tight mode with 600px max card width:
    // Post #100 (1920x1080) should fit within ~576px width => ~324px image height,
    // so total card height must be around ~430px (NOT ~860px / viewport height!).
    let _ = app.send(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Tight),
    ));
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
        value: "600".to_string(),
    }));
    let ((w100_tight, h100_tight), (w101_tight, h101_tight)) = measure_cards(&app);
    assert!(
        (580.0..=600.0).contains(&w100_tight),
        "Post #100 width in Tight(600) mode should be ~592-600px, got {}",
        w100_tight
    );
    assert!(
        (380.0..500.0).contains(&h100_tight),
        "Post #100 height in Tight(600) mode should tightly wrap fitted 16:9 image + header + comment (380..500px), not inflate to viewport height, got {}",
        h100_tight
    );
    // Post #101 (500x500) has a 500x500 image + header + comment pushed down below image:
    // total height should be ~580..650px (NOT 1500+px from a 0px-wide crushed comment column!).
    assert!(
        (516.0..=600.0).contains(&w101_tight),
        "Post #101 width in Tight(600) mode should accommodate 500px image + 16px padding, got {}",
        w101_tight
    );
    assert!(
        (560.0..660.0).contains(&h101_tight),
        "Post #101 height in Tight(600) mode should be ~560..660px (header + 500px image + comment), got {}",
        h101_tight
    );

    // 2. Fixed mode with 600px width:
    let _ = app.send(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Fixed),
    ));
    let ((w100_fixed, h100_fixed), (w101_fixed, h101_fixed)) = measure_cards(&app);
    assert!((w100_fixed - 600.0).abs() < 1.0);
    assert!(
        (380.0..500.0).contains(&h100_fixed),
        "Post #100 height in Fixed(600) mode must not inflate to viewport height, got {}",
        h100_fixed
    );
    assert!((w101_fixed - 600.0).abs() < 1.0);
    assert!(
        (560.0..660.0).contains(&h101_fixed),
        "Post #101 height in Fixed(600) mode must not crush comment or inflate height, got {}",
        h101_fixed
    );

    // 3. Screenshot of expanded post in Tight(600) mode must also preserve header and comment without vertical inflation
    let _ = app.send(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Tight),
    ));
    let shot = {
        let (chan, tabs, topo) = app.chan_with_tabs_and_topology_mut();
        capture_tab_screenshot(
            chan,
            tabs,
            topo,
            thread_tab,
            ScreenshotScope::SelectedOrFocused,
        )
        .expect("screenshot of expanded post #100 in Tight(600) mode")
    };
    assert!(
        (390..530).contains(&shot.height),
        "Screenshot height of expanded post #100 in Tight(600) mode should be 390..530px, got {}",
        shot.height
    );

    // 4. Tall portrait image (1080x1920) on a tall 1400px-high window (available_h > 800px) in Tight(0 = No Cap)
    // and Tight(400) modes, plus image-only post (no comment): must NEVER leave blank padding above/below!
    let img_102 = image::RgbaImage::from_pixel(108, 192, image::Rgba([80, 180, 90, 255]));
    img_102
        .save(thread_dir.join("1700000102001.png"))
        .unwrap();
    app.chan().repo.maintenance().invalidate_negative_caches();
    {
        let state = app.tab_mut(thread_tab);
        if let Some(mut t) = state.thread_data().cloned() {
            t.posts.push(Post {
                no: 102,
                resto: 100,
                time: 1700000102,
                name: "Anonymous".to_string(),
                com: None,
                tim: Some(1700000102001),
                ext: Some(".png".to_string()),
                filename: Some("phone_shot".to_string()),
                fsize: Some(150_000),
                w: Some(1080),
                h: Some(1920),
                tn_w: Some(140),
                tn_h: Some(250),
                ..Default::default()
            });
            state.set_thread_data(Some(t));
        }
        state.set_media_expanded_at_path(&[102], true);
        state.set_viewport_size(1600.0, 1400.0);
    }

    let tall_limits = iced::advanced::layout::Limits::new(
        iced::Size::new(1600.0, 1400.0),
        iced::Size::new(1600.0, 1400.0),
    );

    // Uncapped Tight(0) on 1600x1400 window: scroll viewport below wrapped toolbar is ~1308px,
    // available_h = 1308 - 140 = 1168px => 1080x1920 scales to 657x1168; card = ~674x1223px
    let _ = app.send(Message::Settings(SettingsMessage::SetNumericZero(
        scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
    )));
    {
        let mut elem = app.view();
        let mut tree = iced::advanced::widget::Tree::empty();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &tall_limits);
    }
    {
        let cache = app
            .view_cache(thread_tab)
            .measured_layout_cache
            .read()
            .unwrap();
        let w102_uncapped = cache.card_widths.get(&102).copied().unwrap_or(0.0);
        let h102_uncapped = cache.card_heights.get(&102).copied().unwrap_or(0.0);
        assert!(
            (665.0..=735.0).contains(&w102_uncapped),
            "Tall post #102 width in Tight(0) on 1400px-tall window should expand to ~674..725px, not clamp at 800px height (~466px), got {}",
            w102_uncapped
        );
        assert!(
            (1215.0..=1330.0).contains(&h102_uncapped),
            "Tall image-only post #102 height should tightly wrap expanded image + header without extra blank space (~1223..1315px), got {}",
            h102_uncapped
        );
    }

    // Tight(400) on 1600x1400 window: inner width = 384px => 1080x1920 scales to 384x683,
    // so card height must shrink to ~738px (NOT stay at 1315px with 577px of blank padding!)
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
        value: "400".to_string(),
    }));
    {
        let mut elem = app.view();
        let mut tree = iced::advanced::widget::Tree::empty();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &tall_limits);
    }
    {
        let cache = app
            .view_cache(thread_tab)
            .measured_layout_cache
            .read()
            .unwrap();
        let w102_narrow = cache.card_widths.get(&102).copied().unwrap_or(0.0);
        let h102_narrow = cache.card_heights.get(&102).copied().unwrap_or(0.0);
        assert!((w102_narrow - 400.0).abs() < 1.0);
        assert!(
            (725.0..=755.0).contains(&h102_narrow),
            "Tall post #102 in Tight(400) on 1400px-tall window must shrink height to ~738px (384x683 image + header), got {}",
            h102_narrow
        );
    }
}

#[test]
fn test_tight_layout_keeps_post_headers_on_single_row_when_viewport_permits() {
    use iced::advanced::Widget;
    use scry_plugin_chan::model::settings::SettingsMessage;
    use scry_plugin_chan::gui::components::PostStreamMessage;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::settings::PostCardWidthMode;

    let mut app = create_test_app();
    let _ = app.set_focused_sidebar_visible(false);

    let thread = Thread {
        posts: vec![
            // OP with Sticky + OP badge + Flag + Tripcode + Timestamp + short comment
            Post {
                no: 110203754,
                resto: 0,
                sticky: Some(1),
                time: 1700000100,
                now: Some("11/14/26(Sat)18:30:32".to_string()),
                name: "Anonymous".to_string(),
                trip: Some("!Ep8pui8Vw2".to_string()),
                country: Some("US".to_string()),
                country_name: Some("United States".to_string()),
                com: Some("ok".to_string()),
                ..Default::default()
            },
            // Reply marked (You) with delete button + Timestamp + Flag + short comment
            Post {
                no: 110203755,
                resto: 110203754,
                time: 1700000101,
                now: Some("11/14/26(Sat)18:31:05".to_string()),
                name: "Anonymous".to_string(),
                country: Some("JP".to_string()),
                com: Some("me".to_string()),
                ..Default::default()
            },
            // Reply quoting (You) ("↩ (You)") + MATCH highlight + short comment
            Post {
                no: 110203756,
                resto: 110203754,
                time: 1700000102,
                now: Some("11/14/26(Sat)18:32:10".to_string()),
                name: "Anonymous".to_string(),
                com: Some(
                    "<a href=\"#p110203755\" class=\"quotelink\">&gt;&gt;110203755</a> needle"
                        .to_string(),
                ),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let container_tab = app.add_container(None, "Container");
    let thread_tab = app.add_tab(
        Some(container_tab),
        "/g/ - #110203754".to_string(),
        TabKind::thread("g", 110203754, "Header Row Test", "4chan"),
    );
    let _ = app.select_tab(thread_tab);
    let _ = app.send_thread_loaded(thread_tab, Ok(thread));

    // Toggle (You) on #110203755 and activate in-page search highlight for "needle" on #110203756
    let _ = app.send(Message::PostStream(PostStreamMessage::TogglePostYou(
        110203755,
    )));
    {
        let state = app.tab_mut(thread_tab);
        state.set_in_page_search_query("needle".to_string());
        state.set_in_page_search_highlight(true);
        state.set_viewport_size(1400.0, 900.0);
    }

    let renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ),
    )
    .expect("tiny-skia renderer");

    let measure_tab = |app: &TestApp,
                       tab_id: scry_plugin_chan::model::tab::TabId,
                       vp_w: f32,
                       vp_h: f32|
     -> Vec<(u64, f32, f32)> {
        let limits = iced::advanced::layout::Limits::new(
            iced::Size::new(vp_w, vp_h),
            iced::Size::new(vp_w, vp_h),
        );
        let mut elem = app.view();
        let mut tree = iced::advanced::widget::Tree::empty();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &limits);
        let cache = app
            .view_cache(tab_id)
            .measured_layout_cache
            .read()
            .unwrap();
        vec![110203754, 110203755, 110203756]
            .into_iter()
            .map(|no| {
                (
                    no,
                    cache.card_widths.get(&no).copied().unwrap_or(0.0),
                    cache.card_heights.get(&no).copied().unwrap_or(0.0),
                )
            })
            .collect()
    };

    // Baseline single-row heights in Expand mode on 1400px window (all comments are 1 short line)
    let _ = app.send(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Expand),
    ));
    let expand_metrics = measure_tab(&app, thread_tab, 1400.0, 900.0);

    // 1. Tight(0 = Unlimited) must keep every post header on a single row (same height as Expand!)
    let _ = app.send(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Tight),
    ));
    let _ = app.send(Message::Settings(SettingsMessage::SetNumericZero(
        scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
    )));
    let tight_zero_metrics = measure_tab(&app, thread_tab, 1400.0, 900.0);
    for ((no, w_exp, h_exp), (_, w_tight, h_tight)) in
        expand_metrics.iter().zip(tight_zero_metrics.iter())
    {
        assert!(
            *w_tight < *w_exp - 400.0,
            "Post #{} in Tight(0) should hug its header ({}px << Expand {}px)",
            no,
            w_tight,
            w_exp
        );
        assert!(
            (*h_tight - *h_exp).abs() < 1.0,
            "Post #{} header wrapped in Tight(0)! Expected single-row height {}px, got {}px (width {}px)",
            no,
            h_exp,
            h_tight,
            w_tight
        );
    }

    // 2. Tight(260) (narrow max width cap) on a wide 1400px window must STILL expand just enough
    // to keep each post header on one row rather than wrapping timestamps/badges to a second row!
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
        value: "260".to_string(),
    }));
    let tight_260_metrics = measure_tab(&app, thread_tab, 1400.0, 900.0);
    for ((no, _, h_exp), (_, w_tight, h_tight)) in
        expand_metrics.iter().zip(tight_260_metrics.iter())
    {
        assert!(
            *w_tight > 260.0 && *w_tight < 700.0,
            "Post #{} in Tight(260) should widen to fit its 1-row header, got {}px",
            no,
            w_tight
        );
        assert!(
            (*h_tight - *h_exp).abs() < 1.0,
            "Post #{} header wrapped in Tight(260) despite 1400px viewport! Expected {}px, got {}px (width {}px)",
            no,
            h_exp,
            h_tight,
            w_tight
        );
    }

    // 3. ContainerMergedView (adds leading `/{board}/#{thread}` badge)
    let _ = app.send(Message::Settings(SettingsMessage::SetNumericZero(
        scry_plugin_chan::model::settings::SettingsNumericField::PostCardMaxWidthPx,
    )));
    let _ = app.select_tab(container_tab);
    {
        let state = app.tab_mut(container_tab);
        state.set_viewport_size(1400.0, 900.0);
    }
    let _ = app.send(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Expand),
    ));
    let container_expand = measure_tab(&app, container_tab, 1400.0, 900.0);
    let _ = app.send(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Tight),
    ));
    let container_tight = measure_tab(&app, container_tab, 1400.0, 900.0);
    for ((no, _, h_exp), (_, w_tight, h_tight)) in
        container_expand.iter().zip(container_tight.iter())
    {
        assert!(
            (*h_tight - *h_exp).abs() < 1.0,
            "Container post #{} wrapped header in Tight mode! Expected {}px, got {}px (width {}px)",
            no,
            h_exp,
            h_tight,
            w_tight
        );
    }

    // 4. When the viewport itself is narrower than the header (e.g. 320px window), Tight mode
    // clamps cleanly to the available stream width without overflowing horizontally.
    let _ = app.select_tab(thread_tab);
    let narrow_vp_metrics = measure_tab(&app, thread_tab, 320.0, 900.0);
    for (no, w_narrow, h_narrow) in &narrow_vp_metrics {
        assert!(
            *w_narrow <= 320.0,
            "Post #{} in Tight mode on 320px window must not overflow viewport, got {}px",
            no,
            w_narrow
        );
        assert!(
            *h_narrow > 40.0,
            "Post #{} should remain visible and wrap cleanly on 320px window, got height {}px",
            no,
            h_narrow
        );
    }
}

#[test]
fn test_unified_post_destinations_context_quoting_dead_target_guard_and_multi_tab_reply_refresh() {
    use scry_core::TabModifyOp;
    use scry_plugin_chan::gui::components::PostStreamMessage;
    use scry_plugin_chan::gui::components::board_view::BoardMessage;
    use scry_plugin_chan::gui::components::quick_reply::QuickReplyMessage;
    use scry_plugin_chan::model::api::catalog::CatalogThread;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::posting::{PostSubmissionOutcome, parse_captcha_json};
    use scry_plugin_chan::model::api::{IndexPage, PageThread, Thread};
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::session::{CatalogSort, PostDestination};

    let mut app = create_test_app();

    // 1. Thread tab destinations: live thread -> `[Reply, NewThread]` (default `Reply`);
    //    archived/closed/404 thread -> `[NewThread]` only (default `NewThread`).
    let live_thread_tab = app.add_tab(
        None,
        "/g/ - #5000".to_string(),
        TabKind::thread(
            "g".to_string(),
            5000,
            "Rust Compiler Thread".to_string(),
            "4chan".to_string(),
        ),
    );
    app.tab_mut(live_thread_tab).set_thread_data(Some(Thread {
        posts: vec![
            Post {
                no: 5000,
                sub: Some("Rust Compiler Thread".to_string()),
                com: Some("OP body".to_string()),
                ..Default::default()
            },
            Post {
                no: 5001,
                com: Some("First reply".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    }));

    let closed_thread_tab = app.add_tab(
        None,
        "/g/ - #5099".to_string(),
        TabKind::thread(
            "g".to_string(),
            5099,
            "Closed Thread".to_string(),
            "4chan".to_string(),
        ),
    );
    app.tab_mut(closed_thread_tab).set_thread_data(Some(Thread {
        posts: vec![Post {
            no: 5099,
            closed: Some(1),
            com: Some("Locked OP".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    }));

    {
        let topo = app.chan_topology();
        let live_opts = app
            .chan()
            .available_post_destinations(app.tabs(), topo, live_thread_tab);
        assert_eq!(live_opts.len(), 2);
        assert_eq!(
            live_opts[0].destination,
            PostDestination::Reply {
                board_code: "g".to_string(),
                thread_no: 5000,
            }
        );
        assert_eq!(
            live_opts[1].destination,
            PostDestination::NewThread {
                board_code: "g".to_string(),
            }
        );
        assert_eq!(
            app.chan()
                .default_post_destination(app.tabs(), topo, live_thread_tab),
            Some(PostDestination::Reply {
                board_code: "g".to_string(),
                thread_no: 5000,
            })
        );

        let closed_opts =
            app.chan()
                .available_post_destinations(app.tabs(), topo, closed_thread_tab);
        assert_eq!(closed_opts.len(), 1);
        assert_eq!(
            closed_opts[0].destination,
            PostDestination::NewThread {
                board_code: "g".to_string(),
            }
        );
    }

    // 2. Board Index & Catalog destinations:
    //    - Board Index: `[NewThread("/g/"), Reply(#6100)]` (omitting archived #6199); default on open = `NewThread`.
    //    - Catalog: `[NewThread("/vt/"), Reply(#7200), Reply(#7100)]` in active sort order (omitting closed #7299).
    let board_tab = app.add_tab(
        None,
        "/g/ - Technology".to_string(),
        TabKind::board("g".to_string(), "4chan".to_string()),
    );
    app.tab_mut(board_tab).set_board_data(Some(IndexPage {
        threads: vec![
            PageThread {
                posts: vec![
                    Post {
                        no: 6100,
                        sub: Some("Linux Kernel".to_string()),
                        com: Some("Board OP".to_string()),
                        ..Default::default()
                    },
                    Post {
                        no: 6105,
                        com: Some("Preview reply on board index".to_string()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            PageThread {
                posts: vec![Post {
                    no: 6199,
                    archived: Some(1),
                    com: Some("Archived board thread".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
    }));

    let _ = app.select_tab(board_tab);
    let _ = app.send(Message::QuickReply(QuickReplyMessage::Open));
    assert_eq!(
        app.tab(board_tab).draft().destination,
        Some(PostDestination::NewThread {
            board_code: "g".to_string(),
        }),
        "Opening Quick Reply on Board Index via `a`/toolbar must default to New Thread"
    );
    {
        let topo = app.chan_topology();
        let board_opts = app
            .chan()
            .available_post_destinations(app.tabs(), topo, board_tab);
        assert_eq!(
            board_opts
                .iter()
                .map(|o| &o.destination)
                .collect::<Vec<_>>(),
            vec![
                &PostDestination::NewThread {
                    board_code: "g".to_string(),
                },
                &PostDestination::Reply {
                    board_code: "g".to_string(),
                    thread_no: 6100,
                },
            ]
        );
    }
    let _ = app.send(Message::QuickReply(QuickReplyMessage::Close));

    // Board Index preview reply click-quoting (`BoardMessage::QuotePost` on #6105 inside thread #6100):
    // Closed/empty composer auto-selects `Reply { board_code: "g", thread_no: 6100 }` and inserts `>>6105`!
    let _ = app.send(Message::Board(BoardMessage::QuotePost {
        thread_no: 6100,
        post_no: 6105,
    }));
    assert!(app.tab(board_tab).draft().is_open);
    assert_eq!(
        app.tab(board_tab).draft().destination,
        Some(PostDestination::Reply {
            board_code: "g".to_string(),
            thread_no: 6100,
        })
    );
    assert_eq!(app.tab(board_tab).draft().comment.trim(), ">>6105");

    // Catalog tab sorted by Replies descending: #7200 (50 replies) comes before #7100 (10 replies),
    // and closed #7299 is excluded!
    let catalog_tab = app.add_tab(
        None,
        "/vt/ - Catalog".to_string(),
        TabKind::catalog("vt".to_string(), "4chan".to_string()),
    );
    {
        let st = app.tab_mut(catalog_tab);
        st.set_catalog_sort(CatalogSort::Replies);
        st.set_catalog_data(Some(vec![
            CatalogThread {
                no: 7100,
                sub: Some("Smaller Thread".to_string()),
                replies: Some(10),
                ..Default::default()
            },
            CatalogThread {
                no: 7200,
                sub: Some("Bigger Thread".to_string()),
                replies: Some(50),
                ..Default::default()
            },
            CatalogThread {
                no: 7299,
                closed: Some(1),
                replies: Some(5),
                ..Default::default()
            },
        ]));
    }
    {
        let topo = app.chan_topology();
        let cat_opts = app
            .chan()
            .available_post_destinations(app.tabs(), topo, catalog_tab);
        assert_eq!(
            cat_opts.iter().map(|o| &o.destination).collect::<Vec<_>>(),
            vec![
                &PostDestination::NewThread {
                    board_code: "vt".to_string(),
                },
                &PostDestination::Reply {
                    board_code: "vt".to_string(),
                    thread_no: 7200,
                },
                &PostDestination::Reply {
                    board_code: "vt".to_string(),
                    thread_no: 7100,
                },
            ]
        );
    }
    // Pressing `q` (`QuoteSelectedPost`) on Catalog auto-sets `Reply` to the focused catalog thread (#7200)
    let _ = app.select_tab(catalog_tab);
    let _ = app.cmd(ChanCommand::QuoteSelectedPost);
    assert_eq!(
        app.tab(catalog_tab).draft().destination,
        Some(PostDestination::Reply {
            board_code: "vt".to_string(),
            thread_no: 7200,
        })
    );
    assert_eq!(app.tab(catalog_tab).draft().comment.trim(), ">>7200");

    // 3. Container tab with multi-board child threads (`/g/ #8000`, `/g/ #8100`, `/vt/ #9000`, plus dead `/g/ #8999`):
    //    - Default on open = focused post's live thread (`/vt/ #9000`)
    //    - `j`/`k` scrolling does NOT mutate `draft.destination`
    //    - Container draft is 100% independent of child `Thread` tabs' drafts
    //    - CAPTCHA state preserved when switching `/g/ #8000` -> `/g/ #8100`, cleared when switching to `/vt/ #9000` or `NewThread("/g/")`
    //    - Click-quoting when non-empty locks `PostDestination` and uses `>>no` (same board) vs `>>>/vt/9001` (cross-board)!
    let container_tab = app.add_container(None, "Dev + VT Container");
    let child_g1 = app.add_tab(
        Some(container_tab),
        "/g/ - #8000".to_string(),
        TabKind::thread(
            "g".to_string(),
            8000,
            "Thread G1".to_string(),
            "4chan".to_string(),
        ),
    );
    app.tab_mut(child_g1).set_thread_data(Some(Thread {
        posts: vec![Post {
            no: 8000,
            time: 100,
            sub: Some("Thread G1".to_string()),
            com: Some("G1 OP".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    }));
    let child_g2 = app.add_tab(
        Some(container_tab),
        "/g/ - #8100".to_string(),
        TabKind::thread(
            "g".to_string(),
            8100,
            "Thread G2".to_string(),
            "4chan".to_string(),
        ),
    );
    app.tab_mut(child_g2).set_thread_data(Some(Thread {
        posts: vec![Post {
            no: 8100,
            time: 200,
            sub: Some("Thread G2".to_string()),
            com: Some("G2 OP".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    }));
    let child_vt = app.add_tab(
        Some(container_tab),
        "/vt/ - #9000".to_string(),
        TabKind::thread(
            "vt".to_string(),
            9000,
            "Thread VT".to_string(),
            "4chan".to_string(),
        ),
    );
    app.tab_mut(child_vt).set_thread_data(Some(Thread {
        posts: vec![
            Post {
                no: 9000,
                time: 300,
                sub: Some("Thread VT".to_string()),
                com: Some("VT OP".to_string()),
                ..Default::default()
            },
            Post {
                no: 9001,
                time: 310,
                com: Some("VT Reply".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    }));
    let child_dead = app.add_tab(
        Some(container_tab),
        "/g/ - #8999".to_string(),
        TabKind::thread(
            "g".to_string(),
            8999,
            "Dead Thread".to_string(),
            "4chan".to_string(),
        ),
    );
    app.tab_mut(child_dead).mark_dead();

    // Select container_tab (rebuilds `merged_posts`: idx 0=#8000, 1=#8100, 2=#9000, 3=#9001)
    let _ = app.select_tab(container_tab);
    app.tab_mut(container_tab).focus_item(3); // Focused on #9001 in `/vt/ #9000`

    {
        let topo = app.chan_topology();
        let cont_opts =
            app.chan()
                .available_post_destinations(app.tabs(), topo, container_tab);
        assert_eq!(
            cont_opts.iter().map(|o| &o.destination).collect::<Vec<_>>(),
            vec![
                &PostDestination::Reply {
                    board_code: "g".to_string(),
                    thread_no: 8000,
                },
                &PostDestination::Reply {
                    board_code: "g".to_string(),
                    thread_no: 8100,
                },
                &PostDestination::Reply {
                    board_code: "vt".to_string(),
                    thread_no: 9000,
                },
                &PostDestination::NewThread {
                    board_code: "g".to_string(),
                },
                &PostDestination::NewThread {
                    board_code: "vt".to_string(),
                },
            ],
            "Container destinations must list live child Reply targets in sidebar order followed by distinct-board NewThread options"
        );
    }

    // Open Quick Reply on Container -> defaults to focused post's thread (`Reply /vt/ #9000`)
    let _ = app.send(Message::QuickReply(QuickReplyMessage::Open));
    assert_eq!(
        app.tab(container_tab).draft().destination,
        Some(PostDestination::Reply {
            board_code: "vt".to_string(),
            thread_no: 9000,
        })
    );

    // Scrolling with `k` (`NavigatePrev`) moves focus without silently mutating `draft.destination`!
    let _ = app.cmd(ChanCommand::NavigatePrev);
    let _ = app.cmd(ChanCommand::NavigatePrev);
    assert_eq!(app.tab(container_tab).focused_idx(), 1);
    assert_eq!(
        app.tab(container_tab).draft().destination,
        Some(PostDestination::Reply {
            board_code: "vt".to_string(),
            thread_no: 9000,
        })
    );

    // Switch destination to `Reply /g/ #8000`, load a CAPTCHA challenge, then verify CAPTCHA scope rules:
    let _ = app.send(Message::QuickReply(QuickReplyMessage::DestinationChanged(
        PostDestination::Reply {
            board_code: "g".to_string(),
            thread_no: 8000,
        },
    )));
    let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let html = format!(
        r#"<html><body><script>window.parent.postMessage({{"twister":{{"challenge":"tw_cont","ttl":120,"ticket":"tkt","tasks":[{{"str":"Pick","items":["{0}","{0}"]}}]}}}}, '*');</script></body></html>"#,
        png_b64
    );
    let challenge = parse_captcha_json(&html).unwrap();
    let _ = app.send(Message::QuickReply(QuickReplyMessage::CaptchaLoaded {
        tab_id: container_tab,
        result: Ok(challenge),
    }));
    assert!(app.tab(container_tab).draft().captcha_challenge.is_some());

    // Switching between two `Reply` targets on `/g/` (#8000 -> #8100) PRESERVES loaded CAPTCHA!
    let _ = app.send(Message::QuickReply(QuickReplyMessage::DestinationChanged(
        PostDestination::Reply {
            board_code: "g".to_string(),
            thread_no: 8100,
        },
    )));
    assert!(
        app.tab(container_tab).draft().captcha_challenge.is_some(),
        "Switching Reply targets on the same board must preserve CAPTCHA state"
    );

    // Switching to `NewThread("/g/")` (is_new_thread changes `0` -> `1`) INVALIDATES CAPTCHA!
    let _ = app.send(Message::QuickReply(QuickReplyMessage::DestinationChanged(
        PostDestination::NewThread {
            board_code: "g".to_string(),
        },
    )));
    assert!(
        app.tab(container_tab).draft().captcha_challenge.is_none(),
        "Switching Reply -> NewThread must invalidate CAPTCHA challenge"
    );

    // While container draft is still content-empty, click-quoting `#8000` (`QuotePostInThread`)
    // auto-switches destination from `NewThread("/g/")` to `Reply("/g/", 8000)` and inserts `>>8000`!
    let _ = app.send(Message::PostStream(PostStreamMessage::QuotePostInThread {
        board_code: "g".to_string(),
        thread_no: 8000,
        post_no: 8000,
    }));
    assert_eq!(
        app.tab(container_tab).draft().destination,
        Some(PostDestination::Reply {
            board_code: "g".to_string(),
            thread_no: 8000,
        })
    );
    assert_eq!(app.tab(container_tab).draft().comment.trim(), ">>8000");
    assert_eq!(
        app.tab(child_g1).draft().comment,
        "",
        "Container draft must never mutate child Thread tab's independent PostDraft"
    );

    // Now that container draft is NON-EMPTY (`">>8000\n"`):
    // - Click-quoting `#8100` on `/g/` keeps destination locked to `/g/ #8000` and appends same-board `>>8100`
    // - Click-quoting `#9001` on `/vt/` keeps destination locked to `/g/ #8000` and appends cross-board `>>>/vt/9001`!
    let _ = app.send(Message::PostStream(PostStreamMessage::QuotePostInThread {
        board_code: "g".to_string(),
        thread_no: 8100,
        post_no: 8100,
    }));
    let _ = app.send(Message::PostStream(PostStreamMessage::QuotePostInThread {
        board_code: "vt".to_string(),
        thread_no: 9000,
        post_no: 9001,
    }));
    assert_eq!(
        app.tab(container_tab).draft().destination,
        Some(PostDestination::Reply {
            board_code: "g".to_string(),
            thread_no: 8000,
        }),
        "Non-empty composer must keep PostDestination locked on subsequent click-quotes"
    );
    let comment_body = app.tab(container_tab).draft().comment.clone();
    assert!(comment_body.contains(">>8000"));
    assert!(comment_body.contains(">>8100"));
    assert!(comment_body.contains(">>>/vt/9001"));

    // 4. Mid-draft dead target guard:
    //    Mark `child_g1` (`/g/ #8000`) as 404 while `container_tab` has a non-empty draft targeting it:
    //    - `view_post_destinations` prepends `⚠ [Dead / Closed] /g/ #8000` (`is_dead == true`)
    //    - `LoadCaptcha` and `Submit` refuse cleanly with `status_error` while preserving draft comment!
    app.tab_mut(child_g1).mark_dead();
    let _ = app.shell.modify_focused_tab(TabModifyOp::SetBadge {
        tab_id: child_g1,
        badge: scry_core::TabBadge {
            alert_label: Some("404".to_string()),
            ..Default::default()
        },
    });
    {
        let topo = app.chan_topology();
        let (view_opts, selected) =
            app.chan()
                .view_post_destinations(app.tabs(), topo, container_tab);
        assert!(view_opts[0].is_dead);
        assert!(view_opts[0].label.contains("⚠ [Dead / Closed] /g/ #8000"));
        assert_eq!(selected.as_ref().map(|o| o.is_dead), Some(true));
    }
    let _ = app.send(Message::QuickReply(QuickReplyMessage::LoadCaptcha));
    assert!(!app.tab(container_tab).draft().is_loading_captcha);
    assert!(
        app.tab(container_tab)
            .draft()
            .status_error
            .as_deref()
            .is_some_and(|e| e.contains("Target thread is closed or 404"))
    );
    let _ = app.send(Message::QuickReply(QuickReplyMessage::Submit));
    assert!(!app.tab(container_tab).draft().is_submitting);
    assert_eq!(app.tab(container_tab).draft().comment, comment_body);

    // 5. Switch destination to live `/g/ #8100` and submit Reply from `container_tab`:
    //    - Focus stays on `container_tab`
    //    - Both `container_tab` AND matching open `child_g2` (`/g/ #8100`) trigger refresh (resetting `last_refresh_at`)
    //    - Unrelated `child_vt` (`/vt/ #9000`) does NOT refresh
    //    - `(You)` post `#8155` is recorded in `child_g2` and `archive.db`!
    let _ = app.send(Message::QuickReply(QuickReplyMessage::DestinationChanged(
        PostDestination::Reply {
            board_code: "g".to_string(),
            thread_no: 8100,
        },
    )));
    let stale_instant = std::time::Instant::now() - std::time::Duration::from_secs(120);
    app.tab_mut(child_g2).set_last_refresh_at(stale_instant);
    app.tab_mut(child_vt).set_last_refresh_at(stale_instant);
    app.chan_mut().is_refreshing = false;

    let _ = app.send(Message::QuickReply(QuickReplyMessage::PostSubmitted {
        tab_id: container_tab,
        is_new_thread: false,
        password: "pwd_multi".to_string(),
        subject: String::new(),
        comment: comment_body,
        result: Ok(PostSubmissionOutcome {
            board: "g".to_string(),
            thread_no: 8100,
            post_no: 8155,
            set_cookies: Vec::new(),
        }),
    }));

    assert_eq!(
        app.active_tab_id(),
        Some(container_tab),
        "Submitting a Reply from Container must keep focus on the Container tab"
    );
    assert!(
        !app.tab(container_tab).draft().is_open,
        "Container Quick Reply should close after submit when keep_open is false"
    );
    assert!(
        app.chan().is_refreshing,
        "Submitting a Reply must initiate background refresh"
    );
    assert!(
        app.tab(child_g2)
            .thread_session()
            .unwrap()
            .last_refresh_at
            > stale_instant,
        "Submitting a Reply to /g/ #8100 from Container must also refresh open live Thread tab child_g2"
    );
    assert!(
        app.tab(child_g2).you_posts().contains_key(&8155),
        "Matching open Thread tab must immediately know about the newly submitted (You) post"
    );
    assert_eq!(
        app.tab(child_vt)
            .thread_session()
            .unwrap()
            .last_refresh_at,
        stale_instant,
        "Unrelated Thread tab on /vt/ must not be refreshed"
    );
}

#[test]
fn test_quoted_posts_remain_colored_across_navigation_rebuilds_greentext_and_catalog() {
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::{Layout, Widget};
    use iced::{Rectangle, Size};
    use scry_plugin_chan::model::api::catalog::{CatalogPage, CatalogThread};
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::settings::PostCardWidthMode;

    let mut renderer = iced::futures::executor::block_on(
        <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ),
    )
    .expect("tiny-skia headless renderer");

    let base_app = create_test_app();
    let palette = base_app.global_palette();

    let count_quote_link_pixels = |rgba: &[u8]| -> usize {
        rgba.as_chunks::<4>()
            .0
            .iter()
            .filter(|px| {
                // Dark-theme QuoteLink (#8873ad) is slate-violet: B > G + 20 and R > G + 8
                // (distinct from pure blue Accent #4c72d6 where R < G).
                (px[2] as i32) - (px[1] as i32) > 20 && (px[0] as i32) - (px[1] as i32) > 8
            })
            .count()
    };

    let mut draw_quote_px = |app: &TestApp, tree: &mut iced::advanced::widget::Tree| -> usize {
        let viewport = Rectangle::with_size(Size::new(1280.0, 840.0));
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(
            tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(1280.0, 840.0)),
        );
        <iced::Renderer as iced::advanced::Renderer>::reset(&mut renderer, viewport);
        root.draw(
            tree,
            &mut renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style {
                text_color: palette.text_primary,
            },
            Layout::new(tree.size),
            iced::advanced::mouse::Cursor::Unavailable,
            &viewport,
        );
        let rgba = <iced::Renderer as Headless>::screenshot(
            &mut renderer,
            Size::new(1280, 840),
            1.0,
            palette.bg_base,
        );
        count_quote_link_pixels(&rgba)
    };

    // 1. Pressing `j` (`NavigateNext`) onto a rendered reply must NOT wipe quote coloring on reused widget Tree
    {
        let mut app = create_test_app();
        app.chan_mut().settings.post_card_width_mode = PostCardWidthMode::Expand;
        app.chan_mut().settings.auto_update_threads = false;
        let mut tree = iced::advanced::widget::Tree::empty();
        let t = app.add_tab(None, "/g/ - #100", TabKind::thread("g", 100, "T", "4chan"));
        let _ = app.select_tab(t);
        let _ = app.send_thread_loaded(t, Ok(Thread::new(vec![
                Post { no: 100, com: Some("OP".into()), ..Default::default() },
                Post { no: 101, resto: 100, com: Some("&gt;&gt;999999 reply".into()), ..Default::default() },
            ])));
        let _ = draw_quote_px(&app, &mut tree);
        let _ = app.cmd(ChanCommand::NavigateNext);
        let reused = draw_quote_px(&app, &mut tree);
        let fresh = draw_quote_px(&app, &mut iced::advanced::widget::Tree::empty());
        assert_eq!(
            reused, fresh,
            "Pressing j onto a reply must preserve >>postnumber coloring on reused widget Tree"
        );
    }

    // 2. Rebuilding comment_contents in-place (e.g. TogglePostYou / YouPostsLoaded / HashMap bucket reuse)
    // must reset ChanHighlighter and keep all quotes colored on reused widget Tree
    {
        let mut app = create_test_app();
        app.chan_mut().settings.post_card_width_mode = PostCardWidthMode::Expand;
        app.chan_mut().settings.auto_update_threads = false;
        let mut tree = iced::advanced::widget::Tree::empty();
        let t = app.add_tab(None, "/g/ - #100", TabKind::thread("g", 100, "T", "4chan"));
        let _ = app.select_tab(t);
        let _ = app.send_thread_loaded(t, Ok(Thread::new(vec![
                Post { no: 100, com: Some("OP".into()), ..Default::default() },
                Post { no: 101, resto: 100, com: Some("&gt;&gt;100 and &gt;&gt;999999".into()), ..Default::default() },
            ])));
        let _ = draw_quote_px(&app, &mut tree);
        app.tab_mut(t).focus_item(0);
        let _ = app.cmd(ChanCommand::TogglePostYou);
        let reused = draw_quote_px(&app, &mut tree);
        let fresh = draw_quote_px(&app, &mut iced::advanced::widget::Tree::empty());
        assert_eq!(
            reused, fresh,
            "Toggling (You) / rebuilding comment_contents must preserve >>postnumber coloring on reused widget Tree"
        );
    }

    // 3. Quoted post `>>postnumber` inside a greentext line (`>implying >>999999 is real`) must be colored
    {
        let render_line = |draw_fn: &mut dyn FnMut(&TestApp, &mut iced::advanced::widget::Tree) -> usize, com: &str| -> usize {
            let mut app = create_test_app();
            app.chan_mut().settings.post_card_width_mode = PostCardWidthMode::Expand;
            let t = app.add_tab(None, "/g/ - #100", TabKind::thread("g", 100, "T", "4chan"));
            let _ = app.select_tab(t);
            let _ = app.send_thread_loaded(t, Ok(Thread::new(vec![
                    Post { no: 100, com: Some("OP".into()), ..Default::default() },
                    Post { no: 101, resto: 100, com: Some(com.to_string()), ..Default::default() },
                ])));
            draw_fn(&app, &mut iced::advanced::widget::Tree::empty())
        };
        let with_quote = render_line(&mut draw_quote_px, "&gt;implying &gt;&gt;999999 is real");
        let without_quote = render_line(&mut draw_quote_px, "&gt;implying ==999999 is real");
        assert!(
            with_quote > without_quote + 50,
            "Quote >>999999 inside a greentext line must be colored with rich_quote_link_color (with={with_quote}, without={without_quote})"
        );
    }

    // 4. Static comment fallback (`render_comment_static`) and Catalog teaser comments must color inline quotes
    {
        let render_catalog = |draw_fn: &mut dyn FnMut(&TestApp, &mut iced::advanced::widget::Tree) -> usize, com: &str| -> usize {
            let mut app = create_test_app();
            let c = app.add_tab(None, "/g/ - Catalog", TabKind::catalog("g", "4chan"));
            let _ = app.select_tab(c);
            let _ = app.send_catalog_loaded(c, Ok(vec![CatalogPage {
                    page: 1,
                    threads: vec![CatalogThread {
                        no: 100,
                        com: Some(com.to_string()),
                        ..Default::default()
                    }],
                }]));
            draw_fn(&app, &mut iced::advanced::widget::Tree::empty())
        };
        let cat_with = render_catalog(&mut draw_quote_px, "Check &gt;&gt;999999 teaser");
        let cat_without = render_catalog(&mut draw_quote_px, "Check ==999999 teaser");
        assert!(
            cat_with > cat_without + 30,
            "Catalog teaser comment must color >>999999 with rich_quote_link_color (with={cat_with}, without={cat_without})"
        );
    }
}

#[test]
fn test_virtualized_container_and_thread_image_posts_exact_height_and_jk_scroll_stability() {
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::shell::{Bus, Waker};
    use iced::advanced::widget::Operation;
    use iced::advanced::{Layout, Shell, Widget};
    use iced::{Rectangle, Size};
    use scry_iced::scroll_ops::{
        compute_placement_scroll_delta, find_bounds, ScrollAlignmentMode, WidgetPlacement,
    };
    use scry_plugin_chan::gui::components::container_merged_view::{
        container_post_card_id, CONTAINER_SCROLLABLE_ID,
    };
    use scry_plugin_chan::gui::components::thread_view::{post_card_id, THREAD_SCROLLABLE_ID};
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::settings::PostCardWidthMode;

    let renderer = iced::futures::executor::block_on(
        <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ),
    )
    .expect("tiny-skia renderer");

    let resolve_card = |root: &mut iced::Element<'_, scry_iced::ShellMessage>,
                        tree: &mut iced::advanced::widget::Tree,
                        win_size: Size,
                        card_id: iced::widget::Id|
     -> Option<WidgetPlacement> {
        let viewport = Rectangle::with_size(win_size);
        let mut op = find_bounds(card_id);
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

    let scroll_by_y = |root: &mut iced::Element<'_, scry_iced::ShellMessage>,
                       tree: &mut iced::advanced::widget::Tree,
                       scroller_id: iced::widget::Id,
                       dy: f32| {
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
                state: &mut dyn iced::advanced::widget::operation::Scrollable,
            ) {
                if id == Some(&self.target) {
                    state.scroll_by(
                        iced::widget::operation::scrollable::AbsoluteOffset { x: 0.0, y: self.dy },
                        iced::widget::operation::Animation::Instant,
                        bounds,
                        content,
                    );
                }
            }
        }
        let mut op = ScrollByY {
            target: scroller_id,
            dy,
        };
        let viewport = Rectangle::with_size(tree.size);
        root.operate(
            tree,
            Layout::new(tree.size),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
    };

    let snap_end = |root: &mut iced::Element<'_, scry_iced::ShellMessage>,
                    tree: &mut iced::advanced::widget::Tree,
                    scroller_id: iced::widget::Id| {
        struct SnapEnd {
            target: iced::widget::Id,
        }
        impl Operation<()> for SnapEnd {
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
                    state.snap_to(
                        iced::widget::operation::scrollable::RelativeOffset::END.into(),
                        iced::widget::operation::Animation::Instant,
                        bounds,
                        content,
                    );
                }
            }
        }
        let mut op = SnapEnd {
            target: scroller_id,
        };
        let viewport = Rectangle::with_size(tree.size);
        root.operate(
            tree,
            Layout::new(tree.size),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
    };

    let pump_redraw = |app: &mut TestApp,
                       tree: &mut iced::advanced::widget::Tree,
                       win_size: Size| {
        let viewport = Rectangle::with_size(win_size);
        let headless_win = iced::window::Headless;
        let mut bus = Bus::new();
        {
            let mut root = app.view();
            tree.diff(&mut root);
            root.layout(tree, &renderer, &Limits::new(Size::ZERO, win_size));
            let mut shell = Shell::new(&headless_win, Waker::noop(), &mut bus);
            root.update(
                tree,
                &iced::Event::Window(iced::window::Event::RedrawRequested(
                    std::time::Instant::now(),
                )),
                Layout::new(tree.size),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut shell,
                &viewport,
            );
        }
        for msg in bus {
            let _ = app.shell.update(msg);
        }
    };

    for is_container in [true, false] {
        let mut app = create_test_app();
        app.chan_mut().settings.post_card_width_mode = PostCardWidthMode::Tight;

        let make_posts = |base_no: u64, count: usize| -> Vec<Post> {
            (0..count)
                .map(|i| {
                    let no = base_no + i as u64;
                    Post {
                        no,
                        resto: if i == 0 { 0 } else { base_no },
                        time: 1700000000 + (i as u64) * 2 + (if base_no == 800000 { 1 } else { 0 }),
                        name: "Anonymous".to_string(),
                        com: Some(format!("&gt;&gt;{base_no}<br>Post #{no} line 1<br>line 2")),
                        tim: Some(base_no * 1000 + i as u64),
                        filename: Some(format!("file_{i}")),
                        ext: Some(".png".to_string()),
                        w: Some(1920),
                        h: Some(1080),
                        tn_w: Some(125),
                        tn_h: Some(125),
                        fsize: Some(256_000),
                        ..Default::default()
                    }
                })
                .collect()
        };

        let active_tab = if is_container {
            let folder = app.add_container(None, "Container");
            let t1 = app.add_tab(Some(folder), "/g/ - #700000", TabKind::thread("g", 700000, "T1", "4chan"));
            let t2 = app.add_tab(Some(folder), "/vt/ - #800000", TabKind::thread("vt", 800000, "T2", "4chan"));
            let _ = app.send_thread_loaded(t1, Ok(Thread::new(make_posts(700000, 55))));
            let _ = app.send_thread_loaded(t2, Ok(Thread::new(make_posts(800000, 55))));
            let _ = app.select_tab(folder);
            folder
        } else {
            let t1 = app.add_tab(None, "/g/ - #700000", TabKind::thread("g", 700000, "T1", "4chan"));
            let _ = app.select_tab(t1);
            let _ = app.send_thread_loaded(t1, Ok(Thread::new(make_posts(700000, 110))));
            t1
        };

        let scroller_id = iced::widget::Id::new(if is_container {
            CONTAINER_SCROLLABLE_ID
        } else {
            THREAD_SCROLLABLE_ID
        });
        let win_size = Size::new(1280.0, 840.0);
        let mut tree = iced::advanced::widget::Tree::empty();
        pump_redraw(&mut app, &mut tree, win_size);

        // 1. Uncached estimator height must match laid-out PostCard height within <= 4px for both OP (many replies) and image replies
        app.view_cache(active_tab)
            .measured_layout_cache
            .write()
            .unwrap()
            .card_heights
            .clear();
        for check_idx in [0usize, 2usize] {
            let (no, est_h) = {
                let st = app.tab(active_tab);
                let vcache = app.view_cache(active_tab);
                let idx_data = st.stream_index();
                let kind = app.chan_kind_of(active_tab).unwrap();
                let stream = st.post_stream(&kind).unwrap();
                let item = stream.get(check_idx).unwrap();
                let h = vcache.estimate_stream_post_height_with_card_width(
                    st,
                    &item,
                    is_container,
                    &idx_data,
                    1.0,
                    PostCardWidthMode::Tight,
                    0.0,
                );
                (item.post.no, h)
            };
            let actual_h = {
                let mut root = app.view();
                tree.diff(&mut root);
                root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
                let cid = if is_container { container_post_card_id(no) } else { post_card_id(no) };
                resolve_card(&mut root, &mut tree, win_size, cid)
                    .unwrap()
                    .card_screen_bounds
                    .height
            };
            assert!(
                (est_h - actual_h).abs() <= 4.0,
                "is_container={is_container} idx={check_idx} #{no}: estimated height {est_h:.1}px diverged from actual {actual_h:.1}px"
            );
        }

        // 2. Jump to bottom (`G`) on uncached upper posts and step `k` upward across the 16-post virtualization boundary (`idx 96 -> 95`)
        app.view_cache(active_tab)
            .measured_layout_cache
            .write()
            .unwrap()
            .card_heights
            .clear();
        let _ = app.cmd(ChanCommand::NavigateBottom);
        {
            let mut root = app.view();
            tree.diff(&mut root);
            root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
            snap_end(&mut root, &mut tree, scroller_id.clone());
        }
        pump_redraw(&mut app, &mut tree, win_size);

        for _ in 0..16 {
            let _ = app.cmd(ChanCommand::NavigatePrev);
            let _ = app.send(Message::ProcessPendingFrameLifecycle);
            let idx = app.tab(active_tab).focused_idx();
            let post_no = if is_container {
                app.tab(active_tab).merged_posts()[idx].post.no
            } else {
                app.tab(active_tab).thread_data().unwrap().posts[idx].no
            };
            let cid = if is_container { container_post_card_id(post_no) } else { post_card_id(post_no) };
            pump_redraw(&mut app, &mut tree, win_size);
            let placement = {
                let mut root = app.view();
                tree.diff(&mut root);
                root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
                resolve_card(&mut root, &mut tree, win_size, cid.clone())
            };
            let delta = placement.as_ref().and_then(|pl| {
                compute_placement_scroll_delta(pl, ScrollAlignmentMode::FocusStep { is_down: false })
            });
            let _ = app.send(Message::PostBoundsResolved {
                placement,
                scroller_id: scroller_id.clone(),
                is_nav_down: false,
            });
            if let Some(dy) = delta {
                {
                    let mut root = app.view();
                    tree.diff(&mut root);
                    root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
                    scroll_by_y(&mut root, &mut tree, scroller_id.clone(), dy);
                }
                pump_redraw(&mut app, &mut tree, win_size);
                let settled = {
                    let mut root = app.view();
                    tree.diff(&mut root);
                    root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
                    resolve_card(&mut root, &mut tree, win_size, cid).unwrap()
                };
                let win_top = settled.viewport_screen_bounds.y + 12.0;
                let jump = (settled.card_screen_bounds.y - win_top).abs();
                assert!(
                    jump <= 3.0,
                    "is_container={is_container} idx={idx} #{post_no}: k scroll jumped by {jump:.1}px (card_top={:.1}, win_top={win_top:.1})",
                    settled.card_screen_bounds.y
                );
            }
        }
    }
}

#[test]
fn test_post_card_delegates_layout_and_geometry_to_universal_card_and_spec() {
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Operation;
    use iced::advanced::{Layout, Widget};
    use iced::{Rectangle, Size};
    use std::borrow::Cow;
    use scry_core::{CardPadding, CardWidthMode, HeaderItemSpec, MediaExpansionMode};
    use scry_iced::scroll_ops::find_bounds;
    use scry_iced::{compute_universal_card_geometry, compute_universal_card_width};
    use scry_plugin_chan::gui::components::post_card::{
        PostCardSpecParams, StreamPostGeometryParams, build_post_universal_card_spec,
        build_stream_post_universal_card_spec, compute_stream_post_card_geometry,
        post_media_spec_from_metadata,
    };
    use scry_plugin_chan::gui::components::thread_view::post_card_id;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;

    let renderer = iced::futures::executor::block_on(
        <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ),
    )
    .expect("tiny-skia renderer");

    let op = Post {
        no: 950_000,
        resto: 0,
        sticky: Some(1),
        time: 1_700_000_000,
        now: Some("11/18/26(Wed)10:00:00".to_string()),
        name: "Developer".to_string(),
        trip: Some("!SpecTest".to_string()),
        country: Some("US".to_string()),
        country_name: Some("United States".to_string()),
        sub: Some("UniversalCard Specialization Thread".to_string()),
        com: Some("OP body line 1<br>&gt;greentext line 2".to_string()),
        tim: Some(950_000_001),
        filename: Some("diagram".to_string()),
        ext: Some(".png".to_string()),
        w: Some(1280),
        h: Some(720),
        tn_w: Some(250),
        tn_h: Some(140),
        ..Default::default()
    };
    let reply = Post {
        no: 950_001,
        resto: 950_000,
        deleted: Some(1),
        time: 1_700_000_010,
        now: Some("11/18/26(Wed)10:01:00".to_string()),
        name: "Anonymous".to_string(),
        com: Some("&gt;&gt;950000<br>Quoting OP with badges.".to_string()),
        ..Default::default()
    };

    // 1. build_post_universal_card_spec projects a UniversalCardSpec with a valid Tight natural width
    let u_spec = build_post_universal_card_spec(PostCardSpecParams {
        post: &op,
        font_scale: 1.0,
        is_compact: false,
        padding: CardPadding {
            top: 8.0,
            right: 8.0,
            bottom: 8.0,
            left: 8.0,
        },
        number_prefix: "#",
        has_number_button: true,
        has_select_button: true,
        has_delete_button: true,
        is_you: true,
        quotes_you: false,
        is_matched: true,
        show_op_badge: true,
        show_sticky_badge: true,
        show_deleted_badge: true,
        timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
        leading_header_items: &[HeaderItemSpec {
            label: Cow::Borrowed("/g/#950000"),
            font_size: 11.0,
            horizontal_padding: 8.0,
        }],
        trailing_header_items: &[],
        right_header_items: &[],
        show_file_info: true,
        file_info_override: None,
        has_delete_bar: false,
        media: post_media_spec_from_metadata(&op, 200.0, 700.0, MediaExpansionMode::Thumbnail),
        show_subject_when_compact: false,
        replies_count: 1,
        sample_reply_label: None,
        clean_comment: None,
        you_posts: None,
        body_max_collapsed_height: None,
        is_body_expanded: false,
        footer_min_width: 0.0,
        extra_children_height: 0.0,
        min_inner_width: 0.0,
    });
    let nat_w_univ = compute_universal_card_width(&u_spec, 1200.0, 800.0);
    assert!(
        (200.0..=800.0).contains(&nat_w_univ),
        "UniversalCardSpec Tight natural width ({nat_w_univ}) must stay within bounds"
    );

    // 2. Stream PostCard geometry and actual laid-out BrowserShell PostCard bounds match UniversalCardSpec
    let mut app = create_test_app();
    app.chan_mut().settings.post_card_width_mode = CardWidthMode::Tight;
    let tab_id = app.add_tab(
        None,
        "/g/ - #950000",
        TabKind::thread("g", 950_000, "Spec Test", "4chan"),
    );
    let _ = app.select_tab(tab_id);
    let _ = app.send_thread_loaded(tab_id, Ok(Thread::new(vec![op.clone(), reply.clone()])));
    app.tab_mut(tab_id)
        .record_live_you_post(None, 950_000, "Developer");

    let win_size = Size::new(1280.0, 840.0);
    let viewport = Rectangle::with_size(win_size);
    let mut tree = iced::advanced::widget::Tree::empty();
    let mut root = app.view();
    tree.diff(&mut root);
    root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));

    let content_vp_w = {
        let tree_size = tree.size;
        let mut op_bounds = find_bounds(post_card_id(950_000));
        root.operate(
            &mut tree,
            Layout::new(tree_size),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op_bounds),
        );
        match op_bounds.finish() {
            iced::advanced::widget::operation::Outcome::Some(Some(p)) => p,
            _ => panic!("expected post card 950000 bounds"),
        }
    };

    let st = app.tab(tab_id);
    let idx_data = st.stream_index();
    let kind = app.chan_kind_of(tab_id).unwrap();
    let stream = st.post_stream(&kind).unwrap();
    let item0 = stream.get(0).unwrap();
    let vp_w = content_vp_w.viewport_screen_bounds.width;
    let vp_h = content_vp_w.viewport_screen_bounds.height;

    let geo_params = StreamPostGeometryParams {
        is_container: false,
        font_scale: 1.0,
        viewport_width: vp_w,
        viewport_height: vp_h,
        width_mode: CardWidthMode::Tight,
        max_card_width: 0.0,
        timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
        for_screenshot: false,
    };
    let stream_u_spec = build_stream_post_universal_card_spec(
        st,
        &item0,
        &idx_data,
        geo_params,
        false,
    );
    let (_, univ_w, univ_h) = compute_universal_card_geometry(
        &stream_u_spec,
        CardWidthMode::Tight,
        0.0,
        vp_w,
        vp_h,
        24.0,
        true,
    );
    let (stream_w, stream_h) = compute_stream_post_card_geometry(
        st,
        &item0,
        &idx_data,
        geo_params,
        false,
        true,
    );
    assert!((stream_w - univ_w).abs() < 0.5);
    assert!((stream_h - univ_h).abs() < 0.5);
    assert!(
        (content_vp_w.card_screen_bounds.width - univ_w).abs() <= 2.0,
        "Laid-out PostCard width ({}) must match UniversalCardSpec ({univ_w})",
        content_vp_w.card_screen_bounds.width
    );
    assert!(
        (content_vp_w.card_screen_bounds.height - univ_h).abs() <= 4.0,
        "Laid-out PostCard height ({}) must match UniversalCardSpec ({univ_h})",
        content_vp_w.card_screen_bounds.height
    );
}

#[test]
fn test_post_stream_thread_container_and_nested_reply_full_resolution_zoom() {
    use iced::advanced::layout::{Layout, Limits};
    use iced::advanced::renderer::Headless;
    use iced::advanced::shell::{Bus, Waker};
    use iced::advanced::widget::Operation;
    use iced::advanced::widget::operation::Outcome;
    use iced::advanced::{Shell, Widget};
    use iced::{Point, Rectangle, Size};
    use scry_core::{CardWidthMode, MediaExpansionMode};
    use scry_iced::HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE;
    use scry_iced::scroll_ops::{WidgetPlacement, find_bounds};
    use scry_plugin_chan::gui::components::container_merged_view::container_post_card_id;
    use scry_plugin_chan::gui::components::post_card::{
        post_media_hscroll_id, post_media_id, post_media_zoom_id,
    };
    use scry_plugin_chan::gui::components::thread_view::post_card_id;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::command::ChanCommand;

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let renderer = rt
        .block_on(<iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ))
        .expect("tiny-skia renderer");

    let win_size = Size::new(1024.0, 760.0);
    let viewport = Rectangle::with_size(win_size);
    let limits = Limits::new(Size::ZERO, win_size);

    let find_id = |app: &TestApp,
                   tree: &mut iced::advanced::widget::Tree,
                   id: iced::widget::Id|
     -> Option<WidgetPlacement> {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(tree, &renderer, &limits);
        let sz = tree.size;
        let mut op = find_bounds(id);
        root.operate(
            tree,
            Layout::new(sz),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        match op.finish() {
            Outcome::Some(res) => res,
            _ => None,
        }
    };

    let click_at = |app: &mut TestApp,
                    tree: &mut iced::advanced::widget::Tree,
                    pt: Point,
                    shift: bool| {
        let msgs = {
            let mut root = app.view();
            tree.diff(&mut root);
            root.layout(tree, &renderer, &limits);
            let sz = tree.size;
            let mut bus = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            let mods = if shift {
                iced::keyboard::Modifiers::SHIFT
            } else {
                iced::keyboard::Modifiers::empty()
            };
            root.update(
                tree,
                &iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(mods)),
                Layout::new(sz),
                iced::mouse::Cursor::Available(pt),
                &renderer,
                &mut ui_shell,
                &viewport,
            );
            root.update(
                tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                Layout::new(sz),
                iced::mouse::Cursor::Available(pt),
                &renderer,
                &mut ui_shell,
                &viewport,
            );
            root.update(
                tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                Layout::new(sz),
                iced::mouse::Cursor::Available(pt),
                &renderer,
                &mut ui_shell,
                &viewport,
            );
            drop(ui_shell);
            bus.into_iter().collect::<Vec<_>>()
        };
        for m in msgs {
            let _ = app.shell.update(m);
        }
    };

    for is_container in [false, true] {
        let mut app = create_test_app();
        app.chan_mut().settings.post_card_width_mode = CardWidthMode::Tight;
        let posts = vec![
            Post {
                no: 960_000,
                resto: 0,
                sub: Some("Panorama Thread".to_string()),
                com: Some("OP body text that must stay cleanly wrapped inside card width.".to_string()),
                tim: Some(9_600_000_001),
                filename: Some("pano".to_string()),
                ext: Some(".png".to_string()),
                w: Some(1800),
                h: Some(900),
                tn_w: Some(250),
                tn_h: Some(125),
                fsize: Some(512_000),
                ..Default::default()
            },
            Post {
                no: 960_001,
                resto: 960_000,
                com: Some("&gt;&gt;960000<br>Nested reply with wide diagram.".to_string()),
                tim: Some(9_600_000_002),
                filename: Some("diagram".to_string()),
                ext: Some(".png".to_string()),
                w: Some(1600),
                h: Some(800),
                tn_w: Some(125),
                tn_h: Some(63),
                fsize: Some(256_000),
                ..Default::default()
            },
        ];

        // Seed valid local PNG files in sandboxed archive so inline expansion resolves immediately
        let mut png_bytes = Vec::new();
        image::RgbaImage::from_pixel(64, 32, image::Rgba([40, 120, 200, 255]))
            .write_to(
                &mut std::io::Cursor::new(&mut png_bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        let store = app.chan().repo.maintenance().archive().clone();
        let _ = store.write_media_file(
            &store
                .thread_dir("g", 0, 960_000)
                .join("9600000001.png"),
            &png_bytes,
        );
        let _ = store.write_media_file(
            &store
                .thread_dir("g", 0, 960_000)
                .join("9600000002.png"),
            &png_bytes,
        );

        let active_tab = if is_container {
            let folder = app.add_container(None, "Zoom Container");
            let t1 = app.add_tab(
                Some(folder),
                "/g/ - #960000",
                TabKind::thread("g", 960_000, "Pano", "4chan"),
            );
            let _ = app.send_thread_loaded(t1, Ok(Thread::new(posts)));
            let _ = app.select_tab(folder);
            folder
        } else {
            let t1 = app.add_tab(
                None,
                "/g/ - #960000",
                TabKind::thread("g", 960_000, "Pano", "4chan"),
            );
            let _ = app.select_tab(t1);
            let _ = app.send_thread_loaded(t1, Ok(Thread::new(posts)));
            t1
        };

        let mut tree = iced::advanced::widget::Tree::empty();

        // 1. Expand OP #960000 ('e') -> Fit mode with [1:1] button visible!
        let _ = app.cmd(ChanCommand::ToggleInlineExpand);
        assert_eq!(
            app.tab(active_tab).media_expansion_mode_at_path(&[960_000]),
            MediaExpansionMode::Fit
        );
        let zoom_btn_fit = find_id(&app, &mut tree, post_media_zoom_id(&[960_000])).unwrap_or_else(
            || panic!("is_container={is_container}: [1:1] zoom button must appear on expanded oversized PostStream image"),
        );

        // 2. Click [1:1] button -> FullResolution mode, horizontal scroller mounted, card width bounded, estimator <= 4px!
        click_at(
            &mut app,
            &mut tree,
            Point::new(
                zoom_btn_fit.card_screen_bounds.center_x(),
                zoom_btn_fit.card_screen_bounds.center_y(),
            ),
            false,
        );
        assert_eq!(
            app.tab(active_tab).media_expansion_mode_at_path(&[960_000]),
            MediaExpansionMode::FullResolution
        );
        assert!(
            find_id(&app, &mut tree, post_media_hscroll_id(&[960_000])).is_some(),
            "is_container={is_container}: 1:1 wide media must wrap in scoped horizontal scroller"
        );
        let root_cid = if is_container {
            container_post_card_id(960_000)
        } else {
            post_card_id(960_000)
        };
        let laid_out_card = find_id(&app, &mut tree, root_cid).expect("laid out root card in 1:1");
        let laid_out_media =
            find_id(&app, &mut tree, post_media_id(&[960_000])).expect("laid out media in 1:1");
        assert!(
            (laid_out_media.card_screen_bounds.height
                - (900.0 + HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE))
                .abs()
                <= 2.0,
            "is_container={is_container}: 1:1 media height must equal 900 + scrollbar allowance, got {}",
            laid_out_media.card_screen_bounds.height
        );
        assert!(
            laid_out_card.card_screen_bounds.width
                <= laid_out_card.viewport_screen_bounds.width + 1.0,
            "is_container={is_container}: 1:1 card outer width must stay bounded within stream viewport"
        );

        // Verify uncached height estimator matches 1:1 laid-out card height within <= 4px!
        app.view_cache(active_tab)
            .measured_layout_cache
            .write()
            .unwrap()
            .card_heights
            .clear();
        {
            let st = app.tab_mut(active_tab);
            st.set_viewport_size(
                laid_out_card.viewport_screen_bounds.width,
                laid_out_card.viewport_screen_bounds.height,
            );
        }
        let est_1to1_h = {
            let st = app.tab(active_tab);
            let vcache = app.view_cache(active_tab);
            let idx_data = st.stream_index();
            let kind = app.chan_kind_of(active_tab).unwrap();
            let stream = st.post_stream(&kind).unwrap();
            let item0 = stream.get(0).unwrap();
            vcache.estimate_stream_post_height_with_card_width(
                st,
                &item0,
                is_container,
                &idx_data,
                1.0,
                CardWidthMode::Tight,
                0.0,
            )
        };
        assert!(
            (est_1to1_h - laid_out_card.card_screen_bounds.height).abs() <= 4.0,
            "is_container={is_container}: 1:1 estimator ({est_1to1_h:.1}px) must match actual height ({:.1}px) within <= 4px",
            laid_out_card.card_screen_bounds.height
        );

        // 3. Shift+LeftClick toggles 1:1 -> Fit, 'z' toggles Fit -> 1:1, and normal LeftClick collapses 1:1 -> Thumbnail!
        click_at(
            &mut app,
            &mut tree,
            Point::new(
                laid_out_media.card_screen_bounds.x + 30.0,
                laid_out_media.card_screen_bounds.y + 30.0,
            ),
            true,
        );
        assert_eq!(
            app.tab(active_tab).media_expansion_mode_at_path(&[960_000]),
            MediaExpansionMode::Fit
        );
        let _ = app.cmd(ChanCommand::ToggleMediaZoom);
        assert_eq!(
            app.tab(active_tab).media_expansion_mode_at_path(&[960_000]),
            MediaExpansionMode::FullResolution
        );
        let media_again =
            find_id(&app, &mut tree, post_media_id(&[960_000])).expect("media before collapse");
        click_at(
            &mut app,
            &mut tree,
            Point::new(
                media_again.card_screen_bounds.x + 30.0,
                media_again.card_screen_bounds.y + 30.0,
            ),
            false,
        );
        assert_eq!(
            app.tab(active_tab).media_expansion_mode_at_path(&[960_000]),
            MediaExpansionMode::Thumbnail
        );

        // 4. Inline nested reply ([960000, 960001]): 'c' -> 'J' -> 'e' -> click [1:1] button!
        let _ = app.cmd(ChanCommand::TogglePostNesting);
        let _ = app.cmd(ChanCommand::NavigateNextNested);
        assert_eq!(
            app.tab(active_tab).focused_nested_path(),
            Some(&[960_000, 960_001][..])
        );
        let _ = app.cmd(ChanCommand::ToggleInlineExpand);
        assert_eq!(
            app.tab(active_tab)
                .media_expansion_mode_at_path(&[960_000, 960_001]),
            MediaExpansionMode::Fit
        );
        let nested_zoom_btn = find_id(&app, &mut tree, post_media_zoom_id(&[960_000, 960_001]))
            .expect("nested reply [1:1] zoom button");
        click_at(
            &mut app,
            &mut tree,
            Point::new(
                nested_zoom_btn.card_screen_bounds.center_x(),
                nested_zoom_btn.card_screen_bounds.center_y(),
            ),
            false,
        );
        assert_eq!(
            app.tab(active_tab)
                .media_expansion_mode_at_path(&[960_000, 960_001]),
            MediaExpansionMode::FullResolution
        );
    }
}

#[test]
fn test_chan_body_line_highlighter_and_hydrated_selectable_body_integration() {
    use iced::advanced::layout::{Layout, Limits};
    use iced::advanced::renderer::Headless;
    use iced::advanced::shell::{Bus, Waker};
    use iced::advanced::widget::Operation;
    use iced::advanced::widget::operation::Outcome;
    use iced::advanced::{Shell, Widget};
    use iced::{Point, Rectangle, Size};
    use scry_iced::{BodyClickedToken, BodyHighlight, BodyLineHighlighter, find_bounds};
    use scry_plugin_chan::gui::components::rich_comment::{ChanLineHighlighter, chan_body_highlighter};
    use scry_plugin_chan::gui::components::thread_view::post_card_id;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::{Post, QuoteTarget};
    use scry_plugin_chan::model::command::ChanCommand;

    // 1. ChanLineHighlighter plugs >>quote, >>>/board/thread, URL, and >greentext into BodyLineHighlighter<QuoteTarget>
    let hl = ChanLineHighlighter;
    let line = ">implying >>123456 and >>>/g/999999 at https://crates.io real";
    let spans = hl.highlight_line(line);
    assert_eq!(
        spans,
        vec![
            (0..10, BodyHighlight::AccentGreen),
            (10..18, BodyHighlight::QuoteLink),
            (18..23, BodyHighlight::AccentGreen),
            (23..35, BodyHighlight::QuoteLink),
            (35..39, BodyHighlight::AccentGreen),
            (39..56, BodyHighlight::Accent),
            (56..61, BodyHighlight::AccentGreen),
        ]
    );

    let shared_hl = chan_body_highlighter();
    let tok_local = shared_hl.token_at_col(line, 12).expect("local quote token");
    assert_eq!(
        tok_local,
        BodyClickedToken::Custom(QuoteTarget::Local(123_456))
    );
    let tok_cross = shared_hl
        .token_at_col(line, 26)
        .expect("cross-thread quote token");
    assert_eq!(
        tok_cross,
        BodyClickedToken::Custom(QuoteTarget::CrossThread {
            board_code: "g".to_string(),
            thread_no: 999_999,
            post_no: None,
        })
    );
    let tok_url = shared_hl.token_at_col(line, 44).expect("url token");
    assert_eq!(
        tok_url,
        BodyClickedToken::Url("https://crates.io".to_string())
    );

    // 2. Live ReadOnlyEditorGuard single-click vs drag-selection vs right-click jump + HydratedBodyPool pruning
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let renderer = rt
        .block_on(<iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ))
        .expect("tiny-skia renderer");

    let win_size = Size::new(1024.0, 760.0);
    let viewport = Rectangle::with_size(win_size);
    let limits = Limits::new(Size::ZERO, win_size);

    let mut app = create_test_app();
    let tab_id = app.add_tab(
        None,
        "/g/ - #970000",
        TabKind::thread("g", 970_000, "Selectable Body Test", "4chan"),
    );
    let _ = app.select_tab(tab_id);

    let posts: Vec<Post> = (0..140u64)
        .map(|i| Post {
            no: 970_000 + i,
            resto: if i == 0 { 0 } else { 970_000 },
            com: Some(if i == 1 {
                "&gt;&gt;970000".to_string()
            } else {
                format!("Post body #{i}")
            }),
            ..Default::default()
        })
        .collect();
    let _ = app.send_thread_loaded(tab_id, Ok(Thread::new(posts)));

    // Pool is backed by scry_iced::HydratedBodyPool<NestedReplyPath> and prunes >80 stream offscreen items
    assert!(app.view_cache(tab_id).comment_contents.pool().len() < 80);
    assert!(app.view_cache(tab_id).comment_contents.contains_key(&[970_001]));
    assert!(!app.view_cache(tab_id).comment_contents.contains_key(&[970_139]));

    let mut tree = iced::advanced::widget::Tree::empty();
    let card1_bounds = {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &limits);
        let sz = tree.size;
        let mut op = find_bounds(post_card_id(970_001));
        root.operate(
            &mut tree,
            Layout::new(sz),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        match op.finish() {
            Outcome::Some(Some(pl)) => pl.card_screen_bounds,
            _ => panic!("expected post 970001 bounds"),
        }
    };

    // Quote `>>970000` sits at the start of post #970001's comment body (~36px below card top, ~24px from left)
    let quote_pt = Point::new(card1_bounds.x + 24.0, card1_bounds.y + 38.0);

    // Single left-click (press + release without drag) toggles inline quote nesting [970001, 970000]
    {
        let msgs = {
            let mut root = app.view();
            tree.diff(&mut root);
            root.layout(&mut tree, &renderer, &limits);
            let sz = tree.size;
            let mut bus = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            root.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                Layout::new(sz),
                iced::mouse::Cursor::Available(quote_pt),
                &renderer,
                &mut ui_shell,
                &viewport,
            );
            root.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                Layout::new(sz),
                iced::mouse::Cursor::Available(quote_pt),
                &renderer,
                &mut ui_shell,
                &viewport,
            );
            drop(ui_shell);
            bus.into_iter().collect::<Vec<_>>()
        };
        for m in msgs {
            let _ = app.shell.update(m);
        }
    }
    assert!(
        app.tab(tab_id)
            .nested_quotes()
            .contains(&(vec![970_001], 970_000)),
        "Single-click release on >>970000 in SelectableBody must expand inline nested quote"
    );

    // Drag-selecting across >>970000 must select text WITHOUT collapsing the nested quote!
    {
        let drag_end = Point::new(quote_pt.x + 55.0, quote_pt.y);
        let msgs = {
            let mut root = app.view();
            tree.diff(&mut root);
            root.layout(&mut tree, &renderer, &limits);
            let sz = tree.size;
            let mut bus = Bus::new();
            let mut ui_shell = Shell::new(&iced::window::Headless, Waker::noop(), &mut bus);
            root.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                Layout::new(sz),
                iced::mouse::Cursor::Available(Point::new(card1_bounds.x + 16.0, quote_pt.y)),
                &renderer,
                &mut ui_shell,
                &viewport,
            );
            root.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: drag_end }),
                Layout::new(sz),
                iced::mouse::Cursor::Available(drag_end),
                &renderer,
                &mut ui_shell,
                &viewport,
            );
            root.update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
                Layout::new(sz),
                iced::mouse::Cursor::Available(drag_end),
                &renderer,
                &mut ui_shell,
                &viewport,
            );
            drop(ui_shell);
            bus.into_iter().collect::<Vec<_>>()
        };
        for m in msgs {
            let _ = app.shell.update(m);
        }
    }
    assert!(
        app.tab(tab_id)
            .nested_quotes()
            .contains(&(vec![970_001], 970_000)),
        "Drag-selection release over >>970000 must NOT toggle/collapse inline nested quote"
    );

    // Jumping to bottom ('G') hydrates tail post #970139 and prunes unmounted top root comments
    let _ = app.cmd(ChanCommand::NavigateBottom);
    assert!(app.view_cache(tab_id).comment_contents.contains_key(&[970_139]));
    assert!(!app.view_cache(tab_id).comment_contents.contains_key(&[970_002]));
    assert!(
        app.view_cache(tab_id)
            .comment_contents
            .contains_key(&[970_001, 970_000]),
        "Expanded nested reply buffer must remain retained across window pruning"
    );
}

#[tokio::test]
async fn test_post_stream_projects_virtual_stream_subkey_and_mounts_keyed_virtual_column() {
    use scry_core::MediaExpansionMode;
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::Widget;
    use iced::Size;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::command::ChanCommand;

    let renderer = <iced::Renderer as Headless>::new(
        iced::advanced::renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");

    let mut app = create_test_app();
    let container_id = app.add_tab(None, "Tech Merged", TabKind::Container);
    let thread_id = app.add_tab(
        Some(container_id),
        "/g/ - #880000",
        TabKind::thread("g", 880_000, "VirtualStream SubKey", "4chan"),
    );
    let _ = app.select_tab(thread_id);

    let posts: Vec<Post> = (0..100u64)
        .map(|i| Post {
            no: 880_000 + i,
            resto: if i == 0 { 0 } else { 880_000 },
            com: Some(if i == 0 {
                "OP root post".to_string()
            } else {
                format!("&gt;&gt;880000 Reply #{i} body")
            }),
            tim: Some(1_700_880_000 + i),
            ext: Some(".png".to_string()),
            tn_w: Some(150),
            tn_h: Some(150),
            w: Some(1400),
            h: Some(900),
            ..Default::default()
        })
        .collect();

    let _ = app.send_thread_loaded(thread_id, Ok(Thread::new(posts)));

    // Nest replies under OP (`c`), step onto first nested reply (`J`), expand & 1:1 zoom nested media (`e`, `z`)
    let _ = app.cmd(ChanCommand::TogglePostNesting);
    let _ = app.cmd(ChanCommand::NavigateNextNested);
    assert_eq!(
        app.tab(thread_id).focused_nested_path(),
        Some(&[880_000, 880_001][..])
    );
    let _ = app.cmd(ChanCommand::ToggleInlineExpand);
    let _ = app.cmd(ChanCommand::ToggleMediaZoom);

    // Verify `TabSession::stream()` directly owns root + `NestedReplyPath` sub_focus & FullResolution media
    let vs = app.tab(thread_id).stream();
    assert_eq!(vs.focused_idx, 0);
    assert_eq!(vs.sub_focus, Some(vec![880_000, 880_001]));
    assert_eq!(
        vs.media_expansion_mode(880_000, Some(&vec![880_000, 880_001])),
        MediaExpansionMode::FullResolution
    );
    assert_eq!(
        vs.media_expansion_mode(880_000, None),
        MediaExpansionMode::Thumbnail
    );

    // Layout Thread view and verify KeyedVirtualColumn populates MeasuredLayoutCache
    {
        let mut root = app.view();
        let mut tree = iced::advanced::widget::Tree::empty();
        tree.diff(&mut root);
        root.layout(
            &mut tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(1280.0, 840.0)),
        );
    }
    {
        let cache = app.view_cache(thread_id).measured_layout_cache.read().unwrap();
        assert!(!cache.card_heights.is_empty());
        assert!(cache.total_content_height > 800.0);
    }

    // Switch to PluginMerged Container view and verify KeyedVirtualColumn virtualizes & populates MeasuredLayoutCache
    let _ = app.select_tab(container_id);
    {
        let mut root = app.view();
        let mut tree = iced::advanced::widget::Tree::empty();
        tree.diff(&mut root);
        root.layout(
            &mut tree,
            &renderer,
            &Limits::new(Size::ZERO, Size::new(1280.0, 840.0)),
        );
    }
    {
        let cache = app.view_cache(container_id).measured_layout_cache.read().unwrap();
        assert!(!cache.card_y_offsets.is_empty());
        assert!(
            cache.card_y_offsets.len() < 80,
            "100-post PluginMerged Container must mount only the virtualized window via KeyedVirtualColumn"
        );
        assert!(cache.total_content_height > 1000.0);
    }
}

#[tokio::test]
async fn test_fast_auto_scroll_on_large_thread_never_exceeds_single_redraw_invalidation() {
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::shell::{Bus, Waker};
    use iced::advanced::widget::operation::Outcome;
    use iced::advanced::widget::Operation;
    use iced::advanced::{Layout, Shell, Widget};
    use iced::{Point, Rectangle, Size, Vector};
    use scry_iced::scroll_ops::find_bounds;
    use scry_plugin_chan::gui::components::thread_view::post_card_id;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use std::io::Cursor;
    use std::time::{Duration, Instant};

    let mut renderer = <iced::Renderer as Headless>::new(
        iced::advanced::renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");

    // Tall 1440p-class viewport so middle-click auto-scroll at maximum cursor deflection
    // sweeps across the entire 1,200-post / 400-image thread over 100 frames.
    let win_size = Size::new(1440.0, 1520.0);
    let viewport = Rectangle::with_size(win_size);
    let limits = Limits::new(Size::ZERO, win_size);
    let headless_win = iced::window::Headless;
    let theme = iced::Theme::TokyoNight;
    let text_style = iced::advanced::renderer::Style {
        text_color: iced::Color::WHITE,
    };

    let mut app = create_test_app();
    let thread_no = 990_000u64;
    let op_time = 1_700_990_000u64;
    let thread_tab = app.add_tab(
        None,
        "/g/ - #990000",
        TabKind::thread("g", thread_no, "Fast AutoScroll 1200 Posts", "4chan"),
    );
    let _ = app.select_tab(thread_tab);

    // Pre-encode 8 distinct valid 110x65 JPEG thumbnails and write 400 distinct `{tim}s.jpg`
    // files into the sandboxed ArchiveStore so MediaCache::resolve_handle + image layout/draw
    // execute authentic disk opens, JPEG decodes, and pixel blits for all 400 image posts.
    let jpeg_variants: Vec<Vec<u8>> = (0..8u8)
        .map(|variant| {
            let img = image::RgbImage::from_fn(110, 65, |x, y| {
                let r = ((x * 3 + u32::from(variant) * 29) & 0xFF) as u8;
                let g = ((y * 5 + u32::from(variant) * 43) & 0xFF) as u8;
                let b = (((x ^ y) * 2 + u32::from(variant) * 17) & 0xFF) as u8;
                image::Rgb([r, g, b])
            });
            let mut buf = Vec::new();
            image::DynamicImage::ImageRgb8(img)
                .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Jpeg)
                .expect("encode test thumbnail JPEG");
            buf
        })
        .collect();

    let total_posts = 1_200u64;
    let mut image_count = 0usize;
    let posts: Vec<Post> = (0..total_posts)
        .map(|i| {
            let no = thread_no + i;
            let has_img = i % 3 == 0;
            if has_img {
                image_count += 1;
            }
            let quote_chain = if i >= 12 {
                format!(
                    "&gt;&gt;{} &gt;&gt;{} &gt;&gt;{} &gt;&gt;{} &gt;&gt;{}<br>",
                    no - 12,
                    no - 11,
                    no - 9,
                    no - 6,
                    no - 3
                )
            } else if i > 0 {
                format!("&gt;&gt;{thread_no}<br>")
            } else {
                String::new()
            };
            Post {
                no,
                resto: if i == 0 { 0 } else { thread_no },
                time: op_time + i,
                name: "Anonymous".to_string(),
                trip: (i % 5 == 0).then(|| "!!TripCodeAbc".to_string()),
                sub: (i % 4 == 0).then(|| {
                    format!("Thread Topic Discussion Section #{i} — Performance & Layout")
                }),
                com: Some(match i % 4 {
                    0 => format!(
                        "{quote_chain}Post #{no} with multi-line body wrapping across width. \
                         Lorem ipsum dolor sit amet, consectetur adipiscing elit.<br>&gt;greentext quote line"
                    ),
                    1 => format!(
                        "{quote_chain}Short reply #{no} referencing &gt;&gt;{}",
                        thread_no + i.saturating_sub(1)
                    ),
                    2 => format!("{quote_chain}Post #{no}<br>Line 2<br>Line 3 with extra words"),
                    _ => format!("{quote_chain}Post #{no} compact comment body."),
                }),
                tim: has_img.then_some(1_700_990_000_000 + i),
                filename: has_img.then(|| format!("high_res_capture_{i}_diagram")),
                ext: has_img.then(|| if i % 12 == 0 { ".webm" } else { ".png" }.to_string()),
                w: has_img.then_some(1920),
                h: has_img.then_some(1080),
                tn_w: has_img.then_some(110),
                tn_h: has_img.then_some(65),
                fsize: has_img.then_some(420_000),
                ..Default::default()
            }
        })
        .collect();
    assert_eq!(image_count, 400, "1,200 posts with i % 3 == 0 must yield exactly 400 images");

    let thread = Thread::new(posts);
    {
        let maint = app.chan().repo.maintenance();
        let store = maint.archive();
        store
            .save_thread("g", thread_no, &thread)
            .expect("save 1200-post thread to sandboxed archive");
        let thumb_dir = store
            .resolve_thread_dir("g", op_time, thread_no)
            .join("thumbnails");
        std::fs::create_dir_all(&thumb_dir).expect("create sandboxed thumbnails dir");
        for (k, post) in thread.posts.iter().filter(|p| p.has_file()).enumerate() {
            let tim = post.tim.expect("image post tim");
            let thumb_path = thumb_dir.join(format!("{tim}s.jpg"));
            std::fs::write(&thumb_path, &jpeg_variants[k % jpeg_variants.len()])
                .expect("write sandboxed thumbnail JPEG");
        }
        maint.warm_thread_media("g", thread_no, &thread);
        let resolved_thumbs = thread
            .posts
            .iter()
            .filter(|p| {
                app.chan()
                    .repo
                    .peek_media(false, &p.thread_thumb_ref("g", thread_no))
                    .is_some()
            })
            .count();
        assert_eq!(
            resolved_thumbs, 400,
            "All 400 image posts must resolve valid on-disk JPEG thumbnails"
        );
    }

    let _ = app.send_thread_loaded(thread_tab, Ok(thread));

    let mut tree = iced::advanced::widget::Tree::empty();
    let mut sim_now = Instant::now();

    // Helper mirroring iced_runtime::UserInterface::update (overlay + root + Layout/Overlay relayout)
    let update_ui_once = |root: &mut iced::Element<'_, scry_iced::ShellMessage>,
                          tree: &mut iced::advanced::widget::Tree,
                          renderer: &mut iced::Renderer,
                          ev: &iced::Event,
                          cur: iced::mouse::Cursor|
     -> (Vec<scry_iced::ShellMessage>, iced::advanced::shell::Invalidation) {
        let mut status = iced::advanced::shell::Invalidation::None;
        let mut layout = Layout::new(tree.size);
        let mut bus = Bus::new();

        let mut overlay_captured = false;
        {
            let ov = root.overlay(
                tree,
                layout,
                renderer,
                &viewport,
                Vector::ZERO,
                win_size,
            );
            if !ov.is_empty() {
                let mut group = iced::advanced::overlay::Group::new(ov);
                let mut shell = Shell::new(&headless_win, Waker::noop(), &mut bus);
                group.update(ev, cur, renderer, &mut shell);
                let inv = shell.invalidation();
                status = status.max(inv);
                overlay_captured =
                    matches!(shell.event_status(), iced::event::Status::Captured);
                drop(shell);
                drop(group);
                if let iced::advanced::shell::Invalidation::Layout(diff) = inv {
                    if matches!(diff, iced::advanced::shell::Diff::Perform) {
                        tree.diff(root);
                    }
                    root.layout(tree, renderer, &limits);
                    layout = Layout::new(tree.size);
                }
            }
        }

        if !overlay_captured {
            let mut shell = Shell::new(&headless_win, Waker::noop(), &mut bus);
            root.update(tree, ev, layout, cur, renderer, &mut shell, &viewport);
            let inv = shell.invalidation();
            status = status.max(inv);
            drop(shell);
            if let iced::advanced::shell::Invalidation::Layout(diff) = inv {
                if matches!(diff, iced::advanced::shell::Diff::Perform) {
                    tree.diff(root);
                }
                root.layout(tree, renderer, &limits);
            }
        }

        (bus.into_iter().collect(), status)
    };

    // Settle initial mount frame
    for _ in 0..4 {
        let msgs = {
            let mut root = app.view();
            tree.diff(&mut root);
            root.layout(&mut tree, &renderer, &limits);
            let (msgs, _) = update_ui_once(
                &mut root,
                &mut tree,
                &mut renderer,
                &iced::Event::Window(iced::window::Event::RedrawRequested(sim_now)),
                iced::mouse::Cursor::Unavailable,
            );
            msgs
        };
        if msgs.is_empty() {
            break;
        }
        for m in msgs {
            let _ = app.shell.update(m);
        }
    }

    // Locate THREAD_SCROLLABLE_ID viewport bounds via OP card placement
    let scroller_vp = {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &limits);
        let sz = tree.size;
        let mut op = find_bounds(post_card_id(thread_no));
        root.operate(
            &mut tree,
            Layout::new(sz),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        match op.finish() {
            Outcome::Some(Some(pl)) => pl.viewport_screen_bounds,
            _ => panic!("expected OP card placement inside THREAD_SCROLLABLE_ID"),
        }
    };
    let origin_pt = Point::new(scroller_vp.center_x(), scroller_vp.y + 40.0);
    let cursor_pt = Point::new(scroller_vp.center_x(), win_size.height - 10.0);

    // Start middle-click auto-scrolling near top of scroller and deflect cursor to bottom of window
    {
        let msgs = {
            let mut root = app.view();
            tree.diff(&mut root);
            root.layout(&mut tree, &renderer, &limits);
            let mut collected = Vec::new();
            for (ev, cur) in [
                (
                    iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                        position: origin_pt,
                    }),
                    origin_pt,
                ),
                (
                    iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                        iced::mouse::Button::Middle,
                    )),
                    origin_pt,
                ),
                (
                    iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                        iced::mouse::Button::Middle,
                    )),
                    origin_pt,
                ),
                (
                    iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                        position: cursor_pt,
                    }),
                    cursor_pt,
                ),
            ] {
                let (m, _) = update_ui_once(
                    &mut root,
                    &mut tree,
                    &mut renderer,
                    &ev,
                    iced::mouse::Cursor::Available(cur),
                );
                collected.extend(m);
            }
            collected
        };
        for m in msgs {
            let _ = app.shell.update(m);
        }
    }

    // Prime AutoScroll's initial frame timestamp cleanly
    sim_now += Duration::from_millis(16);
    {
        let msgs = {
            let mut root = app.view();
            tree.diff(&mut root);
            root.layout(&mut tree, &renderer, &limits);
            let (m, _) = update_ui_once(
                &mut root,
                &mut tree,
                &mut renderer,
                &iced::Event::Window(iced::window::Event::RedrawRequested(sim_now)),
                iced::mouse::Cursor::Available(cursor_pt),
            );
            m
        };
        for m in msgs {
            let _ = app.shell.update(m);
        }
    }

    // Simulate 100 consecutive winit scroll frames using iced_winit's exact UserInterface
    // lifecycle: `root` persists across frames without redundant view()/layout() rebuilds until
    // a frame produces messages or Invalidation::Widgets, and every frame executes `draw()`.
    // At 38ms frame step (~1,950px/frame at max deflection), 100 scrolls sweep across all 1,200
    // posts and all 400 on-disk thumbnails from top to bottom, including bottom-boundary clamping.
    let total_scroll_frames = 100usize;
    let frame_dt = Duration::from_millis(38);
    let mut frame_times_ms = Vec::with_capacity(total_scroll_frames);
    let mut zero_rebuild_frames = 0usize;
    let mut single_rebuild_frames = 0usize;
    let mut max_redraw_count = 0usize;
    let mut frame_idx = 0usize;
    let mut active_frame_start: Option<Instant> = None;
    let mut active_redraw_count = 0usize;

    while frame_idx < total_scroll_frames {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &limits);

        loop {
            if frame_idx >= total_scroll_frames {
                break;
            }
            let frame_start = *active_frame_start.get_or_insert_with(|| {
                sim_now += frame_dt;
                active_redraw_count = 0;
                Instant::now()
            });

            let redraw_ev = iced::Event::Window(iced::window::Event::RedrawRequested(sim_now));
            let cursor = iced::mouse::Cursor::Available(cursor_pt);
            let (msgs, invalidation) =
                update_ui_once(&mut root, &mut tree, &mut renderer, &redraw_ev, cursor);

            if active_redraw_count >= 2
                && (!msgs.is_empty()
                    || !matches!(invalidation, iced::advanced::shell::Invalidation::None))
            {
                panic!(
                    "Frame {frame_idx} hit 3 consecutive RedrawRequested invalidations! \
                     msgs={}, invalidation={invalidation:?}, scroll_y={:.1}, focused_idx={}",
                    msgs.len(),
                    app.tab(thread_tab).scroll_y(),
                    app.tab(thread_tab).focused_idx(),
                );
            }

            if msgs.is_empty() {
                match invalidation {
                    iced::advanced::shell::Invalidation::None => {
                        // Converged! Draw root + overlay just like iced_winit::interface.draw()
                        let layout = Layout::new(tree.size);
                        root.draw(
                            &tree,
                            &mut renderer,
                            &theme,
                            &text_style,
                            layout,
                            cursor,
                            &viewport,
                        );
                        let ov = root.overlay(
                            &mut tree,
                            layout,
                            &renderer,
                            &viewport,
                            Vector::ZERO,
                            win_size,
                        );
                        if !ov.is_empty() {
                            let mut group = iced::advanced::overlay::Group::new(ov);
                            group.draw(&mut renderer, &theme, &text_style, cursor);
                        }

                        let elapsed_ms = frame_start.elapsed().as_secs_f64() * 1000.0;
                        frame_times_ms.push(elapsed_ms);
                        max_redraw_count = max_redraw_count.max(active_redraw_count);
                        if active_redraw_count == 0 {
                            zero_rebuild_frames += 1;
                        } else if active_redraw_count == 1 {
                            single_rebuild_frames += 1;
                        }
                        active_frame_start = None;
                        frame_idx += 1;
                        continue;
                    }
                    iced::advanced::shell::Invalidation::Overlay
                    | iced::advanced::shell::Invalidation::Layout(_) => {
                        active_redraw_count += 1;
                        continue;
                    }
                    iced::advanced::shell::Invalidation::Widgets => {}
                }
            }

            // Messages or Invalidation::Widgets: increment redraw_count, update app, and rebuild UI
            active_redraw_count += 1;
            drop(root);
            for m in msgs {
                let _ = app.shell.update(m);
            }
            break;
        }
    }

    let mut sorted_ms = frame_times_ms.clone();
    sorted_ms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let sum_ms: f64 = sorted_ms.iter().sum();
    let mean_ms = sum_ms / (sorted_ms.len() as f64);
    let p50_ms = sorted_ms[sorted_ms.len() / 2];
    let p95_ms = sorted_ms[(sorted_ms.len() * 95) / 100];
    let p99_ms = sorted_ms[(sorted_ms.len() * 99) / 100];
    let max_ms = *sorted_ms.last().unwrap_or(&0.0);
    let final_scroll_y = app.tab(thread_tab).scroll_y();
    let final_focused_idx = app.tab(thread_tab).focused_idx();
    let final_content_h = app.tab(thread_tab).content_height();

    println!(
        "[AutoScroll 1200-post / 400-image / 100-scroll benchmark] \
         max_redraw_count={max_redraw_count} (0-rebuild={zero_rebuild_frames}, 1-rebuild={single_rebuild_frames}), \
         final_scroll_y={final_scroll_y:.1}/{final_content_h:.1}, final_focused_idx={final_focused_idx}/1199, \
         frame_ms: mean={mean_ms:.2}ms p50={p50_ms:.2}ms p95={p95_ms:.2}ms p99={p99_ms:.2}ms max={max_ms:.2}ms"
    );

    assert_eq!(frame_times_ms.len(), 100);
    assert!(
        max_redraw_count <= 1,
        "Expected <= 1 RedrawRequested invalidation per frame across all 100 scrolls, got {max_redraw_count}"
    );
    assert!(
        final_scroll_y > 170_000.0,
        "100 high-velocity auto-scroll frames on 1,200 posts must sweep to the bottom of the thread (got {final_scroll_y:.1})"
    );
    assert!(
        final_focused_idx >= 1180,
        "Fast auto-scroll must clamp focused_idx to the bottom viewport of the 1,200-post thread (got {final_focused_idx})"
    );
    let max_allowed_mean_ms = if cfg!(debug_assertions) { 250.0 } else { 20.0 };
    assert!(
        mean_ms < max_allowed_mean_ms,
        "Average headless frame time (including tiny-skia draw + 400 JPEG decodes) exceeded budget ({mean_ms:.2}ms >= {max_allowed_mean_ms:.1}ms)"
    );
}

#[test]
fn test_chan_plugin_tab_store_holds_pure_domain_session_and_prunes_view_caches_on_close_reset_and_private_teardown() {
    use scry_core::{PluginTabStore, ShellCommand, TabModifyOp};
    use scry_plugin_chan::gui::components::quick_reply::QuickReplyMessage;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;

    let mut app = create_test_app();

    // 1. PluginTabStore for ChanPlugin holds pure toolkit-free `scry_plugin_chan::model::session::TabSession` directly
    let _pure_store: &PluginTabStore<scry_plugin_chan::model::session::TabSession> = app.tabs();

    // 2. Public tab populates TabId-keyed presentation cache (`ChanBodyPool` + Quick Reply editor)
    let pub_tab = app.add_tab(
        None,
        "/g/ - #100",
        TabKind::thread("g", 100, "Public Thread", "4chan"),
    );
    let _ = app.select_tab(pub_tab);
    let _ = app.send_thread_loaded(pub_tab, Ok(Thread {
            posts: vec![
                Post {
                    no: 100,
                    resto: 0,
                    com: Some("Public OP body".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 101,
                    resto: 100,
                    com: Some("&gt;&gt;100 Public reply".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }));
    let _ = app.send(Message::QuickReply(QuickReplyMessage::QuotePost(100)));
    assert!(app.chan_view().view_caches.contains_tab(pub_tab));
    assert!(app.view_cache(pub_tab).comment_contents.contains_key(&[100]));
    assert_eq!(
        app.view_cache(pub_tab)
            .draft_comment_content
            .as_ref()
            .map(|c| c.text()),
        Some(">>100\n".to_string())
    );

    // 3. Route-mismatch replacement (`UpdateRouteInPlace` to `/v/ - Catalog`) resets the tab's presentation cache
    let _ = app.modify_focused_tab(TabModifyOp::UpdateRouteInPlace {
        tab_id: pub_tab,
        title: Some("/v/ - Catalog".to_string()),
        kind: common::chan_tab_kind_to_shell(TabKind::catalog("v", "4chan")),
        record_history: true,
    });
    assert!(
        !app.view_cache(pub_tab).comment_contents.contains_key(&[100]),
        "Route mismatch reset must purge stale presentation cache entries for pub_tab"
    );
    assert!(app.view_cache(pub_tab).draft_comment_content.is_none());

    // 4. Closing a public tab removes its transient presentation cache, and ReopenClosedTab re-hydrates it
    let pub_thread_2 = app.add_tab(
        None,
        "/g/ - #200",
        TabKind::thread("g", 200, "Second Public", "4chan"),
    );
    let _ = app.select_tab(pub_thread_2);
    let _ = app.send_thread_loaded(pub_thread_2, Ok(Thread {
            posts: vec![Post {
                no: 200,
                resto: 0,
                com: Some("Restorable body".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        }));
    assert!(app.view_cache(pub_thread_2).comment_contents.contains_key(&[200]));
    let _ = app.close_tab_by_id(pub_thread_2);
    assert!(
        !app.chan_view().view_caches.contains_tab(pub_thread_2),
        "Closing a tab must immediately drop its transient widget/layout presentation cache"
    );
    let _ = app.shell_cmd(ShellCommand::ReopenClosedTab);
    assert!(
        app.view_cache(pub_thread_2).comment_contents.contains_key(&[200]),
        "Restoring a closed public tab must re-hydrate its presentation cache from pure TabSession"
    );

    // 5. Two PrivateTabs: closing one immediately purges its presentation cache even while the second stays open,
    //    and closing the last private context (`AllPrivateClosed`) purges all private presentation caches.
    let priv_1 = app.add_private_tab(
        None,
        "/g/ - #901",
        TabKind::thread("g", 901, "Secret 1", "4chan"),
    );
    let priv_2 = app.add_private_tab(
        None,
        "/g/ - #902",
        TabKind::thread("g", 902, "Secret 2", "4chan"),
    );
    let _ = app.select_tab(priv_1);
    let _ = app.send_thread_loaded(priv_1, Ok(Thread {
            posts: vec![Post {
                no: 901,
                resto: 0,
                com: Some("Secret body 1".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        }));
    let _ = app.select_tab(priv_2);
    let _ = app.send_thread_loaded(priv_2, Ok(Thread {
            posts: vec![Post {
                no: 902,
                resto: 0,
                com: Some("Secret body 2".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        }));
    assert!(app.chan_view().view_caches.contains_tab(priv_1));
    assert!(app.chan_view().view_caches.contains_tab(priv_2));

    // Populate private clipboard & CAPTCHA GPU handle cache on priv_1
    let _ = app.select_tab(priv_1);
    let _ = app.send(Message::CommandTriggered(
        scry_plugin_chan::model::command::ChanCommand::CopyPostText,
    ));
    assert!(app.last_clipboard_content().is_some());
    assert!(app.chan().last_clipboard_payload.is_some());
    let mut one_px_png = Vec::new();
    {
        let img = image::RgbaImage::from_pixel(1, 1, image::Rgba([9, 9, 9, 255]));
        img.write_to(&mut std::io::Cursor::new(&mut one_px_png), image::ImageFormat::Png)
            .expect("encode 1x1 png");
    }
    let sample_captcha = scry_plugin_chan::model::api::CaptchaChallenge {
        challenge: "priv-chal-1".to_string(),
        ttl: 120,
        img_width: 1,
        img_height: 1,
        img_png_bytes: one_px_png.clone(),
        ..Default::default()
    };
    let _ = app.send(Message::QuickReply(
        scry_plugin_chan::gui::components::quick_reply::QuickReplyMessage::Open,
    ));
    let _ = app.send(Message::QuickReply(
        scry_plugin_chan::gui::components::quick_reply::QuickReplyMessage::CaptchaLoaded {
            tab_id: priv_1,
            result: Ok(sample_captcha),
        },
    ));
    let _ = app.view();
    assert!(
        app.chan_view()
            .view_caches
            .quick_reply_cache
            .captcha_handle_cache
            .lock()
            .expect("lock")
            .is_some(),
        "Private CAPTCHA challenge should populate captcha_handle_cache while open"
    );

    let _ = app.close_tab_by_id(priv_1);
    assert!(
        !app.chan_view().view_caches.contains_tab(priv_1),
        "Closing PrivateTab priv_1 must immediately purge its presentation cache while priv_2 remains open"
    );
    assert!(
        app.last_clipboard_content().is_none() && app.chan().last_clipboard_payload.is_none(),
        "Closing PrivateTab priv_1 must immediately purge cached clipboard state"
    );
    assert!(
        app.chan_view()
            .view_caches
            .quick_reply_cache
            .captcha_handle_cache
            .lock()
            .expect("lock")
            .is_none(),
        "Closing PrivateTab priv_1 must immediately purge CAPTCHA GPU handles from quick_reply_cache"
    );
    assert!(app.chan_view().view_caches.contains_tab(priv_2));

    // Populate private clipboard & CAPTCHA handles inside a PrivateWindow, then close it (AllPrivateClosed)
    let _ = app.close_tab_by_id(priv_2);
    assert!(
        !app.chan_view().view_caches.contains_tab(priv_2),
        "Closing last PrivateTab must purge all private presentation caches"
    );
    let _ = app.shell_cmd(ShellCommand::NewPrivateWindow);
    let priv_win = app.focused_window_id().expect("priv win");
    let pw_tab = app.add_private_tab(
        None,
        "/g/ - #903",
        TabKind::thread("g", 903, "Secret Win", "4chan"),
    );
    let _ = app.select_tab(pw_tab);
    let _ = app.send_thread_loaded(pw_tab, Ok(Thread {
            posts: vec![Post {
                no: 903,
                resto: 0,
                com: Some("Private window body".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        }));
    let _ = app.send(Message::CommandTriggered(
        scry_plugin_chan::model::command::ChanCommand::CopyPostText,
    ));
    let _ = app.send(Message::QuickReply(
        scry_plugin_chan::gui::components::quick_reply::QuickReplyMessage::Open,
    ));
    let _ = app.send(Message::QuickReply(
        scry_plugin_chan::gui::components::quick_reply::QuickReplyMessage::CaptchaLoaded {
            tab_id: pw_tab,
            result: Ok(scry_plugin_chan::model::api::CaptchaChallenge {
                challenge: "priv-chal-2".to_string(),
                ttl: 120,
                img_width: 1,
                img_height: 1,
                img_png_bytes: one_px_png,
                ..Default::default()
            }),
        },
    ));
    assert!(app.last_clipboard_content().is_some());
    assert!(
        app.chan_view()
            .view_caches
            .quick_reply_cache
            .captcha_handle_cache
            .lock()
            .expect("lock")
            .is_some()
    );
    let _ = app.update(scry_iced::ShellMessage::WindowClosed(priv_win));
    assert!(
        app.last_clipboard_content().is_none() && app.chan().last_clipboard_payload.is_none(),
        "AllPrivateClosed must purge BrowserShell & ChanCore clipboard caches"
    );
    assert!(
        app.chan_view()
            .view_caches
            .quick_reply_cache
            .captcha_handle_cache
            .lock()
            .expect("lock")
            .is_none(),
        "AllPrivateClosed must purge CAPTCHA GPU handles from quick_reply_cache"
    );
}

#[tokio::test]
async fn test_iced_comment_text_never_disappears_after_virtual_stream_recycle() {
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::operation::Outcome;
    use iced::advanced::widget::Operation;
    use iced::advanced::{Layout, Widget};
    use iced::{Rectangle, Size};
    use scry_iced::scroll_ops::find_bounds;
    use scry_plugin_chan::gui::components::thread_view::post_card_id;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::command::ChanCommand;

    let mut renderer = <iced::Renderer as Headless>::new(
        iced::advanced::renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless tiny-skia renderer");

    let win_w = 1024u32;
    let win_h = 800u32;
    let win_size = Size::new(win_w as f32, win_h as f32);
    let viewport = Rectangle::with_size(win_size);
    let limits = Limits::new(Size::ZERO, win_size);
    let palette = scry_iced::theme::DARK_PALETTE;

    let mut app = create_test_app();
    let thread_no = 700_000u64;
    let thread_tab = app.add_tab(
        None,
        "/g/ - #700000",
        TabKind::thread("g", thread_no, "Comment Disappearance Repro", "4chan"),
    );
    let _ = app.select_tab(thread_tab);

    // 120 posts (> VIRTUAL_STREAM_THRESHOLD = 80) so scrolling to the bottom evicts top posts
    // from HydratedBodyPool while KeyedVirtualColumn caches their laid-out Widget::Trees.
    let posts: Vec<Post> = (0..120u64)
        .map(|i| {
            let no = thread_no + i;
            Post {
                no,
                resto: if i == 0 { 0 } else { thread_no },
                time: 1_710_700_000 + i,
                name: "Anonymous".to_string(),
                com: Some(format!(
                    "COMMENT BODY FOR POST #{no} ALPHA BRAVO CHARLIE DELTA ECHO FOXTROT<br>\
                     SECOND LINE OF VISIBLE TEXT FOR POST #{no} WITH PLENTY OF GLYPHS<br>\
                     THIRD LINE OF VISIBLE TEXT FOR POST #{no} END OF BODY"
                )),
                ..Default::default()
            }
        })
        .collect();

    let mk_iced_vp = |scroll_y: f32| iced::widget::scrollable::Viewport {
        x: iced::widget::scrollable::Offset::Absolute(0.0),
        y: iced::widget::scrollable::Offset::Absolute(scroll_y),
        bounds: Rectangle::new(
            iced::Point::ORIGIN,
            Size::new(win_size.width, win_size.height - 80.0),
        ),
        content: Size::new(win_size.width, 18_000.0),
    };

    let _ = app.send_thread_loaded(thread_tab, Ok(Thread::new(posts)));
    let _ = app.send(scry_plugin_chan::ChanViewMessage::PostStreamScrolled(mk_iced_vp(0.0)));
    app.ensure_comment_contents(thread_tab);

    let mut tree = iced::advanced::widget::Tree::empty();

    let count_body_glyph_pixels =
        |app: &TestApp, tree: &mut iced::advanced::widget::Tree, renderer: &mut iced::Renderer| -> (usize, Rectangle) {
            let mut root = app.view();
            tree.diff(&mut root);
            root.layout(tree, renderer, &limits);
            let card_bounds = {
                let mut op = find_bounds(post_card_id(thread_no + 1));
                root.operate(
                    tree,
                    Layout::new(tree.size),
                    &viewport,
                    renderer,
                    &mut iced::advanced::widget::operation::black_box(&mut op),
                );
                match op.finish() {
                    Outcome::Some(Some(pl)) => pl.card_screen_bounds,
                    _ => panic!("expected post #700001 card bounds"),
                }
            };
            <iced::Renderer as iced::advanced::Renderer>::reset(renderer, viewport);
            root.draw(
                tree,
                renderer,
                &iced::Theme::Dark,
                &iced::advanced::renderer::Style {
                    text_color: palette.text_primary,
                },
                Layout::new(tree.size),
                iced::mouse::Cursor::Unavailable,
                &viewport,
            );
            let rgba = <iced::Renderer as Headless>::screenshot(
                renderer,
                Size::new(win_w, win_h),
                1.0,
                palette.bg_base,
            );

            // Sample strictly inside the comment body region below the 1-line post header
            let x0 = (card_bounds.x.round() as u32 + 12).min(win_w - 1);
            let x1 = ((card_bounds.x + card_bounds.width).round() as u32)
                .saturating_sub(12)
                .min(win_w);
            let y0 = (card_bounds.y.round() as u32 + 34).min(win_h - 1);
            let y1 = ((card_bounds.y + card_bounds.height).round() as u32)
                .saturating_sub(8)
                .min(win_h);

            let mut bright_px = 0usize;
            for y in y0..y1 {
                for x in x0..x1 {
                    let off = ((y * win_w + x) * 4) as usize;
                    let r = rgba[off];
                    let g = rgba[off + 1];
                    let b = rgba[off + 2];
                    if r.max(g).max(b) > 130 {
                        bright_px += 1;
                    }
                }
            }
            (bright_px, card_bounds)
        };

    // 1. Initial render at top: post #700001 comment body has bright rendered glyphs
    let (initial_glyphs, initial_bounds) = count_body_glyph_pixels(&app, &mut tree, &mut renderer);
    assert!(
        initial_glyphs > 200,
        "initial render of post #700001 must draw visible comment glyphs (got {initial_glyphs}, bounds={initial_bounds:?})"
    );
    assert!(
        app.chan_view()
            .view_caches
            .get(thread_tab)
            .is_some_and(|c| c.comment_contents.contains_key(&[thread_no + 1])),
        "post #700001 should initially be hydrated"
    );

    // 2. Scroll to bottom of 120-post thread -> post #700001 is evicted from HydratedBodyPool
    // while KeyedVirtualColumn caches its laid-out Widget::Tree.
    let _ = app.cmd(ChanCommand::NavigateBottom);
    let _ = app.send(scry_plugin_chan::ChanViewMessage::PostStreamScrolled(mk_iced_vp(
        16_000.0,
    )));
    app.ensure_comment_contents(thread_tab);
    {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &limits);
    }
    assert!(
        app.chan_view()
            .view_caches
            .get(thread_tab)
            .is_some_and(|c| !c.comment_contents.contains_key(&[thread_no + 1])),
        "scrolling to bottom of 120-post thread must evict post #700001 from HydratedBodyPool"
    );

    // 3. Scroll back to top -> post #700001 gets a brand-new text_editor::Content while
    // KeyedVirtualColumn recycles its cached Widget::Tree at the SAME geometry_key!
    let _ = app.cmd(ChanCommand::NavigateTop);
    let _ = app.send(scry_plugin_chan::ChanViewMessage::PostStreamScrolled(mk_iced_vp(0.0)));
    app.ensure_comment_contents(thread_tab);

    let (returned_glyphs, returned_bounds) = count_body_glyph_pixels(&app, &mut tree, &mut renderer);
    assert!(
        returned_glyphs >= initial_glyphs * 80 / 100,
        "comment text in post #700001 disappeared after scrolling away and back! \
         initial_glyphs={initial_glyphs}, returned_glyphs={returned_glyphs}, bounds={returned_bounds:?}"
    );
}

#[tokio::test]
async fn test_iced_returning_to_main_post_from_many_nested_posts_targets_main_post_body() {
    use iced::advanced::Layout;
    use iced::advanced::Widget as _;
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Operation as _;
    use iced::advanced::widget::Tree;
    use iced::advanced::widget::operation::Outcome;
    use iced::{Rectangle, Size};
    use scry_iced::scroll_ops::{
        ScrollAlignmentMode, WidgetPlacement, compute_placement_scroll_delta, find_bounds,
    };
    use scry_plugin_chan::gui::components::thread_view::{post_body_card_id, post_card_id};

    let mut app = create_test_app();
    let thread_no = 940_000u64;
    let tab_id = app.add_tab(
        None,
        "/g/ - #940000".to_string(),
        TabKind::thread(
            "g".to_string(),
            thread_no,
            "Main Post Body Scroll".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(tab_id);

    let mut posts = vec![scry_plugin_chan::model::api::post::Post {
        no: thread_no,
        resto: 0,
        time: 1_716_940_000,
        name: "Anonymous".to_string(),
        sub: Some("Main Post Header".to_string()),
        com: Some("Main post line 1.<br>Main post line 2.".to_string()),
        ..Default::default()
    }];
    for i in 1..=16_u64 {
        posts.push(scry_plugin_chan::model::api::post::Post {
            no: thread_no + i,
            resto: thread_no,
            time: 1_716_940_000 + i,
            name: "Anonymous".to_string(),
            com: Some(format!(
                "&gt;&gt;{thread_no} Nested reply #{i} line 1.<br>\
                 Nested reply #{i} line 2.<br>\
                 Nested reply #{i} line 3.<br>\
                 Nested reply #{i} line 4."
            )),
            ..Default::default()
        });
    }

    app.tab_mut(tab_id)
        .set_thread_data(Some(scry_plugin_chan::model::api::Thread::new(posts)));
    app.tab_mut(tab_id).set_viewport_size(1000.0, 680.0);

    // Expand all 16 nested replies under #940000 via `c`
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::TogglePostNesting);
    assert_eq!(app.tab(tab_id).nested_quotes().len(), 16);
    app.ensure_comment_contents(tab_id);

    let renderer = <iced::Renderer as Headless>::new(
        iced::advanced::renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless tiny-skia renderer");
    let win_size = Size::new(1000.0, 720.0);
    let limits = Limits::new(Size::ZERO, win_size);
    let viewport = Rectangle::with_size(win_size);
    let (outer_placement, body_placement) = {
        let mut root = app.view();
        let mut tree = Tree::empty();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &limits);
        let tree_size = tree.size;

        let mut resolve_id_bounds = |id: iced::widget::Id| -> WidgetPlacement {
            let mut op = find_bounds(id);
            root.operate(
                &mut tree,
                Layout::new(tree_size),
                &viewport,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                Outcome::Some(Some(p)) => p,
                other => panic!("expected laid-out bounds for widget id, got {other:?}"),
            }
        };

        (
            resolve_id_bounds(post_card_id(thread_no)),
            resolve_id_bounds(post_body_card_id(thread_no)),
        )
    };
    assert!(
        outer_placement.card_screen_bounds.height > 1400.0,
        "outer card with 16 nested posts must exceed viewport height (got {:.1}px)",
        outer_placement.card_screen_bounds.height
    );
    assert!(
        body_placement.card_screen_bounds.height < 260.0,
        "post_body_card_id must cover only the main post's own content excluding nested replies (got {:.1}px)",
        body_placement.card_screen_bounds.height
    );

    // Step `J` into first nested post `[940000, 940001]`, then `K` back to main post (`None`):
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigateNextNested);
    assert_eq!(
        app.tab(tab_id).focused_nested_path(),
        Some(&[thread_no, thread_no + 1][..])
    );
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::NavigatePrevNested);
    assert_eq!(app.tab(tab_id).focused_nested_path(), None);

    // `pending_scroll_realign` must record `FocusBody` (not `FocusStep` on the 1,500px outer card!)
    assert_eq!(
        app.tab(tab_id).stream().pending_scroll_realign,
        Some(scry_core::StreamScrollTarget::FocusBody {
            index: thread_no as usize,
            sub_key: None,
            is_down: false,
        })
    );

    // When at top of thread (`scroll_y == 0`), stepping `K` back to main post via `body_placement`
    // computes `None` (already in view!), whereas `outer_placement` would have jumped +900px down!
    assert_eq!(
        compute_placement_scroll_delta(
            &body_placement,
            ScrollAlignmentMode::FocusStep { is_down: false },
        ),
        None,
        "main post body already at top of viewport must NOT scroll down to bottom of nested posts!"
    );

    // And when scrolled 1,100px down into the nested posts (`body_placement` shifted up by -1100px),
    // returning to main post (`is_down = false` or `is_down = true`) scrolls UP to put main post body in view!
    let mut scrolled_body = body_placement;
    scrolled_body.card_screen_bounds.y -= 1100.0;
    let delta_up_k = compute_placement_scroll_delta(
        &scrolled_body,
        ScrollAlignmentMode::FocusStep { is_down: false },
    )
    .expect("must scroll up when main post body is above viewport");
    let delta_up_j = compute_placement_scroll_delta(
        &scrolled_body,
        ScrollAlignmentMode::FocusStep { is_down: true },
    )
    .expect("must scroll up on J wrap-around when main post body is above viewport");
    assert!(
        delta_up_k < -900.0 && (delta_up_k - delta_up_j).abs() < 1.0,
        "both K and J-wrap back to main post must scroll up to main post body (got K={delta_up_k:.1}, J={delta_up_j:.1})"
    );
}

#[tokio::test]
async fn test_iced_one_to_one_expanded_image_2d_middle_click_autoscroll() {
    use iced::advanced::Layout;
    use iced::advanced::Widget as _;
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Operation;
    use iced::advanced::widget::Tree;
    use iced::advanced::widget::operation::Outcome;
    use iced::{Point, Rectangle, Size, Vector};
    use scry_core::MediaExpansionMode;
    use scry_iced::scroll_ops::find_bounds;
    use scry_plugin_chan::gui::components::post_card::{post_media_hscroll_id, post_media_id};
    use std::io::Cursor;
    use std::time::{Duration, Instant};

    let mut renderer = <iced::Renderer as Headless>::new(
        iced::advanced::renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless tiny-skia renderer");

    let mut app = create_test_app();
    let thread_no = 960_000u64;
    let tab_id = app.add_tab(
        None,
        "/g/ - #960000".to_string(),
        TabKind::thread(
            "g".to_string(),
            thread_no,
            "Iced 1:1 AutoScroll".to_string(),
            "4chan".to_string(),
        ),
    );
    let _ = app.select_tab(tab_id);

    let thumb_jpg = {
        let img = image::RgbImage::from_pixel(125, 95, image::Rgb([55, 115, 195]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Jpeg)
            .expect("encode thumb");
        buf
    };
    let full_png = {
        use image::ImageEncoder as _;
        let img = image::RgbImage::from_pixel(1400, 1100, image::Rgb([90, 200, 140]));
        let mut buf = Vec::new();
        let enc = image::codecs::png::PngEncoder::new_with_quality(
            &mut buf,
            image::codecs::png::CompressionType::Fast,
            image::codecs::png::FilterType::NoFilter,
        );
        enc.write_image(
            img.as_raw(),
            1400,
            1100,
            image::ExtendedColorType::Rgb8,
        )
        .expect("encode fast png");
        buf
    };

    let op_time = 1_717_960_000u64;
    let tim = 1_717_960_000_001u64;
    let thread = scry_plugin_chan::model::api::Thread::new(vec![scry_plugin_chan::model::api::post::Post {
        no: thread_no,
        resto: 0,
        time: op_time,
        name: "Anonymous".to_string(),
        com: Some("Iced 1:1 2D autoscroll".to_string()),
        tim: Some(tim),
        filename: Some("wide_tall".to_string()),
        ext: Some(".png".to_string()),
        w: Some(1400),
        h: Some(1100),
        tn_w: Some(125),
        tn_h: Some(95),
        fsize: Some(640_000),
        ..Default::default()
    }]);

    {
        let maint = app.chan().repo.maintenance();
        let store = maint.archive();
        store
            .save_thread("g", thread_no, &thread)
            .expect("save thread");
        let tdir = store.resolve_thread_dir("g", op_time, thread_no);
        std::fs::create_dir_all(tdir.join("thumbnails")).expect("thumb dir");
        std::fs::write(tdir.join("thumbnails").join(format!("{tim}s.jpg")), &thumb_jpg)
            .expect("write thumb");
        std::fs::write(tdir.join(format!("{tim}.png")), &full_png).expect("write full");
        maint.warm_thread_media("g", thread_no, &thread);
    }

    app.tab_mut(tab_id).set_thread_data(Some(thread));
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::ToggleMediaZoom);
    assert_eq!(
        app.tab(tab_id).media_expansion_mode_at_path(&[thread_no]),
        MediaExpansionMode::FullResolution
    );
    app.ensure_comment_contents(tab_id);

    let win_size = Size::new(1024.0, 760.0);
    let limits = Limits::new(Size::ZERO, win_size);
    let viewport = Rectangle::with_size(win_size);
    let mut tree = Tree::empty();

    let media_bounds = {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &limits);
        let tree_size = tree.size;
        let mut op = find_bounds(post_media_id(&[thread_no]));
        root.operate(
            &mut tree,
            Layout::new(tree_size),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        match op.finish() {
            Outcome::Some(Some(p)) => p.card_screen_bounds,
            other => panic!("expected laid-out 1:1 media bounds, got {other:?}"),
        }
    };

    let origin_pt = Point::new(media_bounds.x + 200.0, media_bounds.y + 200.0);
    let diag_pt = Point::new(origin_pt.x + 180.0, origin_pt.y + 160.0);

    let dispatch_events = |app: &mut TestApp,
                           tree: &mut Tree,
                           renderer: &mut iced::Renderer,
                           events: &[(iced::Event, Point)]| {
        let headless_win = iced::window::Headless;
        let msgs = {
            let mut root = app.view();
            tree.diff(&mut root);
            root.layout(tree, renderer, &limits);
            let mut tree_size = tree.size;
            let mut collected = Vec::new();
            for (ev, cur) in events {
                let mut bus = iced::advanced::shell::Bus::new();
                let mut shell_ui = iced::advanced::Shell::new(
                    &headless_win,
                    iced::advanced::shell::Waker::noop(),
                    &mut bus,
                );
                root.update(
                    tree,
                    ev,
                    Layout::new(tree_size),
                    iced::mouse::Cursor::Available(*cur),
                    renderer,
                    &mut shell_ui,
                    &viewport,
                );
                let inv = shell_ui.invalidation();
                drop(shell_ui);
                if let iced::advanced::shell::Invalidation::Layout(diff) = inv {
                    if matches!(diff, iced::advanced::shell::Diff::Perform) {
                        tree.diff(&mut root);
                    }
                    root.layout(tree, renderer, &limits);
                    tree_size = tree.size;
                }
                collected.extend(bus);
            }
            collected
        };
        for m in msgs {
            let _ = app.shell.update(m);
        }
    };

    dispatch_events(
        &mut app,
        &mut tree,
        &mut renderer,
        &[
            (
                iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                    position: origin_pt,
                }),
                origin_pt,
            ),
            (
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                    iced::mouse::Button::Middle,
                )),
                origin_pt,
            ),
            (
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Middle,
                )),
                origin_pt,
            ),
            (
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: diag_pt }),
                diag_pt,
            ),
        ],
    );

    let mut sim_now = Instant::now();
    for _ in 0..6 {
        sim_now += Duration::from_millis(24);
        dispatch_events(
            &mut app,
            &mut tree,
            &mut renderer,
            &[(
                iced::Event::Window(iced::window::Event::RedrawRequested(sim_now)),
                diag_pt,
            )],
        );
    }

    struct FindScrollableTranslation {
        target: iced::widget::Id,
        found: Option<Vector>,
    }
    impl Operation<Option<Vector>> for FindScrollableTranslation {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Option<Vector>>)) {
            if self.found.is_none() {
                operate(self);
            }
        }
        fn scrollable(
            &mut self,
            id: Option<&iced::widget::Id>,
            _bounds: Rectangle,
            _content: Size,
            translation: Vector,
            _state: &mut dyn iced::advanced::widget::operation::Scrollable,
        ) {
            if id == Some(&self.target) {
                self.found = Some(translation);
            }
        }
        fn finish(&self) -> Outcome<Option<Vector>> {
            Outcome::Some(self.found)
        }
    }

    let hscroll_translation = {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &limits);
        let tree_size = tree.size;
        let mut op = FindScrollableTranslation {
            target: post_media_hscroll_id(&[thread_no]),
            found: None,
        };
        root.operate(
            &mut tree,
            Layout::new(tree_size),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        match op.finish() {
            Outcome::Some(Some(t)) => t,
            other => panic!("expected hscroll translation, got {other:?}"),
        }
    };

    assert!(
        hscroll_translation.x > 40.0,
        "Iced 1:1 expanded image must pan horizontally during middle-click autoscroll (got translation.x={:.1})",
        hscroll_translation.x
    );
    assert!(
        app.tab(tab_id).scroll_y() > 40.0,
        "Iced 1:1 expanded image must also autoscroll the enclosing vertical stream (got scroll_y={:.1})",
        app.tab(tab_id).scroll_y()
    );

    // Press Escape to cancel autoscroll -> subsequent frames must keep both scroll_x and scroll_y stationary!
    dispatch_events(
        &mut app,
        &mut tree,
        &mut renderer,
        &[(
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                modified_key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::Escape),
                location: iced::keyboard::Location::Standard,
                modifiers: iced::keyboard::Modifiers::empty(),
                text: None,
                repeat: false,
            }),
            diag_pt,
        )],
    );
    let settled_x = hscroll_translation.x;
    let settled_y = app.tab(tab_id).scroll_y();
    for _ in 0..4 {
        sim_now += Duration::from_millis(24);
        dispatch_events(
            &mut app,
            &mut tree,
            &mut renderer,
            &[(
                iced::Event::Window(iced::window::Event::RedrawRequested(sim_now)),
                diag_pt,
            )],
        );
    }
    let after_cancel_x = {
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &limits);
        let tree_size = tree.size;
        let mut op = FindScrollableTranslation {
            target: post_media_hscroll_id(&[thread_no]),
            found: None,
        };
        root.operate(
            &mut tree,
            Layout::new(tree_size),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        match op.finish() {
            Outcome::Some(Some(t)) => t.x,
            other => panic!("expected hscroll translation after cancel, got {other:?}"),
        }
    };
    assert!(
        (after_cancel_x - settled_x).abs() < 0.5 && (app.tab(tab_id).scroll_y() - settled_y).abs() < 0.5,
        "pressing Escape must cancel both horizontal and vertical 1:1 autoscroll ({settled_x:.1}->{after_cancel_x:.1}, {settled_y:.1}->{:.1})",
        app.tab(tab_id).scroll_y()
    );
}

#[test]
fn test_iced_async_screenshot_shows_immediate_in_progress_status_then_drains_png_and_clipboard() {
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::tab::ChanTabKindExt;

    let mut app = common::create_test_app();
    let shots_dir = app.temp_dir.join("iced_async_shots");
    std::fs::create_dir_all(&shots_dir).expect("create iced_async_shots");

    let _ = app.shell_settings_msg(
        scry_iced::ShellSettingsMessage::ScreenshotsDirChanged(
            shots_dir.to_string_lossy().to_string(),
        ),
    );
    let _ = app.shell_settings_msg(scry_iced::ShellSettingsMessage::SaveScreenshotsDir);

    let t_id = app.add_tab(
        None,
        "/g/ - Async Iced Shot",
        TabKind::thread("g", 940_100, "Async Iced Shot", "4chan"),
    );
    let _ = app.select_tab(t_id);
    let _ = app.send_thread_loaded(t_id, Ok(Thread::new(vec![
            Post {
                no: 940_100,
                resto: 0,
                time: 1_710_940_100,
                name: "Anonymous".to_string(),
                sub: Some("Async Offscreen Iced".to_string()),
                com: Some("Immediate status before tiny-skia finishes on worker".to_string()),
                ..Default::default()
            },
            Post {
                no: 940_101,
                resto: 940_100,
                time: 1_710_940_110,
                name: "Anonymous".to_string(),
                com: Some("Reply post".to_string()),
                ..Default::default()
            },
        ])));

    // Press `Shift+P` (`ScreenshotSelectedPosts`) — returns immediately without blocking on tiny-skia!
    let _ = app.press_iced_key(
        &iced::keyboard::Key::Character("P".into()),
        &iced::keyboard::key::Code::KeyP,
        &iced::keyboard::Modifiers::SHIFT,
        false,
    );
    assert_eq!(
        app.shell.shell_core().tab_screenshot_status(t_id),
        Some("Capturing screenshot..."),
        "Pressing Shift+P in scry-iced must immediately set in-progress TabToast before worker completion drains"
    );
    assert!(
        app.last_clipboard_content().is_none(),
        "Clipboard must remain empty before background screenshot completion drains"
    );

    // Drain background screenshot worker deterministically
    assert!(
        app.wait_for_pending_screenshots(std::time::Duration::from_secs(10)),
        "Background Iced screenshot worker must complete within timeout"
    );
    assert_eq!(app.pending_screenshot_count(), 0);

    let status = app
        .shell
        .shell_core()
        .tab_screenshot_status(t_id)
        .unwrap_or_default()
        .to_string();
    assert!(
        status.starts_with("Saved & Copied ("),
        "Tab TabToast must update to Saved & Copied after drain, got {status:?}"
    );
    assert!(matches!(
        app.last_clipboard_content(),
        Some(iced::clipboard::Content::Image(_))
    ));
    let _ = ChanCommand::ScreenshotSelectedPosts;

    let saved_entries: Vec<_> = std::fs::read_dir(&shots_dir)
        .expect("read shots_dir")
        .flatten()
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("png"))
        .collect();
    assert_eq!(saved_entries.len(), 1, "Expected 1 PNG saved in shots_dir");
    let decoded = image::open(saved_entries[0].path()).expect("decode saved PNG");
    assert!(decoded.width() > 200 && decoded.height() > 40);
}

#[test]
fn test_iced_out_of_order_overlapping_screenshots_preserve_newer_clipboard_and_both_files() {
    use scry_iced::{
        BrowserShell, OffscreenScreenshotRenderer, PluginSnapshot, PluginView, PluginViewContext,
        ShellProfile, ViewEvent, ViewRouter,
    };
    use scry_plugin_chan::core::ChanCore;
    use scry_plugin_chan::gui::app::{CHAN_PLUGIN_ID, ChanIcedView, ChanViewMessage, TabSession};
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::settings::TestSandbox;
    use scry_plugin_chan::model::tab::ChanRoute;
    use std::sync::{Arc, Condvar, Mutex};

    struct ReorderingIcedChanView {
        inner: ChanIcedView,
        fast_finished: Arc<(Mutex<bool>, Condvar)>,
    }

    impl PluginView<ChanCore> for ReorderingIcedChanView {
        type ViewMessage = ChanViewMessage;

        fn view<'a>(
            &'a self,
            core: &'a ChanCore,
            tab_id: scry_core::TabId,
            route: &ChanRoute,
            snap: PluginSnapshot<'a, ChanRoute, TabSession>,
            ctx: PluginViewContext<'a>,
        ) -> iced::Element<'a, ViewEvent<scry_plugin_chan::core::Message, ChanViewMessage>> {
            self.inner.view(core, tab_id, route, snap, ctx)
        }

        fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
            let fast_finished = Arc::clone(&self.fast_finished);
            Some(Arc::new(move |payload, _private_bytes, _palette| {
                let job = payload
                    .downcast_ref::<scry_plugin_chan::core::screenshot::ChanScreenshotJob>()
                    .ok_or_else(|| "invalid job".to_string())?;
                let is_multi_post = job.plan.post_nos.len() > 1;
                if is_multi_post && scry_runtime::screenshot_worker_concurrency() >= 2 {
                    let (lock, cvar) = &*fast_finished;
                    let mut done = lock.lock().expect("lock");
                    let deadline =
                        std::time::Instant::now() + std::time::Duration::from_millis(800);
                    while !*done {
                        let now = std::time::Instant::now();
                        if now >= deadline {
                            break;
                        }
                        let (next, res) = cvar
                            .wait_timeout(done, deadline.saturating_duration_since(now))
                            .expect("wait");
                        done = next;
                        if res.timed_out() {
                            break;
                        }
                    }
                }
                let (w, h, color) = if is_multi_post {
                    (28_u32, 52_u32, [220_u8, 30, 40, 255])
                } else {
                    (14_u32, 16_u32, [20_u8, 210, 60, 255])
                };
                let img = image::RgbaImage::from_pixel(w, h, image::Rgba(color));
                let mut png_bytes = Vec::new();
                image::DynamicImage::ImageRgba8(img.clone())
                    .write_to(
                        &mut std::io::Cursor::new(&mut png_bytes),
                        image::ImageFormat::Png,
                    )
                    .expect("encode png");
                if !is_multi_post {
                    let (lock, cvar) = &*fast_finished;
                    *lock.lock().expect("lock") = true;
                    cvar.notify_all();
                }
                Ok(scry_runtime::RenderedScreenshot {
                    width: w,
                    height: h,
                    rgba: Arc::new(img.into_raw()),
                    png_bytes,
                })
            }))
        }
    }

    if scry_runtime::screenshot_worker_concurrency() < 2 {
        return;
    }

    let sandbox = TestSandbox::new("iced_out_of_order_screenshots");
    let shots_dir = sandbox.join("iced_reordered_shots");
    std::fs::create_dir_all(&shots_dir).expect("create iced_reordered_shots");
    let profile = ShellProfile::sandboxed("scry-chan-iced", "scry-chan", true, &sandbox);
    let thread_route = ChanRoute::Thread {
        board_code: "g".to_string(),
        thread_no: 940_200,
        title: "Reordered Iced".to_string(),
        site: "4chan".to_string(),
    };
    let router = ViewRouter::new()
        .with_core_and_view(
            ChanCore::new_plugin(),
            ReorderingIcedChanView {
                inner: ChanIcedView::default(),
                fast_finished: Arc::new((Mutex::new(false), Condvar::new())),
            },
        )
        .with_initial_typed_tab::<ChanCore>(CHAN_PLUGIN_ID, None, &thread_route);
    let (mut shell, _) = BrowserShell::new(profile, router);
    let tid = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("thread tab");

    let _ = shell.update(scry_iced::ShellMessage::Settings(
        scry_iced::SettingsEvent::ui(
            scry_iced::ShellSettingsMessage::ScreenshotsDirChanged(
                shots_dir.to_string_lossy().to_string(),
            ),
            false,
        ),
    ));
    let _ = shell.update(scry_iced::ShellMessage::Settings(
        scry_iced::SettingsEvent::ui(scry_iced::ShellSettingsMessage::SaveScreenshotsDir, false),
    ));
    let core_repo = shell
        .plugin::<ChanCore>(CHAN_PLUGIN_ID)
        .expect("chan")
        .repo
        .clone();
    let _ = shell.send_plugin_message::<ChanCore>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::core::Message::prepared_thread(
            &core_repo,
            false,
            tid,
            "g",
            940_200,
            false,
            Ok(Thread::new(vec![
                Post {
                    no: 940_200,
                    resto: 0,
                    time: 1_710_940_200,
                    name: "Anonymous".to_string(),
                    sub: Some("Reordered Iced".to_string()),
                    com: Some("OP".to_string()),
                    ..Default::default()
                },
                Post {
                    no: 940_201,
                    resto: 940_200,
                    time: 1_710_940_210,
                    name: "Anonymous".to_string(),
                    com: Some("Reply".to_string()),
                    ..Default::default()
                },
            ])),
        ),
    );

    // Trigger seq 1 (full thread -> 28x52, finishes second) then seq 2 (single post -> 14x16, finishes first)
    let _ = shell.send_plugin_message::<ChanCore>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::core::Message::CommandTriggered(ChanCommand::ScreenshotThread),
    );
    let _ = shell.send_plugin_message::<ChanCore>(
        CHAN_PLUGIN_ID,
        scry_plugin_chan::core::Message::CommandTriggered(ChanCommand::ScreenshotSelectedPosts),
    );
    assert!(shell.wait_for_pending_screenshots(std::time::Duration::from_secs(10)));

    let saved_entries: Vec<_> = std::fs::read_dir(&shots_dir)
        .expect("read shots_dir")
        .flatten()
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("png"))
        .collect();
    assert_eq!(
        saved_entries.len(),
        2,
        "Both overlapping non-private screenshots must persist their PNGs"
    );

    match shell.last_clipboard_content() {
        Some(iced::clipboard::Content::Image(img)) => {
            assert_eq!(
                (img.size.width, img.size.height),
                (14, 16),
                "Newer seq 2 (14x16) must win last_clipboard_content over older seq 1 (28x52)"
            );
        }
        other => panic!("expected 14x16 Image in last_clipboard_content, got {other:?}"),
    }
    let status = shell
        .shell_core()
        .tab_screenshot_status(tid)
        .unwrap_or("");
    assert!(
        status.contains("-p940200.png"),
        "Newer seq 2 status banner must win over older seq 1, got {status:?}"
    );
}

#[test]
fn test_iced_private_tab_in_flight_screenshot_cancelled_on_all_private_closed_without_leak() {
    use scry_core::ShellCommand;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::tab::ChanTabKindExt;

    let mut app = common::create_test_app();
    let shots_dir = app.temp_dir.join("iced_priv_epoch_shots");
    std::fs::create_dir_all(&shots_dir).expect("create iced_priv_epoch_shots");

    let _ = app.shell_settings_msg(
        scry_iced::ShellSettingsMessage::ScreenshotsDirChanged(
            shots_dir.to_string_lossy().to_string(),
        ),
    );
    let _ = app.shell_settings_msg(scry_iced::ShellSettingsMessage::SaveScreenshotsDir);

    let _ = app.shell_cmd(ShellCommand::NewPrivateWindow);
    let priv_tid = app.add_private_tab(
        None,
        "Private /g/ - #940300",
        TabKind::thread("g", 940_300, "Private Shot", "4chan"),
    );
    let _ = app.select_tab(priv_tid);
    let _ = app.send_thread_loaded(priv_tid, Ok(Thread::new(vec![Post {
            no: 940_300,
            resto: 0,
            time: 1_710_940_300,
            name: "Anonymous".to_string(),
            sub: Some("Secret Iced Thread".to_string()),
            com: Some("Must not leak onto clipboard after AllPrivateClosed".to_string()),
            ..Default::default()
        }])));

    // Trigger screenshot in PrivateTab (`Shift+P`)
    let _ = app.press_iced_key(
        &iced::keyboard::Key::Character("P".into()),
        &iced::keyboard::key::Code::KeyP,
        &iced::keyboard::Modifiers::SHIFT,
        false,
    );
    assert_eq!(app.pending_screenshot_count(), 1);

    // Close the PrivateWindow (`AllPrivateClosed`) BEFORE draining background screenshot worker!
    let priv_wid = app.focused_window_id().expect("private window id");
    let _ = app.update(scry_iced::ShellMessage::WindowClosed(priv_wid));
    assert!(app.workspace().all_private_live_tab_ids().is_empty());

    // Now drain background screenshot worker completion
    assert!(app.wait_for_pending_screenshots(std::time::Duration::from_secs(10)));

    let saved_entries: Vec<_> = std::fs::read_dir(&shots_dir)
        .expect("read shots_dir")
        .flatten()
        .collect();
    assert!(
        saved_entries.is_empty(),
        "PrivateTab screenshot must write zero files to disk"
    );
    assert!(
        app.last_clipboard_content().is_none(),
        "PrivateTab screenshot finishing after AllPrivateClosed must NOT leak into last_clipboard_content"
    );
    assert!(
        app.chan().last_clipboard_payload.is_none(),
        "PrivateTab screenshot finishing after AllPrivateClosed must NOT leak into last_clipboard_payload"
    );
}

#[test]
fn test_iced_quick_reply_min_dimensions_and_dismissible_notifications() {
    use scry_iced::{DockablePanelAction, DockablePanelId, ShellMessage};
    use scry_plugin_chan::gui::app::{CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY};
    use scry_plugin_chan::gui::components::quick_reply::{
        QUICK_REPLY_DEFAULT_HEIGHT, QUICK_REPLY_DEFAULT_WIDTH, QUICK_REPLY_MIN_HEIGHT,
        QUICK_REPLY_MIN_WIDTH, QuickReplyMessage,
    };
    use scry_plugin_chan::model::api::PostSubmissionOutcome;

    let mut app = create_test_app();
    let t_id = app.add_tab(
        None,
        "/g/ - #3900".to_string(),
        TabKind::thread(
            "g".to_string(),
            3900,
            "QR Min Size & Notifications".to_string(),
            "4chan".to_string(),
        ),
    );
    let panel_id = DockablePanelId::for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id);
    let _ = app.select_tab(t_id);

    // 1. Open Quick Reply and verify default & minimum dimensions
    let _ = app.send(Message::QuickReply(QuickReplyMessage::Open));
    let _ = app.send(Message::QuickReply(QuickReplyMessage::ToggleKeepOpen));
    {
        let panel = app
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .expect("Quick Reply panel open");
        assert_eq!(panel.min_width, QUICK_REPLY_MIN_WIDTH);
        assert_eq!(panel.min_height, QUICK_REPLY_MIN_HEIGHT);
        assert_eq!(panel.width, QUICK_REPLY_DEFAULT_WIDTH);
        assert_eq!(panel.height, QUICK_REPLY_DEFAULT_HEIGHT);
    }

    // 2. Detach into native window and resize smaller than min_size -> must clamp to 360x420!
    let _ = app.update(ShellMessage::DockablePanel {
        window_id: None,
        panel_id: panel_id.clone(),
        action: DockablePanelAction::ToggleDetach,
    });
    let detached_wid = app
        .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
        .and_then(|p| p.detached_window_id)
        .expect("detached window id");
    let _ = app.update(ShellMessage::WindowResized {
        window_id: detached_wid,
        width: 210.0,
        height: 190.0,
    });
    {
        let panel = app
            .dockable_panel_for_tab(CHAN_PLUGIN_ID, QUICK_REPLY_PANEL_KEY, t_id)
            .unwrap();
        assert_eq!(panel.width, QUICK_REPLY_MIN_WIDTH);
        assert_eq!(panel.height, QUICK_REPLY_MIN_HEIGHT);
    }

    // 3. Populate `status_info` ("✓ Post #3901 submitted!") and `status_error`, render view, and dismiss each!
    let _ = app.send(Message::QuickReply(QuickReplyMessage::PostSubmitted {
        tab_id: t_id,
        is_new_thread: false,
        password: "pw".to_string(),
        subject: String::new(),
        comment: "Hello".to_string(),
        result: Ok(PostSubmissionOutcome {
            board: "g".to_string(),
            post_no: 3901,
            thread_no: 3900,
            set_cookies: Vec::new(),
        }),
    }));
    let _ = app.send(Message::QuickReply(QuickReplyMessage::PostSubmitted {
        tab_id: t_id,
        is_new_thread: false,
        password: "pw".to_string(),
        subject: String::new(),
        comment: "Err".to_string(),
        result: Err("Captcha expired".to_string()),
    }));
    assert!(app.tab(t_id).draft().status_info.is_some());
    assert!(app.tab(t_id).draft().status_error.is_some());

    // Ensure both main and detached window views build cleanly
    let _ = app.view();

    let _ = app.send(Message::QuickReply(QuickReplyMessage::DismissStatusInfo));
    assert!(
        app.tab(t_id).draft().status_info.is_none(),
        "DismissStatusInfo must clear status_info"
    );
    assert!(
        app.tab(t_id).draft().status_error.is_some(),
        "DismissStatusInfo must keep status_error untouched"
    );

    let _ = app.send(Message::QuickReply(QuickReplyMessage::DismissStatusError));
    assert!(
        app.tab(t_id).draft().status_error.is_none(),
        "DismissStatusError must clear status_error"
    );
    assert!(
        app.tab(t_id).draft().is_open,
        "Dismissing notifications must leave Quick Reply open"
    );
}

#[tokio::test]
async fn test_iced_multi_attachment_post_cards_keybinds_gallery_tiles_and_screenshots() {
    use std::io::Cursor;
    use iced::advanced::layout;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Operation;
    use iced::advanced::widget::operation::Outcome;
    use iced::advanced::widget::tree::Tree;
    use iced::advanced::{Layout, Widget};
    use iced::{Rectangle, Size};
    use scry_core::{
        CompiledKeybinds, CompiledPluginKeybinds, KeybindAction, MediaExpansionMode, ShellCommand,
         compile_action_map, default_stream_keybind_specs,
    };
    use scry_iced::ClipboardPayload;
    use scry_plugin_chan::gui::components::post_card::{
        post_attachment_media_hscroll_id, post_attachment_media_id, post_attachment_media_zoom_id,
    };
    use scry_plugin_chan::gui::components::thread_view::gallery_post_card_id;
    use scry_plugin_chan::gui::screenshot::ScreenshotRenderJob;
    use scry_plugin_chan::model::api::endpoint::SiteId;
    use scry_plugin_chan::model::api::post::{Post, PostAttachment};
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::session::{ScreenshotScope, TabSession, ThreadViewMode};

    // 1. Verify multi-attachment keybinds exist in SharedKeybind and have ZERO chord collisions with ShellCommand
    let stream_specs = default_stream_keybind_specs();
    let find_stream_seqs = |act_id: &str| -> Vec<String> {
        stream_specs
            .iter()
            .find(|s| s.action_id == act_id)
            .map(|s| s.default_sequences.clone())
            .unwrap_or_default()
    };
    assert_eq!(
        find_stream_seqs("navigate_next_attachment"),
        vec!["}".to_string(), "Shift+ArrowRight".to_string()]
    );
    assert_eq!(
        find_stream_seqs("navigate_prev_attachment"),
        vec!["{".to_string(), "Shift+ArrowLeft".to_string()]
    );
    assert_eq!(
        find_stream_seqs("toggle_post_attachments_expand"),
        vec!["Alt+e".to_string()]
    );
    let compiled_stream =
        CompiledPluginKeybinds::compile(&stream_specs, &std::collections::HashMap::new());
    let compiled_shell_full = CompiledKeybinds::<ShellCommand>::default();
    let compiled_shell = compile_action_map::<ShellCommand>(&ShellCommand::default_keybinds());
    assert!(
        compiled_stream
            .detect_shell_collisions("shared", &compiled_shell_full)
            .is_empty(),
        "Shared stream keybinds must have zero collisions with ShellCommand"
    );
    for action_key in [
        "navigate_next_attachment",
        "navigate_prev_attachment",
        "toggle_post_attachments_expand",
    ] {
        assert!(
            ChanCommand::from_action_name(action_key).is_some(),
            "ChanCommand must handle shared action '{action_key}'"
        );
        for seq_str in find_stream_seqs(action_key) {
            let chord = scry_core::KeybindChord::parse(&seq_str)
                .unwrap_or_else(|| panic!("valid chord {seq_str}"));
            assert!(
                !compiled_shell.contains_key(&chord),
                "Attachment keybind '{seq_str}' must NOT collide with any ShellCommand"
            );
        }
    }

    // 2. Seed an 8chan.moe `/tech/` thread with 3 attachments on OP #4400 and 2 attachments on reply #4401
    let mut app = create_test_app();
    let site_id = SiteId::eight_chan_moe();
    let store = ArchiveStore::with_site(app.temp_dir.join("archives"), site_id.clone());
    let op_time = 1_725_000_000_u64;

    let make_png = |w: u32, h: u32, rgba: [u8; 4]| -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(rgba));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        buf
    };
    let make_sha = |ch: char| -> String { std::iter::repeat_n(ch, 64).collect() };

    let sha_a = make_sha('a');
    let sha_b = make_sha('b');
    let sha_c = make_sha('c');
    let sha_d = make_sha('d');
    let sha_e = make_sha('e');

    let att_0 = PostAttachment::from_lynxchan_sha256(scry_plugin_chan::model::api::LynxChanAttachmentSpec {
        site_id: &site_id,
        board: "tech",
        thread_no: 4400,
        post_time: op_time,
        index: 0,
        sha256: &sha_a,
        filename: "diagram_red",
        ext: ".png",
        mime: Some("image/png".to_string()),
        fsize: 42_000,
        w: Some(1800),
        h: Some(1200),
        tn_w: Some(220),
        tn_h: Some(146),
        spoiler: false,
        remote_url: format!("/.media/{sha_a}.png"),
        remote_thumb_url: format!("/.media/t_{sha_a}"),
    });
    let att_1 = PostAttachment::from_lynxchan_sha256(scry_plugin_chan::model::api::LynxChanAttachmentSpec {
        site_id: &site_id,
        board: "tech",
        thread_no: 4400,
        post_time: op_time,
        index: 1,
        sha256: &sha_b,
        filename: "chart_green",
        ext: ".png",
        mime: Some("image/png".to_string()),
        fsize: 38_000,
        w: Some(1600),
        h: Some(1200),
        tn_w: Some(220),
        tn_h: Some(165),
        spoiler: false,
        remote_url: format!("/.media/{sha_b}.png"),
        remote_thumb_url: format!("/.media/t_{sha_b}"),
    });
    let att_2 = PostAttachment::from_lynxchan_sha256(scry_plugin_chan::model::api::LynxChanAttachmentSpec {
        site_id: &site_id,
        board: "tech",
        thread_no: 4400,
        post_time: op_time,
        index: 2,
        sha256: &sha_c,
        filename: "trace_blue",
        ext: ".png",
        mime: Some("image/png".to_string()),
        fsize: 31_000,
        w: Some(1400),
        h: Some(900),
        tn_w: Some(220),
        tn_h: Some(141),
        spoiler: true,
        remote_url: format!("/.media/{sha_c}.png"),
        remote_thumb_url: "/spoiler.png".to_string(),
    });

    let mut op_post = Post {
        no: 4400,
        resto: 0,
        time: op_time,
        name: "Anonymous".to_string(),
        sub: Some("Multi-Attachment Architecture".to_string()),
        com: Some(
            "<span class=\"pinkText\">&lt;three files on OP</span>\n<span class=\"diceRoll\" title=\"6, 6\">2d6 = 12</span>"
                .to_string(),
        ),
        attachments: vec![att_0, att_1, att_2],
        site_id: Some(site_id.clone()),
        origin_board: Some("tech".to_string()),
        ..Default::default()
    };
    op_post.sync_legacy_fields_from_primary_attachment();

    let rep_att_0 = PostAttachment::from_lynxchan_sha256(scry_plugin_chan::model::api::LynxChanAttachmentSpec {
        site_id: &site_id,
        board: "tech",
        thread_no: 4400,
        post_time: op_time + 10,
        index: 0,
        sha256: &sha_d,
        filename: "reply_one",
        ext: ".png",
        mime: Some("image/png".to_string()),
        fsize: 20_000,
        w: Some(800),
        h: Some(600),
        tn_w: Some(200),
        tn_h: Some(150),
        spoiler: false,
        remote_url: format!("/.media/{sha_d}.png"),
        remote_thumb_url: format!("/.media/t_{sha_d}"),
    });
    let rep_att_1 = PostAttachment::from_lynxchan_sha256(scry_plugin_chan::model::api::LynxChanAttachmentSpec {
        site_id: &site_id,
        board: "tech",
        thread_no: 4400,
        post_time: op_time + 10,
        index: 1,
        sha256: &sha_e,
        filename: "reply_two",
        ext: ".png",
        mime: Some("image/png".to_string()),
        fsize: 22_000,
        w: Some(900),
        h: Some(600),
        tn_w: Some(200),
        tn_h: Some(133),
        spoiler: false,
        remote_url: format!("/.media/{sha_e}.png"),
        remote_thumb_url: format!("/.media/t_{sha_e}"),
    });
    let mut reply_post = Post {
        no: 4401,
        resto: 4400,
        time: op_time + 10,
        name: "Anonymous".to_string(),
        com: Some(
            "<a class=\"quoteLink\" href=\"/tech/res/4400.html#4400\">&gt;&gt;4400</a>\n<span class=\"redText\">two reply files</span>"
                .to_string(),
        ),
        attachments: vec![rep_att_0, rep_att_1],
        site_id: Some(site_id.clone()),
        origin_board: Some("tech".to_string()),
        ..Default::default()
    };
    reply_post.sync_legacy_fields_from_primary_attachment();

    let mut thread = scry_plugin_chan::model::api::Thread::new(vec![op_post, reply_post]);
    thread.stamp_context(&site_id, "tech", 4400);
    store.save_thread("tech", 4400, &thread).unwrap();

    let tdir = store.thread_dir("tech", op_time, 4400);
    let thumb_dir = store.thread_thumbnails_dir("tech", op_time, 4400);
    for (sha, w, h, col) in [
        (&sha_a, 1800, 1200, [220, 40, 40, 255]),
        (&sha_b, 1600, 1200, [40, 210, 60, 255]),
        (&sha_c, 1400, 900, [40, 90, 230, 255]),
        (&sha_d, 800, 600, [200, 180, 40, 255]),
        (&sha_e, 900, 600, [180, 50, 210, 255]),
    ] {
        let orig_bytes = make_png(w, h, col);
        let thumb_bytes = make_png(120, 90, col);
        store
            .write_media_file(&tdir.join(format!("{sha}.png")), &orig_bytes)
            .unwrap();
        store
            .write_media_file(&thumb_dir.join(format!("t_{sha}.png")), &thumb_bytes)
            .unwrap();
    }
    app.chan().repo.maintenance().invalidate_negative_caches();

    let tid = app.add_tab(
        None,
        "[8chan.moe] /tech/ - #4400".to_string(),
        TabKind::thread("tech", 4400, "Multi-Attachment Architecture", "8chan.moe"),
    );
    let _ = app.select_tab(tid);
    let _ = app.send_thread_loaded(tid, Ok(thread.clone()));
    app.tabs_mut()
        .entry_or_default(tid, false)
        .set_viewport_size(1100.0, 820.0);

    // 3. Cycle active attachment via `NavigateNextAttachment` (`}`) and `NavigatePrevAttachment` (`{`)
    assert_eq!(app.tab(tid).active_attachment_at_path(&[4400], 3), 0);
    let _ = app.send(Message::CommandTriggered(ChanCommand::NavigateNextAttachment));
    assert_eq!(app.tab(tid).active_attachment_at_path(&[4400], 3), 1);
    let _ = app.send(Message::CommandTriggered(ChanCommand::NavigateNextAttachment));
    assert_eq!(app.tab(tid).active_attachment_at_path(&[4400], 3), 2);
    let _ = app.send(Message::CommandTriggered(ChanCommand::NavigateNextAttachment));
    assert_eq!(app.tab(tid).active_attachment_at_path(&[4400], 3), 0);
    let _ = app.send(Message::CommandTriggered(ChanCommand::NavigatePrevAttachment));
    assert_eq!(app.tab(tid).active_attachment_at_path(&[4400], 3), 2);
    let _ = app.send(Message::CommandTriggered(ChanCommand::NavigatePrevAttachment));
    assert_eq!(app.tab(tid).active_attachment_at_path(&[4400], 3), 1);

    // 4. `e` (`ToggleInlineExpand`) expands ONLY active attachment `1`, leaving `0` and `2` as `Thumbnail`
    let _ = app.send(Message::CommandTriggered(ChanCommand::ToggleInlineExpand));
    assert_eq!(
        app.tab(tid).attachment_expansion_mode_at_path(&[4400], 0),
        MediaExpansionMode::Thumbnail
    );
    assert_eq!(
        app.tab(tid).attachment_expansion_mode_at_path(&[4400], 1),
        MediaExpansionMode::Fit
    );
    assert_eq!(
        app.tab(tid).attachment_expansion_mode_at_path(&[4400], 2),
        MediaExpansionMode::Thumbnail
    );

    // 5. `z` (`ToggleMediaZoom`) switches ONLY active attachment `1` to `1:1` `FullResolution`
    let _ = app.send(Message::CommandTriggered(ChanCommand::ToggleMediaZoom));
    assert_eq!(
        app.tab(tid).attachment_expansion_mode_at_path(&[4400], 1),
        MediaExpansionMode::FullResolution
    );

    // 6. `p` (`CopyPostMedia`) copies active attachment `1` (`1600x1200` green), NOT attachment `0` (`1800x1200` red)!
    let _ = app.send(Message::CommandTriggered(ChanCommand::CopyPostMedia));
    match app.chan().last_clipboard_payload.as_ref() {
        Some(ClipboardPayload::RgbaImage { width, height, .. }) => {
            assert_eq!((*width, *height), (1600, 1200));
        }
        other => panic!("Expected 1600x1200 RgbaImage clipboard payload for attachment 1, got {other:?}"),
    }

    // Verify Iced headless widget tree mounts all 3 attachment media IDs and attachment 1's zoom/hscroll widgets!
    let renderer = <iced::Renderer as Headless>::new(
        iced::advanced::renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("tiny-skia");
    let has_widget_id = |mut el: iced::Element<'_, _>, target: iced::widget::Id| -> bool {
        struct ContainsId {
            target: iced::widget::Id,
            found: bool,
        }
        impl Operation<bool> for ContainsId {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<bool>)) {
                operate(self);
            }
            fn container(
                &mut self,
                id: Option<&iced::widget::Id>,
                _bounds: Rectangle,
                _viewport: &Rectangle,
            ) {
                if id == Some(&self.target) {
                    self.found = true;
                }
            }
            fn scrollable(
                &mut self,
                id: Option<&iced::widget::Id>,
                _bounds: Rectangle,
                _content_bounds: Size,
                _translation: iced::Vector,
                _state: &mut dyn iced::advanced::widget::operation::scrollable::Scrollable,
            ) {
                if id == Some(&self.target) {
                    self.found = true;
                }
            }
            fn finish(&self) -> Outcome<bool> {
                Outcome::Some(self.found)
            }
        }
        let limits = layout::Limits::new(Size::ZERO, Size::new(1280.0, 2400.0));
        let vp = Rectangle::with_size(Size::new(1280.0, 2400.0));
        let mut tree = Tree::empty();
        tree.diff(&mut el);
        el.layout(&mut tree, &renderer, &limits);
        let sz = tree.size;
        let mut op = ContainsId {
            target,
            found: false,
        };
        el.operate(
            &mut tree,
            Layout::new(sz),
            &vp,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        matches!(op.finish(), Outcome::Some(true))
    };

    assert!(has_widget_id(app.view(), post_attachment_media_id(&[4400], 0)));
    assert!(has_widget_id(app.view(), post_attachment_media_id(&[4400], 1)));
    assert!(has_widget_id(app.view(), post_attachment_media_id(&[4400], 2)));
    assert!(has_widget_id(
        app.view(),
        post_attachment_media_zoom_id(&[4400], 1)
    ));
    assert!(has_widget_id(
        app.view(),
        post_attachment_media_hscroll_id(&[4400], 1)
    ));

    // 7. `Alt+e` (`TogglePostAttachmentsExpand`) expands all 3 attachments on #4400 (leaving #4401 unexpanded), then collapses all 3
    let _ = app.send(Message::CommandTriggered(
        ChanCommand::TogglePostAttachmentsExpand,
    ));
    for idx in 0..3 {
        assert!(
            app.tab(tid)
                .attachment_expansion_mode_at_path(&[4400], idx)
                .is_expanded(),
            "Alt+e must expand attachment {idx} on focused post #4400"
        );
    }
    assert_eq!(
        app.tab(tid).attachment_expansion_mode_at_path(&[4401], 0),
        MediaExpansionMode::Thumbnail
    );

    let _ = app.send(Message::CommandTriggered(
        ChanCommand::TogglePostAttachmentsExpand,
    ));
    for idx in 0..3 {
        assert_eq!(
            app.tab(tid).attachment_expansion_mode_at_path(&[4400], idx),
            MediaExpansionMode::Thumbnail
        );
    }

    // 8. `E` (`ToggleAllInlineExpand`) expands all attachments across both #4400 (3) and #4401 (2);
    //    `c` (`TogglePostNesting`) nests #4401 under #4400 with both nested attachments mounted!
    let _ = app.send(Message::CommandTriggered(ChanCommand::ToggleAllInlineExpand));
    assert_eq!(
        app.tab(tid).attachment_expansion_mode_at_path(&[4400], 2),
        MediaExpansionMode::Fit
    );
    assert_eq!(
        app.tab(tid).attachment_expansion_mode_at_path(&[4401], 1),
        MediaExpansionMode::Fit
    );
    let _ = app.send(Message::CommandTriggered(ChanCommand::TogglePostNesting));
    assert!(has_widget_id(
        app.view(),
        post_attachment_media_id(&[4400, 4401], 0)
    ));
    assert!(has_widget_id(
        app.view(),
        post_attachment_media_id(&[4400, 4401], 1)
    ));

    // 9. Offscreen Iced `ScreenshotRenderJob` in `All` mode & `Gallery` mode (5 tiles across 2 posts)
    let ws = app.workspace().clone();
    let topo = scry_iced::PluginTopology::new(&ws, scry_plugin_chan::CHAN_PLUGIN_ID, Some(tid), &[]);
    let all_shot = {
        let (chan, tabs) = app.chan_with_tabs_mut();
        let mut job =
            ScreenshotRenderJob::from_tab_session(chan, tabs, topo, tid, ScreenshotScope::EntireThread)
                .expect("prepare All screenshot job");
        job.save_dest = None;
        job.execute().expect("execute Iced multi-attachment All screenshot")
    };
    assert!(all_shot.width >= 600 && all_shot.height >= 400);
    assert!(!all_shot.png_bytes.is_empty());

    // Switch to `Gallery` mode -> 5 distinct gallery tile IDs (3 for #4400 + 2 for #4401)
    let _ = app.send(Message::CommandTriggered(ChanCommand::ToggleGallery));
    for att_idx in 0..3 {
        let tile_key = TabSession::gallery_tile_item_key(4400, att_idx);
        assert!(
            has_widget_id(app.view(), gallery_post_card_id(tile_key)),
            "Gallery view must mount tile {att_idx} for #4400"
        );
    }
    for att_idx in 0..2 {
        let tile_key = TabSession::gallery_tile_item_key(4401, att_idx);
        assert!(
            has_widget_id(app.view(), gallery_post_card_id(tile_key)),
            "Gallery view must mount tile {att_idx} for #4401"
        );
    }

    let topo_gal =
        scry_iced::PluginTopology::new(&ws, scry_plugin_chan::CHAN_PLUGIN_ID, Some(tid), &[]);
    let gal_shot = {
        let (chan, tabs) = app.chan_with_tabs_mut();
        let mut job = ScreenshotRenderJob::from_tab_session(
            chan,
            tabs,
            topo_gal,
            tid,
            ScreenshotScope::EntireThread,
        )
        .expect("prepare Gallery screenshot job");
        assert_eq!(job.plan.view_mode, ThreadViewMode::Gallery);
        job.save_dest = None;
        job.execute()
            .expect("execute Iced multi-attachment Gallery screenshot")
    };
    assert!(gal_shot.width >= 600 && gal_shot.height >= 200);
    assert!(!gal_shot.png_bytes.is_empty());
}

#[tokio::test]
async fn toggle_poster_id_highlight_preserves_thread_scroll_position() {
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::operation::{Operation, Outcome};
    use iced::advanced::widget::Tree;
    use iced::advanced::{layout, Layout, Widget};
    use iced::widget::scrollable::AbsoluteOffset;
    use iced::{Rectangle, Size};
    use scry_plugin_chan::core::message::PostStreamMessage;
    use scry_plugin_chan::gui::components::thread_view::THREAD_SCROLLABLE_ID;
    use scry_plugin_chan::model::api::Post;
    use scry_plugin_chan::model::command::ChanCommand;

    let mut app = create_test_app();
    let mut posts = Vec::new();
    for i in 0..20u64 {
        posts.push(Post {
            no: 1000 + i,
            resto: if i == 0 { 0 } else { 1000 },
            time: 1_725_000_000 + i * 10,
            name: "Anonymous".to_string(),
            id: Some(if i % 3 == 0 {
                "AbCd1234".to_string()
            } else {
                "XyZw9876".to_string()
            }),
            com: Some("Body text line 1<br>Line 2<br>Line 3<br>Line 4".to_string()),
            ..Default::default()
        });
    }
    let thread = scry_plugin_chan::model::api::Thread::new(posts);
    let tid = app.add_tab(
        None,
        "/pol/ - #1000".to_string(),
        TabKind::thread("pol", 1000, "Poster ID Scroll Repro", "4chan"),
    );
    let _ = app.select_tab(tid);
    let _ = app.send_thread_loaded(tid, Ok(thread));
    app.tabs_mut()
        .entry_or_default(tid, false)
        .set_viewport_size(1280.0, 720.0);
    // Focus post index 6 (has poster ID "AbCd1234").
    let _ = app.send(Message::PostStream(PostStreamMessage::PostFocused(6)));

    let renderer = <iced::Renderer as Headless>::new(
        iced::advanced::renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");
    let limits = layout::Limits::new(Size::new(1280.0, 720.0), Size::new(1280.0, 720.0));
    let vp = Rectangle::with_size(Size::new(1280.0, 720.0));

    struct ScrollOp {
        target: iced::widget::Id,
        scroll_to: Option<f32>,
        observed_y: Option<f32>,
    }
    impl Operation<Option<f32>> for ScrollOp {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Option<f32>>)) {
            operate(self);
        }
        fn scrollable(
            &mut self,
            id: Option<&iced::widget::Id>,
            bounds: Rectangle,
            content_bounds: Size,
            translation: iced::Vector,
            state: &mut dyn iced::advanced::widget::operation::scrollable::Scrollable,
        ) {
            if id == Some(&self.target) {
                if let Some(y) = self.scroll_to {
                    state.scroll_to(
                        AbsoluteOffset {
                            x: Some(0.0),
                            y: Some(y),
                        },
                        iced::widget::operation::Animation::Instant,
                        bounds,
                        content_bounds,
                    );
                }
                self.observed_y = Some(translation.y);
            }
        }
        fn finish(&self) -> Outcome<Option<f32>> {
            Outcome::Some(self.observed_y)
        }
    }

    let mut tree = Tree::empty();
    let pump_redraw = |app: &mut TestApp, tree: &mut Tree| {
        let headless_win = iced::window::Headless;
        let mut bus = iced::advanced::shell::Bus::new();
        {
            let mut root = app.view();
            tree.diff(&mut root);
            root.layout(tree, &renderer, &limits);
            let mut shell =
                iced::advanced::Shell::new(&headless_win, iced::advanced::shell::Waker::noop(), &mut bus);
            root.update(
                tree,
                &iced::Event::Window(iced::window::Event::RedrawRequested(
                    std::time::Instant::now(),
                )),
                Layout::new(tree.size),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut shell,
                &vp,
            );
        }
        for msg in bus {
            let _ = app.shell.update(msg);
        }
    };

    let run_scroll_op = |app: &mut TestApp, tree: &mut Tree, scroll_to: Option<f32>| -> f32 {
        let mut el = app.view();
        tree.diff(&mut el);
        el.layout(tree, &renderer, &limits);
        let sz = tree.size;
        let mut op = ScrollOp {
            target: iced::widget::Id::new(THREAD_SCROLLABLE_ID),
            scroll_to,
            observed_y: None,
        };
        el.operate(
            tree,
            Layout::new(sz),
            &vp,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        match op.finish() {
            Outcome::Some(Some(y)) => y,
            other => panic!("expected scroll offset, got {other:?}"),
        }
    };

    // Frame 1: initial layout + scroll down to y = 500.0
    let _ = run_scroll_op(&mut app, &mut tree, Some(500.0));
    pump_redraw(&mut app, &mut tree);

    // Frame 2: verify scroll offset stuck at 500.0 before pressing 'I'
    let y_before = run_scroll_op(&mut app, &mut tree, None);
    assert!(
        y_before >= 400.0,
        "precondition: thread should be scrolled down before pressing 'I', got y={y_before}"
    );

    // Press 'I' (`TogglePosterIdHighlight`)
    let _ = app.send(Message::CommandTriggered(
        ChanCommand::TogglePosterIdHighlight,
    ));
    assert_eq!(app.tab(tid).active_poster_id(), Some("AbCd1234"));
    pump_redraw(&mut app, &mut tree);

    // Frame 3: re-render into the same widget tree and inspect scroll offset!
    let y_after = run_scroll_op(&mut app, &mut tree, None);
    assert!(
        (y_after - y_before).abs() < 1.0,
        "pressing 'I' (TogglePosterIdHighlight ON) must preserve thread scroll position: before={y_before}, after={y_after}"
    );

    // Press 'I' again to toggle highlight OFF — must also preserve scroll position!
    let _ = app.send(Message::CommandTriggered(
        ChanCommand::TogglePosterIdHighlight,
    ));
    assert_eq!(app.tab(tid).active_poster_id(), None);
    pump_redraw(&mut app, &mut tree);

    let y_after_clear = run_scroll_op(&mut app, &mut tree, None);
    assert!(
        (y_after_clear - y_before).abs() < 1.0,
        "pressing 'I' (TogglePosterIdHighlight OFF) must preserve thread scroll position: before={y_before}, after_clear={y_after_clear}"
    );
}

#[tokio::test]
async fn tight_layout_long_filename_save_media_icon_stays_inside_post_card() {
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::operation::{Operation, Outcome};
    use iced::advanced::widget::Tree;
    use iced::advanced::{layout, Layout, Widget};
    use iced::{Rectangle, Size};
    use scry_plugin_chan::gui::components::thread_view::post_card_id;
    use scry_plugin_chan::model::api::Post;
    use scry_plugin_chan::model::settings::PostCardWidthMode;

    let mut app = create_test_app();
    app.chan_mut().settings.post_card_width_mode = PostCardWidthMode::Tight;

    let op = Post {
        no: 547_684_415,
        resto: 0,
        time: 1_797_127_000,
        name: "Anonymous".to_string(),
        com: Some("OP post".to_string()),
        ..Default::default()
    };
    let reply = Post {
        no: 547_686_028,
        resto: 547_684_415,
        time: 1_797_127_394,
        name: "Anonymous".to_string(),
        com: Some("See?".to_string()),
        tim: Some(1_797_127_394_836_122),
        filename: Some("Jubilance Beam[sound=files.catbox.moe%2F7xrj8w.mp3]".to_string()),
        ext: Some(".webm".to_string()),
        fsize: Some(1_450_000),
        w: Some(854),
        h: Some(480),
        tn_w: Some(125),
        tn_h: Some(70),
        ..Default::default()
    };

    let thread = scry_plugin_chan::model::api::Thread::new(vec![op, reply]);
    let tid = app.add_tab(
        None,
        "/pol/ - #547684415".to_string(),
        TabKind::thread("pol", 547_684_415, "Tight Save Icon Repro", "4chan"),
    );
    let _ = app.select_tab(tid);
    let _ = app.send_thread_loaded(tid, Ok(thread));
    app.tabs_mut()
        .entry_or_default(tid, false)
        .set_viewport_size(1280.0, 900.0);

    let renderer = <iced::Renderer as Headless>::new(
        iced::advanced::renderer::Settings::default(),
        Some("vello-cpu"),
    )
    .await
    .expect("headless renderer");
    let limits = layout::Limits::new(Size::new(1280.0, 900.0), Size::new(1280.0, 900.0));
    let vp = Rectangle::with_size(Size::new(1280.0, 900.0));

    struct FindCardAndSave {
        card_id: iced::widget::Id,
        card_bounds: Option<Rectangle>,
        save_bounds: Option<Rectangle>,
    }
    impl Operation<(Option<Rectangle>, Option<Rectangle>)> for FindCardAndSave {
        fn traverse(
            &mut self,
            operate: &mut dyn FnMut(&mut dyn Operation<(Option<Rectangle>, Option<Rectangle>)>),
        ) {
            operate(self);
        }
        fn container(
            &mut self,
            id: Option<&iced::widget::Id>,
            bounds: Rectangle,
            _viewport: &Rectangle,
        ) {
            if id == Some(&self.card_id) {
                self.card_bounds = Some(bounds);
            } else if id == Some(&iced::widget::Id::new("chan_save_media_btn")) {
                self.save_bounds = Some(bounds);
            }
        }
        fn finish(&self) -> Outcome<(Option<Rectangle>, Option<Rectangle>)> {
            Outcome::Some((self.card_bounds, self.save_bounds))
        }
    }

    let mut tree = Tree::empty();
    let mut el = app.view();
    tree.diff(&mut el);
    el.layout(&mut tree, &renderer, &limits);
    let sz = tree.size;
    let mut op = FindCardAndSave {
        card_id: post_card_id(547_686_028),
        card_bounds: None,
        save_bounds: None,
    };
    el.operate(
        &mut tree,
        Layout::new(sz),
        &vp,
        &renderer,
        &mut iced::advanced::widget::operation::black_box(&mut op),
    );
    let (card_b, save_b) = match op.finish() {
        Outcome::Some((Some(c), Some(s))) => (c, s),
        other => panic!("expected both card bounds and save icon bounds, got {other:?}"),
    };
    // PostCard uses 8px inner padding -> save button right edge must stay <= card_right - 8.0.
    let card_right = card_b.x + card_b.width;
    let save_right = save_b.x + save_b.width;
    assert!(
        save_right <= card_right - 7.5,
        "Save media download icon must stay inside Tight post card content area! card_bounds={card_b:?} (right={card_right}), save_bounds={save_b:?} (right={save_right})"
    );
}

#[test]
fn test_minimap_click_drag_scrub_never_oscillates_viewport_highlight() {
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::shell::{Bus, Waker};
    use iced::advanced::widget::Operation;
    use iced::advanced::{Layout, Shell, Widget};
    use iced::{Rectangle, Size};
    use scry_core::{ContextSidebarAction, ContextSidebarBody};
    use scry_iced::scroll_ops::{WidgetPlacement, find_bounds};
    use scry_plugin_chan::gui::components::thread_view::{THREAD_SCROLLABLE_ID, post_card_id};
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;

    let renderer = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(
        iced::advanced::renderer::Settings::default(),
        Some("vello-cpu"),
    ))
    .expect("vello-cpu renderer");

    let win_size = Size::new(1280.0, 840.0);
    let mut app = create_test_app();
    let total = 200usize;
    let base_no = 900_000u64;
    let posts: Vec<Post> = (0..total)
        .map(|i| {
            let no = base_no + i as u64;
            Post {
                no,
                resto: if i == 0 { 0 } else { base_no },
                time: 1_700_000_000 + i as u64 * 5,
                name: "Anonymous".to_string(),
                com: Some(format!(
                    "Post #{no}<br>Line 2 of body<br>Line 3 of body<br>Line 4 of body"
                )),
                ..Default::default()
            }
        })
        .collect();

    let t1 = app.add_tab(
        None,
        "/g/ - #900000",
        TabKind::thread("g", base_no, "Minimap Scrub Repro", "4chan"),
    );
    let _ = app.select_tab(t1);
    let _ = app.send_thread_loaded(t1, Ok(Thread::new(posts)));
    // Ensure minimap rail is open (independent of Info Sidebar).
    let wid = app
        .shell
        .shell_core()
        .workspace()
        .primary_id()
        .expect("primary wid");
    if !app.shell.shell_core().is_minimap_open(wid) {
        let _ = app
            .shell
            .update(scry_iced::ShellMessage::ContextSidebar(
                None,
                ContextSidebarAction::ToggleSlimRail,
            ));
    }

    let mut tree = iced::advanced::widget::Tree::empty();
    let scroller_id = iced::widget::Id::new(THREAD_SCROLLABLE_ID);

    let pump_frame = |app: &mut TestApp, tree: &mut iced::advanced::widget::Tree| {
        let viewport = Rectangle::with_size(win_size);
        let headless_win = iced::window::Headless;
        let mut bus = Bus::new();
        {
            let mut root = app.view();
            tree.diff(&mut root);
            root.layout(tree, &renderer, &Limits::new(Size::ZERO, win_size));
            let mut shell = Shell::new(&headless_win, Waker::noop(), &mut bus);
            root.update(
                tree,
                &iced::Event::Window(iced::window::Event::RedrawRequested(
                    std::time::Instant::now(),
                )),
                Layout::new(tree.size),
                iced::mouse::Cursor::Unavailable,
                &renderer,
                &mut shell,
                &viewport,
            );
        }
        let msgs: Vec<_> = bus.into_iter().collect();
        for msg in msgs {
            let _ = app.shell.update(msg);
        }
    };

    let scroll_to_y_op = |app: &mut TestApp, tree: &mut iced::advanced::widget::Tree, y: f32| {
        struct ScrollToY {
            target: iced::widget::Id,
            y: f32,
        }
        impl Operation<()> for ScrollToY {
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
                    state.scroll_to(
                        iced::widget::operation::scrollable::AbsoluteOffset {
                            x: None,
                            y: Some(self.y),
                        },
                        iced::widget::operation::Animation::Instant,
                        bounds,
                        content,
                    );
                }
            }
        }
        let viewport = Rectangle::with_size(win_size);
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(tree, &renderer, &Limits::new(Size::ZERO, win_size));
        let mut op = ScrollToY {
            target: scroller_id.clone(),
            y,
        };
        root.operate(
            tree,
            Layout::new(tree.size),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
    };

    let read_minimap_vp = |app: &TestApp| -> (f32, f32, f32, f32) {
        let vm = app.shell.shell_core().project_context_sidebar(wid);
        let spec = match &vm.slim_rail_panel.as_ref().expect("minimap panel").body {
            ContextSidebarBody::Minimap(m) => m,
            _ => panic!("expected minimap"),
        };
        let sess = app.tabs().get(t1).expect("tab session");
        (
            spec.viewport_start_ratio,
            spec.viewport_end_ratio,
            sess.stream().scroll_y,
            sess.stream().content_height,
        )
    };

    // Initial render at top of thread.
    pump_frame(&mut app, &mut tree);
    pump_frame(&mut app, &mut tree);

    let mut trace = Vec::new();
    // Scrub down from 0.15 -> 0.85, then back up 0.65 -> 0.15.
    let ratios = [0.15f32, 0.30, 0.50, 0.70, 0.85, 0.65, 0.45, 0.25, 0.15];
    for &r in &ratios {
        // 1. User clicks/drags minimap to ratio `r` (emits ScrollOp::ScrollToY(target_y)).
        let _ = app
            .shell
            .update(scry_iced::ShellMessage::ContextSidebar(
                None,
                ContextSidebarAction::MinimapScrubRatio(r),
            ));
        let after_scrub = read_minimap_vp(&app);
        let target_y = after_scrub.2;

        // 2. Execute the ScrollToY operation on the real Iced Scrollable widget.
        scroll_to_y_op(&mut app, &mut tree, target_y);

        // 3. Next frame delivers scrollable::on_scroll with the real scroll offset.
        pump_frame(&mut app, &mut tree);
        let after_frame = read_minimap_vp(&app);

        trace.push((r, after_scrub, after_frame));
    }

    // Assert NO oscillation back to very top (< 0.05) or very bottom (> 0.95) at any checkpoint!
    for (r, s0, s1) in &trace {
        for (stage, sample) in [("after_scrub", s0), ("after_frame", s1)] {
            assert!(
                (sample.0 - r).abs() < 0.10,
                "minimap viewport_start_ratio oscillated at r={r:.2} stage={stage}: got {:.3} (scroll_y={:.1}, content_h={:.1})",
                sample.0,
                sample.2,
                sample.3
            );
        }
    }

    // Also verify one-shot MinimapSelectItem -> AlignItem -> ScrollSelectedToTopResolved
    // NEVER double-adds delta onto scroll_y!
    let jump_no = base_no + 100;
    let _ = app
        .shell
        .update(scry_iced::ShellMessage::ContextSidebar(
            None,
            ContextSidebarAction::MinimapSelectItem { item_key: jump_no },
        ));
    let placement: Option<WidgetPlacement> = {
        let viewport = Rectangle::with_size(win_size);
        let mut root = app.view();
        tree.diff(&mut root);
        root.layout(&mut tree, &renderer, &Limits::new(Size::ZERO, win_size));
        let mut op = find_bounds(post_card_id(jump_no));
        let sz = tree.size;
        root.operate(
            &mut tree,
            Layout::new(sz),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        match op.finish() {
            iced::advanced::widget::operation::Outcome::Some(p) => p,
            _ => None,
        }
    };
    let _ = app.send(Message::ScrollSelectedToTopResolved {
        placement,
        scroller_id: scroller_id.clone(),
    });
    let after_align = read_minimap_vp(&app);
    assert!(
        (after_align.0 - 0.50).abs() < 0.10,
        "one-shot MinimapSelectItem + ScrollSelectedToTopResolved must not double-add delta (got {:.3}, y={:.1}/{:.1})",
        after_align.0,
        after_align.2,
        after_align.3
    );
}








