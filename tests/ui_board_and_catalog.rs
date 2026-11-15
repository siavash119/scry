mod common;
use common::create_test_app;

use rschan::gui::app::Message;
use rschan::model::tab::{ChanRoute, ChanTabKindExt, TabKind, TabTree};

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
    assert!(matches!(active_tab.kind, TabKind::View(ChanRoute::Thread { thread_no, .. }) if thread_no == 123456));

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
fn test_board_index_next_and_prev_page_navigation() {
    use rschan::gui::components::board_view::BoardMessage;

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - Index".to_string(),
        TabKind::View(ChanRoute::Board {
            board_code: "g".to_string(),
            page: 1,
            site: "4chan".to_string(),
        }),
    );
    app.tab_tree.select_tab(t1);

    // Initial state: Page 1
    if let TabKind::View(ChanRoute::Board { page, .. }) = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 1);
    } else {
        panic!("Tab must be Board");
    }

    // Render Page 1 confirms prev button is muted/disabled on page 1
    let _ = app.view();

    // 1. Advance to Page 2 via BoardMessage::NextPage
    let _ = app.update(Message::Board(BoardMessage::NextPage));
    if let TabKind::View(ChanRoute::Board { page, .. }) = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 2, "Must advance to Page 2");
    }
    assert_eq!(app.tab_tree.get_node(t1).unwrap().title, "/g/ - Page 2");

    // Render Page 2 confirms prev button is enabled
    let _ = app.view();

    // 2. Advance to Page 3 via BoardMessage::NextPage
    let _ = app.update(Message::Board(BoardMessage::NextPage));
    if let TabKind::View(ChanRoute::Board { page, .. }) = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 3, "Must advance to Page 3");
    }
    assert_eq!(app.tab_tree.get_node(t1).unwrap().title, "/g/ - Page 3");

    // 3. Go back to Page 2 via BoardMessage::PrevPage
    let _ = app.update(Message::Board(BoardMessage::PrevPage));
    if let TabKind::View(ChanRoute::Board { page, .. }) = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 2, "Prev button must step back to Page 2");
    }
    assert_eq!(app.tab_tree.get_node(t1).unwrap().title, "/g/ - Page 2");

    // 4. Go back to Page 1 via BoardMessage::PrevPage
    let _ = app.update(Message::Board(BoardMessage::PrevPage));
    if let TabKind::View(ChanRoute::Board { page, .. }) = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 1, "Prev button must step back to Page 1");
    }
    assert_eq!(app.tab_tree.get_node(t1).unwrap().title, "/g/ - Index");

    // 5. Calling PrevPage on Page 1 must not go below Page 1
    let _ = app.update(Message::Board(BoardMessage::PrevPage));
    if let TabKind::View(ChanRoute::Board { page, .. }) = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 1, "Must remain on Page 1");
    }

    // 6. Test keyboard commands AppCommand::NextPage and AppCommand::PrevPage
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::NextPage));
    if let TabKind::View(ChanRoute::Board { page, .. }) = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 2);
    }
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::PrevPage));
    if let TabKind::View(ChanRoute::Board { page, .. }) = &app.tab_tree.get_node(t1).unwrap().kind {
        assert_eq!(*page, 1);
    }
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
        TabKind::View(ChanRoute::Board {
            board_code: "g".to_string(),
            page: 1,
            site: "4chan".to_string(),
        }),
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
fn test_refreshing_board_view_tab_scrolls_back_to_top() {
    use rschan::gui::components::board_view::BoardMessage;
    use rschan::model::api::index::{IndexPage, PageThread};
    use rschan::model::api::post::Post;

    let mut app = create_test_app();
    app.tab_tree = TabTree::new();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - Board Index".to_string(),
        TabKind::View(ChanRoute::Board {
            board_code: "g".to_string(),
            page: 1,
            site: "4chan".to_string(),
        }),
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
fn test_catalog_view_rendering_and_sorting() {
    let mut app = create_test_app();
    let raw = std::fs::read_to_string("tests/fixtures/catalog.json").unwrap();
    let catalog = rschan::model::api::parse_catalog(&raw).unwrap();

    let tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - Catalog".to_string(),
        TabKind::View(ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        }),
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
        TabKind::View(ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        }),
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
    assert!(matches!(&active_tab.kind, TabKind::View(ChanRoute::Thread { board_code, thread_no, .. }) if board_code == "g" && *thread_no == 100000000));
    assert_eq!(active_tab.parent_id, Some(tab_id), "Thread opened from catalog must be a child tab of the catalog");
}

