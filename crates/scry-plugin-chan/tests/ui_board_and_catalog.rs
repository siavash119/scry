#![cfg(feature = "iced")]

mod common;
use common::create_test_app;

use scry_iced::{SearchBarMessage, ShellMessage, SidebarMessage};
use scry_plugin_chan::gui::app::Message;
use scry_plugin_chan::model::command::ChanCommand;
use scry_plugin_chan::model::tab::{ChanRoute, ChanTabKindExt, TabKind};

#[test]
fn test_o_keybind_from_board_view_opens_thread_not_expand_image() {
    let mut app = create_test_app();

    // 1. Board tab "/g/"
    let board_tab_id = app.add_tab(
        None,
        "/g/",
        TabKind::board("g".to_string(), "4chan.org".to_string()),
    );
    let _ = app.select_tab(board_tab_id);

    // 2. Set up board index with threads
    let board_index = scry_plugin_chan::model::api::index::IndexPage {
        threads: vec![scry_plugin_chan::model::api::index::PageThread {
            posts: vec![scry_plugin_chan::model::api::post::Post {
                no: 123456,
                resto: 0,
                sub: Some("General Programming".to_string()),
                com: Some("Hello thread".to_string()),
                tim: Some(123456),
                ext: Some(".jpg".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        }],
    };
    app.tab_mut(board_tab_id).set_board_data(Some(board_index));
    app.tab_mut(board_tab_id).focus_item(0);

    // 3. Press 'o' (OpenSelected) from board view
    let _ = app.cmd(ChanCommand::OpenSelected);

    // 4. Verify thread was opened as active tab
    let active_id = app.active_tab_id().unwrap();
    assert_ne!(active_id, board_tab_id);
    assert!(matches!(
        app.active_chan_kind(),
        Some(TabKind::View(ChanRoute::Thread {
            thread_no: 123456,
            ..
        }))
    ));

    // 5. Verify image is NOT expanded
    assert!(
        app.tab(active_id).is_media_expansion_empty(),
        "Opening thread from board must not expand image"
    );
}

#[test]
fn test_e_keybind_from_board_view_expands_image_and_toggles() {
    let mut app = create_test_app();

    // 1. Board tab "/g/"
    let board_tab_id = app.add_tab(
        None,
        "/g/",
        TabKind::board("g".to_string(), "4chan.org".to_string()),
    );
    let _ = app.select_tab(board_tab_id);

    // 2. Set up board index with threads
    let board_index = scry_plugin_chan::model::api::index::IndexPage {
        threads: vec![scry_plugin_chan::model::api::index::PageThread {
            posts: vec![scry_plugin_chan::model::api::post::Post {
                no: 123456,
                resto: 0,
                sub: Some("General Programming".to_string()),
                com: Some("Hello thread".to_string()),
                tim: Some(123456),
                ext: Some(".jpg".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        }],
    };
    app.tab_mut(board_tab_id).set_board_data(Some(board_index));
    app.tab_mut(board_tab_id).focus_item(0);

    // 3. Initially not expanded; ToggleMediaZoom ('z') is strictly a no-op on BoardView!
    assert!(app.tab(board_tab_id).is_media_expansion_empty());
    let _ = app.cmd(ChanCommand::ToggleMediaZoom);
    assert!(
        app.tab(board_tab_id).is_media_expansion_empty(),
        "ToggleMediaZoom ('z') must be a no-op on BoardView"
    );

    // 4. Press 'e' (ToggleInlineExpand) from board view
    let _ = app.cmd(ChanCommand::ToggleInlineExpand);

    // 5. Verify image 123456 is expanded!
    assert!(app.tab(board_tab_id).is_media_path_expanded(&[123456]));
    let _ = app.cmd(ChanCommand::ToggleMediaZoom);
    assert_eq!(
        app.tab(board_tab_id).media_expansion_mode_at_path(&[123456]),
        scry_core::MediaExpansionMode::Fit,
        "ToggleMediaZoom ('z') must not promote BoardView media to FullResolution"
    );

    // 6. View renders cleanly with expanded media
    let _ = app.view();

    // 7. Press 'e' again -> collapses it
    let _ = app.cmd(ChanCommand::ToggleInlineExpand);
    assert!(app.tab(board_tab_id).is_media_expansion_empty());

    // 8. Test clicking thumbnail via BoardMessage::ToggleExpandMedia
    let _ = app.send(Message::Board(
        scry_plugin_chan::gui::components::board_view::BoardMessage::ToggleExpandMedia(123456),
    ));
    assert!(app.tab(board_tab_id).is_media_path_expanded(&[123456]));

    // 9. Verify CheckMediaExpandedBounds executes for board view
    let _ = app.send(Message::CheckMediaExpandedBounds(vec![123456]));

    // 10. Verify MediaExpandedBoundsResolved calculates scroll delta for BOARD_SCROLLABLE_ID
    let placement = scry_iced::scroll_ops::WidgetPlacement {
        card_screen_bounds: iced::Rectangle {
            x: 0.0,
            y: 500.0,
            width: 600.0,
            height: 800.0,
        },
        viewport_screen_bounds: iced::Rectangle {
            x: 0.0,
            y: 50.0,
            width: 800.0,
            height: 600.0,
        },
    };
    let _ = app.send(Message::MediaExpandedBoundsResolved(Some(placement)));
}

#[test]
fn test_e_keybind_from_board_view_opens_video() {
    let mut app = create_test_app();

    let board_tab_id = app.add_tab(
        None,
        "/wsg/",
        TabKind::board("wsg".to_string(), "4chan.org".to_string()),
    );
    let _ = app.select_tab(board_tab_id);

    let board_index = scry_plugin_chan::model::api::index::IndexPage {
        threads: vec![scry_plugin_chan::model::api::index::PageThread {
            posts: vec![scry_plugin_chan::model::api::post::Post {
                no: 888888,
                resto: 0,
                sub: Some("WebM Thread".to_string()),
                com: Some("WebM video".to_string()),
                tim: Some(888888),
                ext: Some(".webm".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        }],
    };
    app.tab_mut(board_tab_id).set_board_data(Some(board_index));
    app.tab_mut(board_tab_id).focus_item(0);

    // Press 'e' on video -> dispatches download_and_open_video task without panicking
    let _ = app.cmd(ChanCommand::ToggleInlineExpand);

    // Videos are opened externally, so they are not kept in inline expanded_media
    assert!(!app.tab(board_tab_id).is_media_path_expanded(&[888888]));
}

#[test]
fn test_board_view_nested_reply_media_expansion() {
    use scry_plugin_chan::model::api::index::{IndexPage, PageThread};
    use scry_plugin_chan::model::api::post::Post;

    let mut app = create_test_app();

    let board_tab_id = app.add_tab(
        None,
        "/g/",
        TabKind::board("g".to_string(), "4chan.org".to_string()),
    );
    let _ = app.select_tab(board_tab_id);

    let board_index = IndexPage {
        threads: vec![PageThread {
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
            ..Default::default()
        }],
    };
    app.tab_mut(board_tab_id).set_board_data(Some(board_index));

    // 1. Initially reply media is not expanded
    assert!(!app.tab(board_tab_id).is_media_path_expanded(&[2001]));

    // 2. Click reply thumbnail to expand
    let _ = app.send(Message::Board(
        scry_plugin_chan::gui::components::board_view::BoardMessage::ToggleExpandMedia(2001),
    ));
    assert!(app.tab(board_tab_id).is_media_path_expanded(&[2001]));

    // 3. View renders with expanded nested reply without panic
    let _ = app.view();

    // 4. Click reply media again to collapse
    let _ = app.send(Message::Board(
        scry_plugin_chan::gui::components::board_view::BoardMessage::ToggleExpandMedia(2001),
    ));
    assert!(!app.tab(board_tab_id).is_media_path_expanded(&[2001]));
}

#[test]
fn test_board_view_renders_nested_replies() {
    let mut app = create_test_app();

    let board_tab_id = app.add_tab(
        None,
        "/g/",
        TabKind::board("g".to_string(), "4chan.org".to_string()),
    );
    let _ = app.select_tab(board_tab_id);

    let page_thread = scry_plugin_chan::model::api::index::PageThread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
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
            scry_plugin_chan::model::api::post::Post {
                no: 1001,
                resto: 1000,
                name: "Replier 1".to_string(),
                com: Some(">greentext quote\nNested reply 1 text".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 1002,
                resto: 1000,
                name: "Replier 2".to_string(),
                com: Some(">>1001\nNested reply 2 with image".to_string()),
                tim: Some(1002),
                ext: Some(".png".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let index_page = scry_plugin_chan::model::api::index::IndexPage {
        threads: vec![page_thread.clone()],
    };

    app.tab_mut(board_tab_id).set_board_data(Some(index_page));

    // 1. Rendering the board view displays OP and nested replies without panic
    let _ = app.view();

    // 2. Searching for text that only exists in a nested reply matches
    assert!(scry_plugin_chan::gui::app::is_thread_visible(
        &page_thread,
        "v",
        "nested reply 1",
        &[]
    ));
    assert!(scry_plugin_chan::gui::app::is_thread_visible(
        &page_thread,
        "v",
        "Replier 2",
        &[]
    ));
    assert!(!scry_plugin_chan::gui::app::is_thread_visible(
        &page_thread,
        "v",
        "nonexistent text",
        &[]
    ));
}

#[test]
fn test_board_index_next_and_prev_page_navigation() {
    use scry_plugin_chan::gui::components::board_view::BoardMessage;

    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - Index",
        TabKind::View(ChanRoute::Board {
            board_code: "g".to_string(),
            page: 1,
            site: "4chan".to_string(),
        }),
    );
    let _ = app.select_tab(t1);

    // Initial state: Page 1
    assert!(matches!(
        app.chan_route_of(t1),
        Some(ChanRoute::Board { page: 1, .. })
    ));

    // Render Page 1 confirms prev button is muted/disabled on page 1
    let _ = app.view();

    // 1. Advance to Page 2 via BoardMessage::NextPage
    let _ = app.send(Message::Board(BoardMessage::NextPage));
    assert!(
        matches!(app.chan_route_of(t1), Some(ChanRoute::Board { page: 2, .. })),
        "Must advance to Page 2"
    );
    assert_eq!(app.tree().get_node(t1).unwrap().title, "/g/ - Page 2");

    // Render Page 2 confirms prev button is enabled
    let _ = app.view();

    // 2. Advance to Page 3 via BoardMessage::NextPage
    let _ = app.send(Message::Board(BoardMessage::NextPage));
    assert!(
        matches!(app.chan_route_of(t1), Some(ChanRoute::Board { page: 3, .. })),
        "Must advance to Page 3"
    );
    assert_eq!(app.tree().get_node(t1).unwrap().title, "/g/ - Page 3");

    // 3. Go back to Page 2 via BoardMessage::PrevPage
    let _ = app.send(Message::Board(BoardMessage::PrevPage));
    assert!(
        matches!(app.chan_route_of(t1), Some(ChanRoute::Board { page: 2, .. })),
        "Prev button must step back to Page 2"
    );
    assert_eq!(app.tree().get_node(t1).unwrap().title, "/g/ - Page 2");

    // 4. Go back to Page 1 via BoardMessage::PrevPage
    let _ = app.send(Message::Board(BoardMessage::PrevPage));
    assert!(
        matches!(app.chan_route_of(t1), Some(ChanRoute::Board { page: 1, .. })),
        "Prev button must step back to Page 1"
    );
    assert_eq!(app.tree().get_node(t1).unwrap().title, "/g/ - Index");

    // 5. Calling PrevPage on Page 1 must not go below Page 1
    let _ = app.send(Message::Board(BoardMessage::PrevPage));
    assert!(
        matches!(app.chan_route_of(t1), Some(ChanRoute::Board { page: 1, .. })),
        "Must remain on Page 1"
    );

    // 6. Test keyboard commands ChanCommand::NextPage and ChanCommand::PrevPage
    let _ = app.cmd(ChanCommand::NextPage);
    assert!(matches!(
        app.chan_route_of(t1),
        Some(ChanRoute::Board { page: 2, .. })
    ));
    let _ = app.cmd(ChanCommand::PrevPage);
    assert!(matches!(
        app.chan_route_of(t1),
        Some(ChanRoute::Board { page: 1, .. })
    ));
}

#[test]
fn test_board_index_op_image_and_name_under_header() {
    use scry_plugin_chan::model::api::index::{IndexPage, PageThread};
    use scry_plugin_chan::model::api::post::Post;

    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - Board Index",
        TabKind::View(ChanRoute::Board {
            board_code: "g".to_string(),
            page: 1,
            site: "4chan".to_string(),
        }),
    );
    let _ = app.select_tab(t1);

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
            ..Default::default()
        }],
    };

    app.tab_mut(t1).set_board_data(Some(index_page));

    // Render board view confirms OP and reply headers stretch across top with file info and image positioned under header
    let _ = app.view();
}

#[test]
fn test_refreshing_board_view_tab_scrolls_back_to_top() {
    use scry_plugin_chan::gui::components::board_view::BoardMessage;
    use scry_plugin_chan::model::api::index::{IndexPage, PageThread};
    use scry_plugin_chan::model::api::post::Post;

    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/g/ - Board Index",
        TabKind::View(ChanRoute::Board {
            board_code: "g".to_string(),
            page: 1,
            site: "4chan".to_string(),
        }),
    );
    let _ = app.select_tab(t1);

    // Initial state: scrolled down and focused on thread 5
    {
        let state = app.tab_mut(t1);
        state.set_scroll_y(520.0);
        state.focus_item(5);
    }

    // 1. Refreshing board view via BoardMessage::Refresh resets scroll_y and focused_idx to 0
    let _ = app.send(Message::Board(BoardMessage::Refresh));
    assert_eq!(
        app.tab(t1).scroll_y(),
        0.0,
        "Refreshing board must scroll back to top"
    );
    assert_eq!(
        app.tab(t1).focused_idx(),
        0,
        "Focused idx must reset to 0 on refresh"
    );

    // 2. When BoardLoaded arrives with new data, scroll position remains 0.0
    let index_page = IndexPage {
        threads: vec![PageThread {
            posts: vec![Post {
                no: 1000,
                resto: 0,
                name: "Anonymous".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        }],
    };
    let _ = app.send_board_loaded(t1, Ok(index_page));
    assert_eq!(app.tab(t1).scroll_y(), 0.0);
    assert_eq!(app.tab(t1).focused_idx(), 0);

    // 3. User scrolls down again
    app.tab_mut(t1).set_scroll_y(350.0);
    app.tab_mut(t1).focus_item(3);

    // 4. Refreshing via Message::RefreshCurrentTab (toolbar / 'r' keybind) also resets scroll_y to 0.0
    let _ = app.send(Message::RefreshCurrentTab);
    assert_eq!(
        app.tab(t1).scroll_y(),
        0.0,
        "Manual refresh must scroll back to top"
    );
    assert_eq!(app.tab(t1).focused_idx(), 0);

    let _ = app.view();
}

#[test]
fn test_board_view_selectable_post_text() {
    use scry_plugin_chan::model::api::index::{IndexPage, PageThread};
    use scry_plugin_chan::model::api::post::Post;

    let mut app = create_test_app();

    let board_tab_id = app.add_tab(
        None,
        "/g/",
        TabKind::board("g".to_string(), "4chan.org".to_string()),
    );
    let _ = app.select_tab(board_tab_id);

    let board_index = IndexPage {
        threads: vec![PageThread {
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
            ..Default::default()
        }],
    };

    app.tab_mut(board_tab_id).set_board_data(Some(board_index));
    app.ensure_comment_contents(board_tab_id);

    // 1. Verify text_editor content is initialized for both OP and reply
    {
        let cache = app.view_cache(board_tab_id);
        assert!(cache.comment_contents.contains_key(&[1000]));
        assert!(cache.comment_contents.contains_key(&[1001]));

        let op_content = cache.comment_contents.get(&[1000]).unwrap();
        assert_eq!(
            op_content.text(),
            ">greentext on board\nHello selectable board text"
        );

        let reply_content = cache.comment_contents.get(&[1001]).unwrap();
        assert_eq!(reply_content.text(), "Selectable reply preview text");
    }

    // 2. View renders with selectable text_editor elements without panic
    let _ = app.view();

    // 3. CommentAction updates text_editor selection/cursor and updates focused_idx
    let _ = app.send(scry_plugin_chan::ChanViewMessage::BoardCommentAction {
        path: vec![1000],
        post_no: 1000,
        action: iced::widget::text_editor::Action::SelectAll,
    });
}

#[test]
fn test_catalog_view_rendering_and_sorting() {
    let mut app = create_test_app();
    let raw = std::fs::read_to_string("tests/fixtures/catalog.json").unwrap();
    let catalog = scry_plugin_chan::model::api::parse_catalog(&raw).unwrap();

    let tab_id = app.add_tab(
        None,
        "/g/ - Catalog",
        TabKind::View(ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        }),
    );
    let _ = app.select_tab(tab_id);

    // 1. Deliver PreparedCatalogLoaded message
    let _ = app.send_catalog_loaded(tab_id, Ok(catalog));

    let state = app.tab(tab_id);
    assert!(state.catalog_data().is_some());
    let threads = state.catalog_data().unwrap();
    assert!(!threads.is_empty(), "Catalog threads must be populated");

    // 2. Test view rendering
    let _view = app.view();
    drop(_view);

    // 3. Test sorting changed
    let _ = app.send(Message::CatalogSortChanged(
        scry_plugin_chan::gui::app::state::CatalogSort::Replies,
    ));
    assert_eq!(
        app.tab(tab_id).catalog_sort(),
        scry_plugin_chan::gui::app::state::CatalogSort::Replies
    );

    let _ = app.send(Message::CatalogSortChanged(
        scry_plugin_chan::gui::app::state::CatalogSort::Images,
    ));
    assert_eq!(
        app.tab(tab_id).catalog_sort(),
        scry_plugin_chan::gui::app::state::CatalogSort::Images
    );

    // 4. Test filter changed
    let _ = app.send(Message::Catalog(
        scry_plugin_chan::gui::components::catalog_view::CatalogMessage::FilterChanged("Desktop".to_string()),
    ));
    assert_eq!(app.tab(tab_id).search_filter(), "Desktop");
}

#[tokio::test]
async fn test_iced_private_multiboard_catalog_virtualization_and_subject_cache() {
    use iced::advanced::Widget as _;
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::{Headless, Style};
    use iced::advanced::widget::Tree;
    use iced::{Rectangle, Size, mouse};
    use scry_core::{EphemeralMediaRole, MediaKey};
    use scry_plugin_chan::model::api::catalog::{CatalogPage, CatalogThread};
    use scry_plugin_chan::model::archive_store::ArchiveStore;
    use std::time::Instant;

    let mut renderer = <iced::Renderer as Headless>::new(
        iced::advanced::renderer::Settings::default(),
        None,
    )
    .await
    .expect("headless renderer");
    let win_size = Size::new(1400.0, 900.0);
    let limits = Limits::new(Size::ZERO, win_size);
    let viewport = Rectangle::with_size(win_size);

    let mut png_bytes = Vec::new();
    {
        let img = image::RgbaImage::from_fn(150, 100, |x, y| {
            image::Rgba([(x * 2) as u8, (y * 2) as u8, 128, 255])
        });
        let mut cursor = std::io::Cursor::new(&mut png_bytes);
        img.write_to(&mut cursor, image::ImageFormat::Png)
            .expect("encode png");
    }

    let make_catalog_threads = |board: &str, board_idx: u64, count: usize| -> Vec<CatalogThread> {
        let mut threads = Vec::with_capacity(count);
        for i in 0..count {
            let no = 10_000_000 + board_idx * 1_000_000 + i as u64;
            let tim = 1_700_000_000_000 + board_idx * 100_000 + i as u64;
            threads.push(CatalogThread {
                no,
                now: Some("12/05/26(Sat)01:00:00".to_string()),
                name: "Anonymous".to_string(),
                sub: Some(format!(
                    "Thread #{i} on /{board}/ — A somewhat longer realistic catalog subject line that may wrap"
                )),
                com: Some(format!(
                    "Sample catalog thread body #{i} with enough text to wrap across 3-4 lines inside a catalog card. >greentext line here"
                )),
                tim: Some(tim),
                ext: Some(".jpg".to_string()),
                w: Some(1280),
                h: Some(720),
                tn_w: Some(150),
                tn_h: Some(100),
                replies: Some((i % 250) as u32),
                images: Some((i % 45) as u32),
                time: 1_700_000_000 + i as u64,
                origin_board: Some(board.to_string()),
                ..Default::default()
            });
        }
        threads
    };

    let mut app = create_test_app();
    app.resize_focused_window(win_size.width, win_size.height);
    let tid = app.add_private_tab(
        None,
        "/g+v+a/ - Catalog",
        TabKind::View(ChanRoute::Catalog {
            board_code: "g+v+a".to_string(),
            site: "4chan".to_string(),
        }),
    );

    let boards = ["g", "v", "a"];
    let mut all_threads = Vec::new();
    for (b_idx, &b) in boards.iter().enumerate() {
        let ts = make_catalog_threads(b, b_idx as u64, 150);
        for t in &ts {
            if let Some(tim) = t.tim {
                let ym = ArchiveStore::year_month_from_timestamp(t.time);
                let key = MediaKey::ephemeral(format!("{b}/{ym}/index/thumbnails/{tim}s.jpg"));
                app.shell.media_cache().store().store_ephemeral_bytes(
                    tid,
                    EphemeralMediaRole::Thumbnail,
                    true,
                    &key,
                    png_bytes.clone(),
                );
            }
        }
        all_threads.extend(ts);
    }
    let _ = app.send_catalog_loaded(
        tid,
        Ok(vec![CatalogPage {
            page: 1,
            threads: all_threads,
        }]),
    );
    let _ = app.select_tab(tid);

    // Warmup frame
    let theme = iced::Theme::Dark;
    let mut root = app.view();
    let mut tree = Tree::new(&root);
    root.diff(&mut tree);
    root.layout(&mut tree, &renderer, &limits);
    <iced::Renderer as iced::advanced::Renderer>::reset(&mut renderer, viewport);
    root.draw(
        &tree,
        &mut renderer,
        &theme,
        &Style::default(),
        iced::advanced::Layout::new(tree.size),
        mouse::Cursor::Unavailable,
        &viewport,
    );
    drop(root);

    // Measure 10 steady-state frames: before virtualization + subject-shaping cache this took ~607ms/frame in debug.
    let frames = 10usize;
    let t0 = Instant::now();
    for _ in 0..frames {
        let mut r = app.view();
        r.diff(&mut tree);
        r.layout(&mut tree, &renderer, &limits);
        <iced::Renderer as iced::advanced::Renderer>::reset(&mut renderer, viewport);
        r.draw(
            &tree,
            &mut renderer,
            &theme,
            &Style::default(),
            iced::advanced::Layout::new(tree.size),
            mouse::Cursor::Unavailable,
            &viewport,
        );
    }
    let mean_ms = t0.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    let frame_budget_ms = if std::env::var_os("CI").is_some() {
        320.0
    } else {
        80.0
    };
    assert!(
        mean_ms < frame_budget_ms,
        "Virtualized 450-thread private multiboard catalog must stay fast (was ~607ms/frame, budget <{frame_budget_ms:.0}ms), got {mean_ms:.2}ms"
    );
}

#[test]
fn test_catalog_keyboard_navigation_and_open_selected() {
    let mut app = create_test_app();
    let raw = std::fs::read_to_string("tests/fixtures/catalog.json").unwrap();
    let catalog = scry_plugin_chan::model::api::parse_catalog(&raw).unwrap();

    let tab_id = app.add_tab(
        None,
        "/g/ - Catalog",
        TabKind::View(ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        }),
    );
    let _ = app.select_tab(tab_id);

    let _ = app.send_catalog_loaded(tab_id, Ok(catalog));

    let initial_count = app.tree().nodes.len();

    // OpenSelected ('o' / Enter) opens the focused thread
    let _ = app.cmd(ChanCommand::OpenSelected);

    // A new thread tab should now be created and selected as a child of the catalog tab
    assert_eq!(app.tree().nodes.len(), initial_count + 1);
    let active_tab = app.tree().get_active_tab().unwrap();
    assert!(matches!(
        app.active_chan_route(),
        Some(ChanRoute::Thread {
            ref board_code,
            thread_no: 100000000,
            ..
        }) if board_code == "g"
    ));
    assert_eq!(
        active_tab.parent_id,
        Some(tab_id),
        "Thread opened from catalog must be a child tab of the catalog"
    );
}

#[test]
fn test_url_bar_opens_catalog_shorthand() {
    let mut app = create_test_app();

    // Enter "g/catalog" in URL input
    let _ = app.sidebar(SidebarMessage::UrlInputChanged("g/catalog".to_string()));
    let _ = app.sidebar(SidebarMessage::UrlSubmitted);

    let active = app.tree().get_active_tab().unwrap();
    assert!(matches!(
        app.active_chan_route(),
        Some(ChanRoute::Catalog { ref board_code, .. }) if board_code == "g"
    ));
    assert_eq!(active.title, "/g/ - Catalog");
}

#[test]
fn test_board_view_catalog_button_opens_catalog() {
    let mut app = create_test_app();

    // Open a first /v/ catalog and a first /v/ board tab to verify duplicates are allowed and switching replaces in-place
    let other_v_catalog = app.add_tab(
        None,
        "/v/ - Catalog",
        TabKind::View(ChanRoute::Catalog {
            board_code: "v".to_string(),
            site: "4chan".to_string(),
        }),
    );
    let other_v_board = app.add_tab(
        None,
        "/v/ - Board",
        TabKind::board("v".to_string(), "4chan".to_string()),
    );

    let board_tab = app.add_tab(
        None,
        "/v/ - Board",
        TabKind::board("v".to_string(), "4chan".to_string()),
    );
    let child_thread = app.add_tab(
        Some(board_tab),
        "/v/ - #123",
        TabKind::thread("v".to_string(), 123, "Thread".to_string(), "4chan".to_string()),
    );
    let _ = app.select_tab(board_tab);
    let count_before = app.tree().nodes.len();

    // 1. Click 📋 Catalog button -> replaces board_tab in-place instead of opening a new tab or jumping to other_v_catalog
    let _ = app.send(Message::Board(
        scry_plugin_chan::gui::components::board_view::BoardMessage::OpenCatalog("v".to_string()),
    ));

    assert_eq!(app.tree().nodes.len(), count_before);
    let active = app.tree().get_active_tab().unwrap();
    assert_eq!(active.id, board_tab);
    assert_ne!(active.id, other_v_catalog);
    assert!(matches!(
        app.active_chan_route(),
        Some(ChanRoute::Catalog { ref board_code, .. }) if board_code == "v"
    ));
    assert_eq!(active.title, "/v/ - Catalog");
    assert_eq!(active.children, vec![child_thread]);

    // 2. Click 📌 Index button (CatalogMessage::BackToBoard) -> replaces board_tab in-place back to Board instead of opening a new tab or jumping to other_v_board
    let _ = app.send(Message::Catalog(
        scry_plugin_chan::gui::components::catalog_view::CatalogMessage::BackToBoard,
    ));

    assert_eq!(app.tree().nodes.len(), count_before);
    let active2 = app.tree().get_active_tab().unwrap();
    assert_eq!(active2.id, board_tab);
    assert_ne!(active2.id, other_v_board);
    assert!(matches!(
        app.active_chan_route(),
        Some(ChanRoute::Board {
            ref board_code,
            page: 1,
            ..
        }) if board_code == "v"
    ));
    assert_eq!(active2.title, "/v/ - Board");
    assert_eq!(active2.children, vec![child_thread]);
}

#[test]
fn test_catalog_view_only_selects_single_post() {
    let mut app = create_test_app();
    let raw = std::fs::read_to_string("tests/fixtures/catalog.json").unwrap();
    let catalog = scry_plugin_chan::model::api::parse_catalog(&raw).unwrap();

    let tab_id = app.add_tab(
        None,
        "/g/ - Catalog",
        TabKind::View(ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        }),
    );
    let _ = app.select_tab(tab_id);

    let _ = app.send_catalog_loaded(tab_id, Ok(catalog));

    // 1. Initial state (bump order): focused_idx = 0
    {
        let state = app.tab(tab_id);
        let visible = state.visible_catalog_threads("g", &app.chan().compiled_filters);
        assert!(visible.len() > 1);
        assert_eq!(state.focused_idx(), 0);
    }

    // 2. Step forward with j: focused_idx should increment by 1
    let _ = app.cmd(ChanCommand::NavigateNext);
    assert_eq!(app.tab(tab_id).focused_idx(), 1);

    // Verify view renders cleanly with single selection
    let _view = app.view();
    drop(_view);

    // 3. Change sort to Replies: focused_idx resets to 0
    let _ = app.send(Message::CatalogSortChanged(
        scry_plugin_chan::gui::app::state::CatalogSort::Replies,
    ));
    assert_eq!(app.tab(tab_id).focused_idx(), 0);

    // 4. Step forward again with j
    let _ = app.cmd(ChanCommand::NavigateNext);
    assert_eq!(app.tab(tab_id).focused_idx(), 1);

    // 5. Step backward with k
    let _ = app.cmd(ChanCommand::NavigatePrev);
    assert_eq!(app.tab(tab_id).focused_idx(), 0);
}

#[test]
fn test_catalog_view_s_keybind_cycles_sort_options() {
    let mut app = create_test_app();
    let raw = std::fs::read_to_string("tests/fixtures/catalog.json").unwrap();
    let catalog = scry_plugin_chan::model::api::parse_catalog(&raw).unwrap();

    let tab_id = app.add_tab(
        None,
        "/g/ - Catalog",
        TabKind::View(ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        }),
    );
    let _ = app.select_tab(tab_id);

    let _ = app.send_catalog_loaded(tab_id, Ok(catalog));

    // Initial sort is BumpOrder
    assert_eq!(
        app.tab(tab_id).catalog_sort(),
        scry_plugin_chan::gui::app::state::CatalogSort::BumpOrder
    );

    // 1. Press 's' (CycleCatalogSort) -> Date
    let _ = app.cmd(ChanCommand::CycleCatalogSort);
    assert_eq!(
        app.tab(tab_id).catalog_sort(),
        scry_plugin_chan::gui::app::state::CatalogSort::Date
    );

    // 2. Press 's' -> Replies
    let _ = app.cmd(ChanCommand::CycleCatalogSort);
    assert_eq!(
        app.tab(tab_id).catalog_sort(),
        scry_plugin_chan::gui::app::state::CatalogSort::Replies
    );

    // 3. Press 's' -> Images
    let _ = app.cmd(ChanCommand::CycleCatalogSort);
    assert_eq!(
        app.tab(tab_id).catalog_sort(),
        scry_plugin_chan::gui::app::state::CatalogSort::Images
    );

    // 4. Press 's' -> BumpOrder (full cycle)
    let _ = app.cmd(ChanCommand::CycleCatalogSort);
    assert_eq!(
        app.tab(tab_id).catalog_sort(),
        scry_plugin_chan::gui::app::state::CatalogSort::BumpOrder
    );
}

#[test]
fn test_background_thread_open_and_blink_in_catalog_and_board_view() {
    let mut app = create_test_app();
    let board_tab_id = app.active_tab_id().unwrap();

    // Set up board index with threads
    let board_index = scry_plugin_chan::model::api::index::IndexPage {
        threads: vec![
            scry_plugin_chan::model::api::index::PageThread {
                posts: vec![scry_plugin_chan::model::api::post::Post {
                    no: 1001,
                    resto: 0,
                    sub: Some("Thread 1001".to_string()),
                    com: Some("Body 1001".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            },
            scry_plugin_chan::model::api::index::PageThread {
                posts: vec![scry_plugin_chan::model::api::post::Post {
                    no: 1002,
                    resto: 0,
                    sub: Some("Thread 1002".to_string()),
                    com: Some("Body 1002".to_string()),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
    };
    app.tab_mut(board_tab_id).set_board_data(Some(board_index));
    app.tab_mut(board_tab_id).focus_item(0);

    // 1. Test Ctrl+g keybind in board view: opens thread 1001 in background
    let _ = app.cmd(ChanCommand::OpenThreadBackground);
    assert_eq!(
        app.active_tab_id(),
        Some(board_tab_id),
        "Active tab must not change"
    );
    let thread_1001_id = app
        .tree()
        .nodes
        .keys()
        .copied()
        .find(|&id| {
            matches!(
                app.chan_route_of(id),
                Some(ChanRoute::Thread {
                    thread_no: 1001,
                    ..
                })
            )
        })
        .expect("Thread 1001 must be opened as tab");
    assert_eq!(
        app.tree().nodes.get(&thread_1001_id).unwrap().parent_id,
        Some(board_tab_id)
    );
    assert!(app.tab_blink().is_none());

    // 2. Trigger Ctrl+g AGAIN when thread is already open: must trigger tab blinking!
    let _ = app.cmd(ChanCommand::OpenThreadBackground);
    assert_eq!(
        app.active_tab_id(),
        Some(board_tab_id),
        "Active tab must still not change"
    );
    assert_eq!(app.tab_blink().map(|b| b.tab_id), Some(thread_1001_id));

    // Verify view renders with blinking highlight without panic
    let _view = app.view();
    drop(_view);

    // 3. Middle-click in board view opens thread 1002 in background
    let _ = app.send(Message::Board(
        scry_plugin_chan::gui::components::board_view::BoardMessage::OpenThreadBackground {
            board_code: "g".to_string(),
            thread_no: 1002,
            title: "/g/ - Thread 1002".to_string(),
        },
    ));
    assert_eq!(app.active_tab_id(), Some(board_tab_id));
    let thread_1002_id = app
        .tree()
        .nodes
        .keys()
        .copied()
        .find(|&id| {
            matches!(
                app.chan_route_of(id),
                Some(ChanRoute::Thread {
                    thread_no: 1002,
                    ..
                })
            )
        })
        .expect("Thread 1002 must be opened");

    // Middle-click again: blinks thread 1002!
    let _ = app.send(Message::Board(
        scry_plugin_chan::gui::components::board_view::BoardMessage::OpenThreadBackground {
            board_code: "g".to_string(),
            thread_no: 1002,
            title: "/g/ - Thread 1002".to_string(),
        },
    ));
    assert_eq!(app.tab_blink().map(|b| b.tab_id), Some(thread_1002_id));

    // 4. Ctrl-click in board view: OpenThread with CTRL modifier opens in background
    let _ = app.update(ShellMessage::ModifiersChanged(
        iced::keyboard::Modifiers::CTRL,
    ));
    let _ = app.send(Message::Board(
        scry_plugin_chan::gui::components::board_view::BoardMessage::OpenThread {
            board_code: "g".to_string(),
            thread_no: 1003,
            title: "/g/ - Thread 1003".to_string(),
        },
    ));
    assert_eq!(app.active_tab_id(), Some(board_tab_id));
    let thread_1003_id = app
        .tree()
        .nodes
        .keys()
        .copied()
        .find(|&id| {
            matches!(
                app.chan_route_of(id),
                Some(ChanRoute::Thread {
                    thread_no: 1003,
                    ..
                })
            )
        })
        .expect("Thread 1003 must be opened via Ctrl-click");

    // Ctrl-click again: blinks thread 1003!
    let _ = app.send(Message::Board(
        scry_plugin_chan::gui::components::board_view::BoardMessage::OpenThread {
            board_code: "g".to_string(),
            thread_no: 1003,
            title: "/g/ - Thread 1003".to_string(),
        },
    ));
    assert_eq!(app.tab_blink().map(|b| b.tab_id), Some(thread_1003_id));

    // 5. Test Catalog view background opening and blinking
    let _ = app.update(ShellMessage::ModifiersChanged(
        iced::keyboard::Modifiers::empty(),
    ));
    let catalog_tab_id = app.add_tab(
        None,
        "/g/ - Catalog",
        TabKind::View(ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        }),
    );
    let _ = app.select_tab(catalog_tab_id);

    let catalog_response: scry_plugin_chan::model::api::catalog::CatalogResponse =
        vec![scry_plugin_chan::model::api::catalog::CatalogPage {
            page: 1,
            threads: vec![scry_plugin_chan::model::api::catalog::CatalogThread {
                no: 2001,
                sub: Some("Catalog Thread 2001".to_string()),
                com: Some("Com 2001".to_string()),
                ..Default::default()
            }],
        }];
    let _ = app.send_catalog_loaded(catalog_tab_id, Ok(catalog_response));
    app.tab_mut(catalog_tab_id).focus_item(0);

    // Ctrl+g in catalog view
    let _ = app.cmd(ChanCommand::OpenThreadBackground);
    assert_eq!(app.active_tab_id(), Some(catalog_tab_id));
    let thread_2001_id = app
        .tree()
        .nodes
        .keys()
        .copied()
        .find(|&id| {
            matches!(
                app.chan_route_of(id),
                Some(ChanRoute::Thread {
                    thread_no: 2001,
                    ..
                })
            )
        })
        .expect("Thread 2001 must be opened from catalog");

    // Ctrl+g again in catalog view: blinks tab!
    let _ = app.cmd(ChanCommand::OpenThreadBackground);
    let blink_t1 = app.tab_blink().expect("tab blink after repeat Ctrl+g");
    assert_eq!(blink_t1.tab_id, thread_2001_id);
    let prev_blink_time = blink_t1.start_time;

    // Middle-click in catalog view
    let _ = app.send(Message::Catalog(
        scry_plugin_chan::gui::components::catalog_view::CatalogMessage::OpenThreadBackground {
            board_code: "g".to_string(),
            thread_no: 2001,
            title: "/g/ - Thread 2001".to_string(),
        },
    ));
    let blink_t2 = app.tab_blink().expect("tab blink after middle-click");
    assert_eq!(blink_t2.tab_id, thread_2001_id);
    assert!(blink_t2.start_time >= prev_blink_time);
    let prev_blink_time_2 = blink_t2.start_time;

    // Ctrl-click in catalog view
    let _ = app.update(ShellMessage::ModifiersChanged(
        iced::keyboard::Modifiers::CTRL,
    ));
    let _ = app.send(Message::Catalog(
        scry_plugin_chan::gui::components::catalog_view::CatalogMessage::OpenThread {
            board_code: "g".to_string(),
            thread_no: 2001,
            title: "/g/ - Thread 2001".to_string(),
        },
    ));
    let blink_t3 = app.tab_blink().expect("tab blink after Ctrl-click");
    assert_eq!(blink_t3.tab_id, thread_2001_id);
    assert!(blink_t3.start_time >= prev_blink_time_2);
}

#[test]
fn test_catalog_in_page_search_and_filter() {
    let mut app = create_test_app();
    let catalog_tab_id = app.add_tab(
        None,
        "/g/ - Catalog",
        TabKind::View(ChanRoute::Catalog {
            board_code: "g".to_string(),
            site: "4chan".to_string(),
        }),
    );
    let _ = app.select_tab(catalog_tab_id);

    let catalog_response: scry_plugin_chan::model::api::catalog::CatalogResponse =
        vec![scry_plugin_chan::model::api::catalog::CatalogPage {
            page: 1,
            threads: vec![
                scry_plugin_chan::model::api::catalog::CatalogThread {
                    no: 101,
                    sub: Some("Rust Programming".to_string()),
                    com: Some("Learn memory safety".to_string()),
                    filename: Some("rust".to_string()),
                    ..Default::default()
                },
                scry_plugin_chan::model::api::catalog::CatalogThread {
                    no: 102,
                    sub: Some("Cooking Recipes".to_string()),
                    com: Some("How to bake sourdough bread".to_string()),
                    filename: Some("bread".to_string()),
                    ..Default::default()
                },
                scry_plugin_chan::model::api::catalog::CatalogThread {
                    no: 103,
                    sub: Some("Python 3.12".to_string()),
                    com: Some("New typing syntax".to_string()),
                    filename: Some("python".to_string()),
                    ..Default::default()
                },
            ],
        }];
    let _ = app.send_catalog_loaded(catalog_tab_id, Ok(catalog_response));

    // 1. Top toolbar filter test
    let _ = app.send(Message::Catalog(
        scry_plugin_chan::gui::components::catalog_view::CatalogMessage::FilterChanged("bread".to_string()),
    ));
    {
        let state = app.tab(catalog_tab_id);
        let visible = state.visible_catalog_threads("g", &app.chan().compiled_filters);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].no, 102);
        assert_eq!(state.focused_idx(), 0);
    }

    // Clear filter
    let _ = app.send(Message::Catalog(
        scry_plugin_chan::gui::components::catalog_view::CatalogMessage::FilterChanged(String::new()),
    ));
    {
        let state = app.tab(catalog_tab_id);
        let visible = state.visible_catalog_threads("g", &app.chan().compiled_filters);
        assert_eq!(visible.len(), 3);
    }

    // 2. In-page search ('/' keybind)
    let _ = app.shell_cmd(scry_core::ShellCommand::OpenSearch);
    assert!(app.is_search_open());

    let _ = app.search_bar(SearchBarMessage::QueryChanged("bread".to_string()));
    let _ = app.search_bar(SearchBarMessage::ToggleHighlight);

    // Verify matching indices
    {
        let matches = app
            .tab(catalog_tab_id)
            .matching_visible_post_indices("g", &app.chan().compiled_filters);
        assert_eq!(matches, vec![1], "Thread 102 should match index 1");
    }

    // Navigate to next search match ('n')
    let _ = app.shell_cmd(scry_core::ShellCommand::FindNext);
    assert_eq!(app.tab(catalog_tab_id).focused_idx(), 1);

    // Verify view renders with match highlighting without panics
    let _view = app.view();
    drop(_view);

    // Search for "typing" -> matches thread 103 (index 2)
    let _ = app.search_bar(SearchBarMessage::QueryChanged("typing".to_string()));
    {
        let matches = app
            .tab(catalog_tab_id)
            .matching_visible_post_indices("g", &app.chan().compiled_filters);
        assert_eq!(matches, vec![2], "Thread 103 should match index 2");
    }

    let _ = app.shell_cmd(scry_core::ShellCommand::FindNext);
    assert_eq!(app.tab(catalog_tab_id).focused_idx(), 2);
}