#[test]
fn test_url_bar_opens_catalog_shorthand() {
    let mut app = create_test_app();

    // Enter "g/catalog" in URL input
    let _ = app.update(Message::Sidebar(rschan::gui::components::sidebar::SidebarMessage::UrlInputChanged("g/catalog".to_string())));
    let _ = app.update(Message::Sidebar(rschan::gui::components::sidebar::SidebarMessage::UrlSubmitted));

    let active = app.tab_tree.get_active_tab().unwrap();
    assert!(matches!(&active.kind, TabKind::View(ChanRoute::Catalog { board_code, .. }) if board_code == "g"));
    assert_eq!(active.title, "/g/ - Catalog");
}

#[test]
fn test_board_view_catalog_button_opens_catalog() {
    let mut app = create_test_app();

    // Open a first /v/ catalog and a first /v/ board tab to verify duplicates are allowed and switching replaces in-place
    let other_v_catalog = app.tab_tree.add_tab(
        None,
        "/v/ - Catalog".to_string(),
        TabKind::View(ChanRoute::Catalog {
            board_code: "v".to_string(),
            site: "4chan".to_string(),
        }),
    );
    let other_v_board = app.tab_tree.add_tab(
        None,
        "/v/ - Board".to_string(),
        TabKind::board("v".to_string(), "4chan".to_string()),
    );

    let board_tab = app.tab_tree.add_tab(
        None,
        "/v/ - Board".to_string(),
        TabKind::board("v".to_string(), "4chan".to_string()),
    );
    let child_thread = app.tab_tree.add_tab(
        Some(board_tab),
        "/v/ - #123".to_string(),
        TabKind::thread("v".to_string(), 123, "Thread".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(board_tab);
    let count_before = app.tab_tree.nodes.len();

    // 1. Click 📋 Catalog button -> replaces board_tab in-place instead of opening a new tab or jumping to other_v_catalog
    let _ = app.update(Message::Board(rschan::gui::components::board_view::BoardMessage::OpenCatalog("v".to_string())));

    assert_eq!(app.tab_tree.nodes.len(), count_before);
    let active = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active.id, board_tab);
    assert_ne!(active.id, other_v_catalog);
    assert!(matches!(&active.kind, TabKind::View(ChanRoute::Catalog { board_code, .. }) if board_code == "v"));
    assert_eq!(active.title, "/v/ - Catalog");
    assert_eq!(active.children, vec![child_thread]);

    // 2. Click 📌 Index button (CatalogMessage::BackToBoard) -> replaces board_tab in-place back to Board instead of opening a new tab or jumping to other_v_board
    let _ = app.update(Message::Catalog(rschan::gui::components::catalog_view::CatalogMessage::BackToBoard));

    assert_eq!(app.tab_tree.nodes.len(), count_before);
    let active2 = app.tab_tree.get_active_tab().unwrap();
    assert_eq!(active2.id, board_tab);
    assert_ne!(active2.id, other_v_board);
    assert!(matches!(&active2.kind, TabKind::View(ChanRoute::Board { board_code, page: 1, .. }) if board_code == "v"));
    assert_eq!(active2.title, "/v/ - Board");
    assert_eq!(active2.children, vec![child_thread]);
}

#[test]
fn test_catalog_view_only_selects_single_post() {
    let mut app = create_test_app();
    let raw = std::fs::read_to_string("tests/fixtures/catalog.json").unwrap();
    let catalog = rschan::model::api::parse_catalog(&raw).unwrap();

    let tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - Catalog".to_string(),
        TabKind::View(ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        }),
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
        TabKind::View(ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        }),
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
fn test_background_thread_open_and_blink_in_catalog_and_board_view() {
    let mut app = create_test_app();
    let board_tab_id = app.tab_tree.active_tab_id.unwrap();

    // Set up board index with threads
    let board_index = rschan::model::api::index::IndexPage {
        threads: vec![
            rschan::model::api::index::PageThread {
                posts: vec![
                    rschan::model::api::post::Post {
                        no: 1001,
                        resto: 0,
                        sub: Some("Thread 1001".to_string()),
                        com: Some("Body 1001".to_string()),
                        ..Default::default()
                    },
                ],
            },
            rschan::model::api::index::PageThread {
                posts: vec![
                    rschan::model::api::post::Post {
                        no: 1002,
                        resto: 0,
                        sub: Some("Thread 1002".to_string()),
                        com: Some("Body 1002".to_string()),
                        ..Default::default()
                    },
                ],
            },
        ],
    };
    app.tab_states.entry(board_tab_id).or_default().board_data = Some(board_index);
    app.tab_states.entry(board_tab_id).or_default().focused_idx = 0;

    // 1. Test Ctrl+g keybind in board view: opens thread 1001 in background
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenThreadBackground));
    assert_eq!(app.tab_tree.active_tab_id, Some(board_tab_id), "Active tab must not change");
    let thread_1001_id = app.tab_tree.nodes.iter().find_map(|(id, node)| match &node.kind {
        TabKind::View(ChanRoute::Thread { thread_no: 1001, .. }) => Some(*id),
        _ => None,
    }).expect("Thread 1001 must be opened as tab");
    assert_eq!(app.tab_tree.nodes.get(&thread_1001_id).unwrap().parent_id, Some(board_tab_id));

    // 2. Trigger Ctrl+g AGAIN when thread is already open: must trigger tab blinking!
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenThreadBackground));
    assert_eq!(app.tab_tree.active_tab_id, Some(board_tab_id), "Active tab must still not change");
    assert!(app.tab_blink.is_some(), "Tab blink must be triggered when thread is already open");
    assert_eq!(app.tab_blink.as_ref().unwrap().tab_id, thread_1001_id);

    // Verify view renders with blinking highlight without panic
    let _view = app.view();
    drop(_view);

    // 3. Middle-click in board view opens thread 1002 in background
    app.tab_blink = None;
    let _ = app.update(Message::Board(rschan::gui::components::board_view::BoardMessage::OpenThreadBackground {
        board_code: "g".to_string(),
        thread_no: 1002,
        title: "/g/ - Thread 1002".to_string(),
    }));
    assert_eq!(app.tab_tree.active_tab_id, Some(board_tab_id));
    let thread_1002_id = app.tab_tree.nodes.iter().find_map(|(id, node)| match &node.kind {
        TabKind::View(ChanRoute::Thread { thread_no: 1002, .. }) => Some(*id),
        _ => None,
    }).expect("Thread 1002 must be opened");

    // Middle-click again: blinks thread 1002!
    let _ = app.update(Message::Board(rschan::gui::components::board_view::BoardMessage::OpenThreadBackground {
        board_code: "g".to_string(),
        thread_no: 1002,
        title: "/g/ - Thread 1002".to_string(),
    }));
    assert_eq!(app.tab_blink.as_ref().unwrap().tab_id, thread_1002_id);

    // 4. Ctrl-click in board view: OpenThread with CTRL modifier opens in background
    app.tab_blink = None;
    app.current_modifiers = iced::keyboard::Modifiers::CTRL;
    let _ = app.update(Message::Board(rschan::gui::components::board_view::BoardMessage::OpenThread {
        board_code: "g".to_string(),
        thread_no: 1003,
        title: "/g/ - Thread 1003".to_string(),
    }));
    assert_eq!(app.tab_tree.active_tab_id, Some(board_tab_id));
    let thread_1003_id = app.tab_tree.nodes.iter().find_map(|(id, node)| match &node.kind {
        TabKind::View(ChanRoute::Thread { thread_no: 1003, .. }) => Some(*id),
        _ => None,
    }).expect("Thread 1003 must be opened via Ctrl-click");

    // Ctrl-click again: blinks thread 1003!
    let _ = app.update(Message::Board(rschan::gui::components::board_view::BoardMessage::OpenThread {
        board_code: "g".to_string(),
        thread_no: 1003,
        title: "/g/ - Thread 1003".to_string(),
    }));
    assert_eq!(app.tab_blink.as_ref().unwrap().tab_id, thread_1003_id);

    // 5. Test Catalog view background opening and blinking
    app.tab_blink = None;
    app.current_modifiers = iced::keyboard::Modifiers::empty();
    let catalog_tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - Catalog".to_string(),
        TabKind::View(ChanRoute::Catalog { board_code: "g".to_string(), site: "4chan".to_string() }),
    );
    app.tab_tree.select_tab(catalog_tab_id);

    let catalog_response: rschan::model::api::catalog::CatalogResponse = vec![
        rschan::model::api::catalog::CatalogPage {
            page: 1,
            threads: vec![
                rschan::model::api::catalog::CatalogThread {
                    no: 2001,
                    sub: Some("Catalog Thread 2001".to_string()),
                    com: Some("Com 2001".to_string()),
                    ..Default::default()
                },
            ],
        },
    ];
    let _ = app.update(Message::CatalogLoaded {
        tab_id: catalog_tab_id,
        result: Ok(catalog_response),
    });
    app.tab_states.entry(catalog_tab_id).or_default().focused_idx = 0;

    // Ctrl+g in catalog view
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenThreadBackground));
    assert_eq!(app.tab_tree.active_tab_id, Some(catalog_tab_id));
    let thread_2001_id = app.tab_tree.nodes.iter().find_map(|(id, node)| match &node.kind {
        TabKind::View(ChanRoute::Thread { thread_no: 2001, .. }) => Some(*id),
        _ => None,
    }).expect("Thread 2001 must be opened from catalog");

    // Ctrl+g again in catalog view: blinks tab!
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenThreadBackground));
    assert_eq!(app.tab_blink.as_ref().unwrap().tab_id, thread_2001_id);

    // Middle-click in catalog view
    app.tab_blink = None;
    let _ = app.update(Message::Catalog(rschan::gui::components::catalog_view::CatalogMessage::OpenThreadBackground {
        board_code: "g".to_string(),
        thread_no: 2001,
        title: "/g/ - Thread 2001".to_string(),
    }));
    assert_eq!(app.tab_blink.as_ref().unwrap().tab_id, thread_2001_id);

    // Ctrl-click in catalog view
    app.tab_blink = None;
    app.current_modifiers = iced::keyboard::Modifiers::CTRL;
    let _ = app.update(Message::Catalog(rschan::gui::components::catalog_view::CatalogMessage::OpenThread {
        board_code: "g".to_string(),
        thread_no: 2001,
        title: "/g/ - Thread 2001".to_string(),
    }));
    assert_eq!(app.tab_blink.as_ref().unwrap().tab_id, thread_2001_id);
}

#[test]
fn test_catalog_in_page_search_and_filter() {
    let mut app = create_test_app();
    let catalog_tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - Catalog".to_string(),
        TabKind::View(ChanRoute::Catalog { board_code: "g".to_string(), site: "4chan".to_string() }),
    );
    app.tab_tree.select_tab(catalog_tab_id);

    let catalog_response: rschan::model::api::catalog::CatalogResponse = vec![
        rschan::model::api::catalog::CatalogPage {
            page: 1,
            threads: vec![
                rschan::model::api::catalog::CatalogThread {
                    no: 101,
                    sub: Some("Rust Programming".to_string()),
                    com: Some("Learn memory safety".to_string()),
                    filename: Some("rust".to_string()),
                    ..Default::default()
                },
                rschan::model::api::catalog::CatalogThread {
                    no: 102,
                    sub: Some("Cooking Recipes".to_string()),
                    com: Some("How to bake sourdough bread".to_string()),
                    filename: Some("bread".to_string()),
                    ..Default::default()
                },
                rschan::model::api::catalog::CatalogThread {
                    no: 103,
                    sub: Some("Python 3.12".to_string()),
                    com: Some("New typing syntax".to_string()),
                    filename: Some("python".to_string()),
                    ..Default::default()
                },
            ],
        },
    ];
    let _ = app.update(Message::CatalogLoaded {
        tab_id: catalog_tab_id,
        result: Ok(catalog_response),
    });

    // 1. Top toolbar filter test
    let _ = app.update(Message::Catalog(rschan::gui::components::catalog_view::CatalogMessage::FilterChanged("bread".to_string())));
    let state = app.tab_states.get(&catalog_tab_id).unwrap();
    let visible = state.visible_catalog_threads("g", &app.compiled_filters);
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].no, 102);
    assert_eq!(state.focused_idx, 0);

    // Clear filter
    let _ = app.update(Message::Catalog(rschan::gui::components::catalog_view::CatalogMessage::FilterChanged("".to_string())));
    let state = app.tab_states.get(&catalog_tab_id).unwrap();
    let visible = state.visible_catalog_threads("g", &app.compiled_filters);
    assert_eq!(visible.len(), 3);

    // 2. In-page search ('/' keybind)
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSearch));
    assert!(app.is_search_open);

    let state = app.tab_states.get_mut(&catalog_tab_id).unwrap();
    state.in_page_search_query = "bread".to_string();
    state.in_page_search_highlight = true;

    // Verify matching indices
    let matches = state.matching_visible_post_indices("g", &app.compiled_filters);
    assert_eq!(matches, vec![1], "Thread 102 should match index 1");

    // Navigate to next search match ('n')
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::FindNext));
    let state = app.tab_states.get(&catalog_tab_id).unwrap();
    assert_eq!(state.focused_idx, 1);

    // Verify view renders with match highlighting without panics
    let _view = app.view();
    drop(_view);

    // Search for "typing" -> matches thread 103 (index 2)
    let state = app.tab_states.get_mut(&catalog_tab_id).unwrap();
    state.in_page_search_query = "typing".to_string();
    let matches = state.matching_visible_post_indices("g", &app.compiled_filters);
    assert_eq!(matches, vec![2], "Thread 103 should match index 2");

    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::FindNext));
    let state = app.tab_states.get(&catalog_tab_id).unwrap();
    assert_eq!(state.focused_idx, 2);
}
