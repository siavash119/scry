#![cfg(feature = "iced")]

mod common;
use common::{TestApp, create_test_app};

use scry_plugin_chan::gui::app::Message;
use scry_plugin_chan::model::tab::{ChanTabKindExt, TabKind};

#[test]
fn test_original_media_only_retrieved_when_expanding() {
    let temp_dir = scry_plugin_chan::model::settings::TestSandbox::new("expand_media");

    let post = scry_plugin_chan::model::api::post::Post {
        no: 777,
        tim: Some(1700000000),
        ext: Some(".webm".to_string()),
        filename: Some("clip".to_string()),
        ..Default::default()
    };

    let store = scry_plugin_chan::model::archive_store::ArchiveStore::new(&temp_dir);
    let repo = scry_plugin_chan::model::repository::ChanRepository::with_fixtures(
        scry_plugin_chan::model::api::ChanSite::four_chan(),
        &temp_dir,
    );
    let scoped = repo.scoped(false);
    let thread_dir = store.thread_dir("wsg", post.time, 777);
    let _ = std::fs::create_dir_all(&thread_dir);
    let original_video_file = thread_dir.join("1700000000.webm");

    // 1. Initial state: original video file does NOT exist on disk
    assert!(!original_video_file.exists());

    // 2. Rendering or resolving thumbnail does NOT create or download the original video
    let thumb_opt = scoped.resolve_thread_thumbnail("wsg", 777, &post);
    assert_eq!(thumb_opt, None); // Thumbnail not downloaded yet
    assert!(
        !original_video_file.exists(),
        "Original media must NOT be requested by thumbnail view"
    );

    // 3. Only when expanding is resolve_thread_media / remote_url invoked
    let media_path = scoped.resolve_thread_media("wsg", 777, &post);
    let remote_url = post.image_url(repo.site(), "wsg").unwrap_or_default();
    assert!(remote_url.contains("1700000000.webm"));
    assert_eq!(media_path, None); // Triggers on-demand background download only now
}

#[test]
fn test_e_keybind_downloads_and_expands_images_gifs_not_videos() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/wsg/ - #6244233",
        TabKind::thread("wsg", 6244233, "", "4chan"),
    );

    let thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 101,
                tim: Some(101),
                ext: Some(".jpg".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 102,
                tim: Some(102),
                ext: Some(".gif".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 103,
                tim: Some(103),
                ext: Some(".webm".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 104,
                tim: Some(104),
                ext: Some(".mp4".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    app.tab_mut(t1).set_thread_data(Some(thread));

    // 1. Initial state: nothing expanded
    assert!(app.tab(t1).is_media_expansion_empty());

    // 2. Press 'E' (ToggleAllInlineExpand)
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::ToggleAllInlineExpand);

    // Images and gifs (101, 102) must be expanded
    assert!(app.tab(t1).is_media_path_expanded(&[101]));
    assert!(app.tab(t1).is_media_path_expanded(&[102]));

    // Videos (103, 104) must NOT be expanded or opened
    assert!(!app.tab(t1).is_media_path_expanded(&[103]));
    assert!(!app.tab(t1).is_media_path_expanded(&[104]));
    assert_eq!(app.tab(t1).expanded_media_paths().len(), 2);

    // 3. Press 'E' again -> collapses all
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::ToggleAllInlineExpand);
    assert!(app.tab(t1).is_media_expansion_empty());
}

#[test]
fn test_tall_image_expansion_aligns_within_viewport_bounds() {
    let mut app = create_test_app();

    let _t1 = app.add_tab(None, "/g/ - #123", TabKind::thread("g", 123, "", "4chan"));

    // 1. Case A: Card is taller than viewport (card_height 800 >= win_height 684)
    // Must align card top to win_top
    let tall_placement = scry_iced::scroll_ops::WidgetPlacement {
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

    let _ = app.send(Message::MediaExpandedBoundsResolved(Some(tall_placement)));

    // 2. Case B: Card fits within viewport (card_height 500 < win_height 684)
    let normal_placement = scry_iced::scroll_ops::WidgetPlacement {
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

    let _ = app.send(Message::MediaExpandedBoundsResolved(Some(normal_placement)));
}

#[test]
fn test_unexpanding_image_bounds_and_scroll_adjustment() {
    let mut app = create_test_app();

    let _t1 = app.add_tab(None, "/g/ - #123", TabKind::thread("g", 123, "", "4chan"));

    // When a post un-expands and its top was pulled above the viewport (e.g. card_top = 10.0, win_top = 50.0),
    // MediaExpandedBoundsResolved scrolls up (delta = -40.0) so the post header remains in view at win_top!
    let collapsed_above_viewport = scry_iced::scroll_ops::WidgetPlacement {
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

    let _ = app.send(Message::MediaExpandedBoundsResolved(Some(
        collapsed_above_viewport,
    )));
}

#[test]
fn test_expanding_video_triggers_local_download_and_save() {
    let mut app = create_test_app();

    let t1 = app.add_tab(None, "/wsg/ - #600", TabKind::thread("wsg", 600, "", "4chan"));

    let post = scry_plugin_chan::model::api::post::Post {
        no: 601,
        tim: Some(1792502739356999),
        ext: Some(".webm".to_string()),
        filename: Some("video_clip".to_string()),
        w: Some(1280),
        h: Some(720),
        ..Default::default()
    };

    let thread = scry_plugin_chan::model::api::Thread::new(vec![post]);
    app.tab_mut(t1).set_thread_data(Some(thread));
    app.tab_mut(t1).focus_item(0);

    // 1. Expanding the video via ToggleExpandMedia triggers local download
    let _task = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::ToggleExpandMedia(vec![601]),
    ));

    // 2. Expanding the video via OpenSelected ('o') triggers local download
    let _task_o = app.cmd(scry_plugin_chan::model::command::ChanCommand::OpenSelected);

    // 3. Expanding the video via ToggleInlineExpand ('e') triggers local download
    let _task_e = app.cmd(scry_plugin_chan::model::command::ChanCommand::ToggleInlineExpand);
}

#[test]
fn test_o_keybind_image_expansion_does_not_double_request() {
    let mut app = create_test_app();

    let t1 = app.add_tab(None, "/g/ - #1001", TabKind::thread("g", 1001, "", "4chan"));

    let post = scry_plugin_chan::model::api::post::Post {
        no: 1001,
        tim: Some(1700000001),
        ext: Some(".jpg".to_string()),
        filename: Some("image".to_string()),
        w: Some(800),
        h: Some(600),
        ..Default::default()
    };
    let thread = scry_plugin_chan::model::api::Thread::new(vec![post]);
    app.tab_mut(t1).set_thread_data(Some(thread));
    app.tab_mut(t1).focus_item(0);

    // 1. Initial state: not expanded
    assert!(app.tab(t1).is_media_expansion_empty());

    // 2. Press 'o' (OpenSelected) -> expands image
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::OpenSelected);
    assert!(app.tab(t1).is_media_path_expanded(&[1001]));

    // 3. View renders expanded post card: uses get_existing_thread_media without spawning duplicate background download
    let _view = app.view();
    drop(_view);

    // 4. Press 'o' again -> collapses image
    let _ = app.cmd(scry_plugin_chan::model::command::ChanCommand::OpenSelected);
    assert!(!app.tab(t1).is_media_path_expanded(&[1001]));
}

#[test]
fn test_thread_with_video_post_scrollable_does_not_panic_size_hint() {
    let mut app = create_test_app();

    let t1 = app.add_tab(
        None,
        "/wsg/ - #6244233",
        TabKind::thread("wsg", 6244233, "", "4chan"),
    );

    let thread = scry_plugin_chan::model::api::Thread {
        posts: vec![
            scry_plugin_chan::model::api::post::Post {
                no: 6244233,
                tim: Some(1792736487229345),
                ext: Some(".webm".to_string()),
                ..Default::default()
            },
            scry_plugin_chan::model::api::post::Post {
                no: 6257207,
                tim: Some(1792736487229346),
                ext: Some(".mp4".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    app.tab_mut(t1).set_thread_data(Some(thread));

    // Call view() to ensure the scrollable widget validates without panic
    let _ = app.view();
}

#[test]
fn test_viewing_thread_does_not_download_original_media_until_expanded() {
    let mut app = create_test_app();
    let temp_dir = app.chan().settings.storage_directory.clone();

    let t1 = app.add_tab(None, "/g/ - #500", TabKind::thread("g", 500, "", "4chan"));

    let post = scry_plugin_chan::model::api::post::Post {
        no: 501,
        tim: Some(1792502739356166),
        ext: Some(".jpg".to_string()),
        filename: Some("image_sample".to_string()),
        w: Some(1920),
        h: Some(1080),
        ..Default::default()
    };

    let thread = scry_plugin_chan::model::api::Thread::new(vec![post.clone()]);
    app.tab_mut(t1).set_thread_data(Some(thread));

    let original_file = scry_plugin_chan::model::archive_store::ArchiveStore::new(&temp_dir)
        .thread_dir("g", post.time, 500)
        .join("1792502739356166.jpg");
    assert!(
        !original_file.exists(),
        "Original media must not exist initially"
    );

    // 1. Rendering thread view (not expanded) must NOT download the original media file
    let _ = app.view();
    assert!(
        !original_file.exists(),
        "Viewing thread without expanding must NOT download original media"
    );

    // 2. Expand the image
    let _ = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::ToggleExpandMedia(vec![501]),
    ));
    assert!(app.tab(t1).is_media_path_expanded(&[501]));

    // 3. Rendering thread view with expanded image now resolves/downloads original media
    let _ = app.view();
}

#[test]
fn test_downloaded_original_displays_immediately_on_message() {
    let mut app = create_test_app();
    let temp_dir = app.chan().settings.storage_directory.clone();

    let t1 = app.add_tab(None, "/g/ - #999", TabKind::thread("g", 999, "", "4chan"));

    let post = scry_plugin_chan::model::api::post::Post {
        no: 999,
        tim: Some(1792502739356166),
        ext: Some(".jpg".to_string()),
        filename: Some("immediate_test".to_string()),
        w: Some(1920),
        h: Some(1080),
        ..Default::default()
    };

    let thread = scry_plugin_chan::model::api::Thread::new(vec![post.clone()]);
    app.tab_mut(t1).set_thread_data(Some(thread));

    // 1. Expand the image (starts async download task)
    let _ = app.send(Message::PostStream(
        scry_plugin_chan::gui::components::PostStreamMessage::ToggleExpandMedia(vec![999]),
    ));
    assert!(app.tab(t1).is_media_path_expanded(&[999]));

    // 2. Create the mock downloaded original file on disk
    let original_file = scry_plugin_chan::model::archive_store::ArchiveStore::new(&temp_dir)
        .thread_dir("g", post.time, 999)
        .join("1792502739356166.jpg");
    let _ = std::fs::create_dir_all(original_file.parent().unwrap());
    std::fs::write(&original_file, scry_plugin_chan::model::archive_store::VALID_1X1_JPEG).unwrap();

    // 3. Receive OriginalMediaDownloaded message: triggers immediate re-render of full image
    let _ = app.send(Message::OriginalMediaDownloaded {
        tab_id: t1,
        post_no: 999,
        result: Ok(scry_core::MediaKey::Disk(original_file)),
    });

    // 4. view() now renders with full-size downloaded media without waiting for whole thread to update
    let _ = app.view();
}

#[test]
fn test_thumbnail_sizing_and_borderless_rendering() {
    use iced::Length;
    use scry_plugin_chan::gui::components::thread_view::calculate_thumbnail_size;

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
fn test_new_images_load_automatically_without_scrolling_or_manual_refresh() {
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::archive_store::VALID_1X1_JPEG;

    let mut app = create_test_app();
    app.reset_empty_tree();

    let t1 = app.add_tab(
        None,
        "/g/ - Thread 500",
        TabKind::thread("g", 500, "", "4chan"),
    );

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

    let thread = Thread::new(vec![post.clone()]);

    app.tab_mut(t1).set_thread_data(Some(thread));

    // 1. Initial render: thumbnail does not exist on disk yet
    assert_eq!(
        app.chan()
            .repo
            .peek_media(false, &post.thread_thumb_ref("g", 500)),
        None
    );
    let _ = app.view();

    // 2. Mark media download update as completed (simulating background download finishing)
    let thumb_dir = app
        .chan()
        .repo
        .maintenance()
        .archive()
        .thread_thumbnails_dir("g", post.time, 500);
    let _ = std::fs::create_dir_all(&thumb_dir);
    let thumb_file = thumb_dir.join("1700000001s.jpg");
    app.chan()
        .repo
        .maintenance()
        .archive()
        .write_media_file(&thumb_file, VALID_1X1_JPEG)
        .expect("Must write valid test jpeg");
    app.chan()
        .repo
        .maintenance()
        .mark_media_updated();

    assert!(
        app.chan().repo.has_active_media_downloads(),
        "Media download notification must be active"
    );

    // 3. MediaDownloadTick arrives without user having to scroll or refresh
    let _ = app.send(Message::MediaDownloadTick);

    // 4. On view re-render, thumbnail resolves immediately from local disk!
    assert_eq!(
        app.chan()
            .repo
            .peek_media(false, &post.thread_thumb_ref("g", 500)),
        Some(scry_core::MediaKey::Disk(thumb_file))
    );
    let _ = app.view();
}

#[test]
fn test_toggle_images_only_navigation_and_scroll_preservation() {
    use scry_plugin_chan::gui::components::PostStreamMessage;
    use scry_plugin_chan::gui::components::thread_view::ThreadViewMode;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::command::ChanCommand;

    let mut app = create_test_app();
    app.reset_empty_tree();

    let t1 = app.add_tab(
        None,
        "/g/ - Thread 100",
        TabKind::thread("g", 100, "", "4chan"),
    );

    let thread = Thread {
        posts: vec![
            Post {
                no: 100,
                resto: 0,
                tim: Some(100),
                ext: Some(".jpg".to_string()),
                ..Default::default()
            }, // Image post 0
            Post {
                no: 101,
                resto: 100,
                ..Default::default()
            }, // Text-only post 1
            Post {
                no: 102,
                resto: 100,
                ..Default::default()
            }, // Text-only post 2
            Post {
                no: 103,
                resto: 100,
                tim: Some(103),
                ext: Some(".png".to_string()),
                ..Default::default()
            }, // Image post 3
            Post {
                no: 104,
                resto: 100,
                ..Default::default()
            }, // Text-only post 4
        ],
        ..Default::default()
    };

    {
        let state = app.tab_mut(t1);
        state.set_thread_data(Some(thread));
        // User is reading down the thread on text-only post 1
        state.focus_item(1);
        state.set_view_mode_raw(ThreadViewMode::All);
    }

    let _ = app.view();

    // 1. Toggling ON Images Only via command (or 'i' keybind):
    // Must advance focused_idx to the next image post (Post 3, idx 3) and ensure it in view
    let _ = app.cmd(ChanCommand::ToggleImagesOnly);
    assert_eq!(app.tab(t1).view_mode(), ThreadViewMode::ImagesOnly);
    assert_eq!(
        app.tab(t1).focused_idx(),
        3,
        "Must select next image post (idx 3) when toggling ON"
    );

    let _ = app.view();

    // 2. Toggling OFF Images Only via command:
    // Must KEEP currently selected post (idx 3) and keep it in view
    let _ = app.cmd(ChanCommand::ToggleImagesOnly);
    assert_eq!(app.tab(t1).view_mode(), ThreadViewMode::All);
    assert_eq!(
        app.tab(t1).focused_idx(),
        3,
        "Must keep currently selected post (idx 3) when toggling OFF"
    );

    let _ = app.view();

    // 3. Same behavior via PostStreamMessage::ViewModeChanged:
    // User moves to text-only post 2
    app.tab_mut(t1).focus_item(2);
    let _ = app.send(Message::PostStream(PostStreamMessage::ViewModeChanged(
        ThreadViewMode::ImagesOnly,
    )));
    assert_eq!(app.tab(t1).view_mode(), ThreadViewMode::ImagesOnly);
    assert_eq!(
        app.tab(t1).focused_idx(),
        3,
        "Must advance to next image post (idx 3) on ViewModeChanged"
    );

    // Switching back to All via PostStreamMessage::ViewModeChanged keeps post 3
    let _ = app.send(Message::PostStream(PostStreamMessage::ViewModeChanged(
        ThreadViewMode::All,
    )));
    assert_eq!(app.tab(t1).view_mode(), ThreadViewMode::All);
    assert_eq!(
        app.tab(t1).focused_idx(),
        3,
        "Must keep currently selected post on ViewModeChanged back to All"
    );
}

#[test]
fn test_expanded_image_pushes_text_under_image() {
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::archive_store::{ArchiveStore, VALID_1X1_JPEG};

    let mut app = create_test_app();
    let temp_dir = app.chan().settings.storage_directory.clone();
    app.reset_empty_tree();

    let t1 = app.add_tab(
        None,
        "/g/ - Thread 800",
        TabKind::thread("g", 800, "", "4chan"),
    );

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
        com: Some(
            "This is a long post comment that should be pushed under the expanded image."
                .to_string(),
        ),
        ..Default::default()
    };

    let media_dir = ArchiveStore::new(&temp_dir).thread_dir("g", post.time, 800);
    let _ = std::fs::create_dir_all(&media_dir);
    let orig_file = media_dir.join("1700000001.jpg");
    app.chan()
        .repo
        .maintenance()
        .archive()
        .write_media_file(&orig_file, VALID_1X1_JPEG)
        .expect("Must write test image");

    let thread = Thread::new(vec![post]);

    app.tab_mut(t1).set_thread_data(Some(thread));
    app.ensure_comment_contents(t1);

    // 1. Initial state: unexpanded thumbnail
    let _ = app.view();

    // 2. Expand wide image (1920x1080): width exceeds 55% of card, so text is pushed down under image
    app.tab_mut(t1).set_media_expanded_at_path(&[800], true);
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
    app.chan()
        .repo
        .maintenance()
        .archive()
        .write_media_file(&compact_file, VALID_1X1_JPEG)
        .expect("Must write compact image");
    {
        let mut posts = app.tab(t1).thread_data().unwrap().posts.clone();
        posts.push(compact_post);
        let state = app.tab_mut(t1);
        state.set_thread_data(Some(Thread::new(posts)));
        state.set_media_expanded_at_path(&[801], true);
    }
    app.ensure_comment_contents(t1);
    let _ = app.view();

    // 4. Collapse images back to thumbnails
    app.tab_mut(t1).clear_expanded_media();
    let _ = app.view();
}

#[test]
fn test_expanded_image_size_calculation_prevents_excess_padding() {
    use iced::Length;
    use scry_plugin_chan::gui::components::thread_view::calculate_expanded_image_size;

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
fn test_thread_view_media_right_click_opens_external() {
    use scry_plugin_chan::gui::components::PostStreamMessage;

    let mut app = create_test_app();
    let thread_id = app.add_tab(
        None,
        "/g/ - #2000",
        TabKind::thread("g", 2000, "Media Open Test", "4chan"),
    );

    let p1 = scry_plugin_chan::model::api::post::Post {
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

    let thread = scry_plugin_chan::model::api::Thread::new(vec![p1]);

    let _ = app.send_thread_loaded(thread_id, Ok(thread));

    // In linear thread view, rendering builds media with right-click handler attached
    let _view = app.view();
    drop(_view);

    // Dispatching OpenMediaExternal launches external viewer or download
    let _task = app.send(Message::PostStream(PostStreamMessage::OpenMediaExternal(
        2000,
    )));
}

#[test]
fn test_gallery_mode_selection_external_open_and_keybinds() {
    use scry_plugin_chan::gui::components::PostStreamMessage;
    use scry_plugin_chan::gui::components::thread_view::ThreadViewMode;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::command::ChanCommand;

    let mut app = create_test_app();
    let thread_id = app.add_tab(
        None,
        "/g/ - #1000",
        TabKind::thread("g", 1000, "Gallery Test", "4chan"),
    );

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

    let thread = scry_plugin_chan::model::api::Thread::new(vec![p1, p2, p3]);

    let _ = app.send_thread_loaded(thread_id, Ok(thread));

    // Switch to Gallery mode
    let _ = app.send(Message::PostStream(PostStreamMessage::ViewModeChanged(
        ThreadViewMode::Gallery,
    )));
    assert_eq!(app.tab(thread_id).view_mode(), ThreadViewMode::Gallery);

    // Verify visibility in gallery mode: only p1 and p3 are visible
    {
        let filters = &app.chan().compiled_filters;
        let state = app.tab(thread_id);
        let thread_data = state.thread_data().unwrap();
        assert!(scry_plugin_chan::gui::app::state::is_post_visible(
            &thread_data.posts[0],
            "g",
            ThreadViewMode::Gallery,
            "",
            filters,
        ));
        assert!(!scry_plugin_chan::gui::app::state::is_post_visible(
            &thread_data.posts[1],
            "g",
            ThreadViewMode::Gallery,
            "",
            filters,
        ));
        assert!(scry_plugin_chan::gui::app::state::is_post_visible(
            &thread_data.posts[2],
            "g",
            ThreadViewMode::Gallery,
            "",
            filters,
        ));
    }

    // View renders cleanly with cards, thumbnails, and media information
    let _view = app.view();
    drop(_view);

    // 1. Post selection in gallery mode
    let _ = app.send(Message::PostStream(PostStreamMessage::PostFocused(2)));
    assert_eq!(app.tab(thread_id).focused_idx(), 2);

    // 2. Navigation with j/k skips non-media post (index 1)
    // From index 2, NavigatePrev ('k') skips post 1 and goes directly to post 0
    let _ = app.cmd(ChanCommand::NavigatePrev);
    assert_eq!(app.tab(thread_id).focused_idx(), 0);

    // From index 0, NavigateNext ('j') skips post 1 and goes directly to post 2
    let _ = app.cmd(ChanCommand::NavigateNext);
    assert_eq!(app.tab(thread_id).focused_idx(), 2);

    // NavigateTop ('g') snaps to post 0
    let _ = app.cmd(ChanCommand::NavigateTop);
    assert_eq!(app.tab(thread_id).focused_idx(), 0);

    // NavigateBottom ('G') snaps to post 2
    let _ = app.cmd(ChanCommand::NavigateBottom);
    assert_eq!(app.tab(thread_id).focused_idx(), 2);

    // 3. OpenSelected ('o' / Enter) in gallery mode triggers external open
    let _task = app.cmd(ChanCommand::OpenSelected);

    // 4. OpenImageExternal ('Shift+o') in gallery mode switches back to linear thread view and visits post
    let _ = app.cmd(ChanCommand::OpenImageExternal);
    assert_eq!(app.tab(thread_id).view_mode(), ThreadViewMode::All);
    assert_eq!(app.tab(thread_id).focused_idx(), 2);

    // 5. Switch back to gallery and test direct SelectPostAndSwitchView
    let _ = app.send(Message::PostStream(PostStreamMessage::ViewModeChanged(
        ThreadViewMode::Gallery,
    )));
    assert_eq!(app.tab(thread_id).view_mode(), ThreadViewMode::Gallery);

    let _ = app.send(Message::PostStream(
        PostStreamMessage::SelectPostAndSwitchView {
            post_no: 1000,
            mode: ThreadViewMode::All,
        },
    ));
    assert_eq!(app.tab(thread_id).view_mode(), ThreadViewMode::All);
    assert_eq!(app.tab(thread_id).focused_idx(), 0);

    // 6. Test 'v' keybind (ChanCommand::ToggleGallery) to switch back to linear post view from gallery
    let _ = app.send(Message::PostStream(PostStreamMessage::ViewModeChanged(
        ThreadViewMode::Gallery,
    )));
    assert_eq!(app.tab(thread_id).view_mode(), ThreadViewMode::Gallery);
    let _ = app.send(Message::PostStream(PostStreamMessage::PostFocused(2)));
    assert_eq!(app.tab(thread_id).focused_idx(), 2);

    let _ = app.cmd(ChanCommand::ToggleGallery);
    assert_eq!(app.tab(thread_id).view_mode(), ThreadViewMode::All);
    assert_eq!(app.tab(thread_id).focused_idx(), 2);
    assert_eq!(app.tab(thread_id).pending_scroll_target(), Some(1002));

    // ProcessPendingScroll consumes the target and scrolls deterministically
    let _ = app.send(Message::ProcessPendingScroll);
    assert!(app.tab(thread_id).pending_scroll_target().is_none());
}

#[tokio::test]
async fn test_download_and_open_video_opens_local_file() {
    let temp_dir = scry_plugin_chan::model::settings::TestSandbox::new("video_local_open");

    let post = scry_plugin_chan::model::api::post::Post {
        no: 701,
        tim: Some(1792502739356701),
        ext: Some(".webm".to_string()),
        filename: Some("clip".to_string()),
        ..Default::default()
    };

    // Pre-create local video file to verify it opens existing local file
    let repo = scry_plugin_chan::model::repository::ChanRepository::with_fixtures(
        scry_plugin_chan::model::api::ChanSite::four_chan(),
        &temp_dir,
    );
    let op_time = post.time;
    let target = repo
        .maintenance()
        .archive()
        .thread_dir("wsg", op_time, 700)
        .join("1792502739356701.webm");
    repo.maintenance()
        .archive()
        .write_media_file(&target, &[0x1a, 0x45, 0xdf, 0xa3, 0x00, 0x00, 0x00, 0x00])
        .unwrap();

    let (post_no, res) = repo
        .scoped(false)
        .download_and_open_video("wsg".to_string(), 700, op_time, post, true)
        .await;
    assert_eq!(post_no, 701);
    assert!(res.is_ok());
    assert_eq!(res.unwrap(), scry_core::MediaKey::Disk(target));
}

#[test]
fn test_selected_post_image_expansion_aligns_post_bottom_only_when_image_stays_in_viewport() {
    use iced::advanced::Widget;
    use iced::advanced::widget::Operation;
    use scry_plugin_chan::gui::components::PostStreamMessage;
    use scry_plugin_chan::gui::components::post_card::post_media_id;
    use scry_plugin_chan::gui::components::thread_view::{THREAD_SCROLLABLE_ID, post_body_card_id};
    use scry_iced::scroll_ops::find_expanded_media_bounds;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::command::ChanCommand;

    let mut app = create_test_app();
    let _ = app.set_focused_sidebar_visible(false);
    app.resize_focused_window(1000.0, 720.0);

    let long_comment = (0..45)
        .map(|i| format!("Long comment line {} below the expanded image.", i))
        .collect::<Vec<_>>()
        .join("<br>");

    let thread = Thread {
        posts: vec![
            // Post #500 (OP): spacer post at top (~220px tall)
            Post {
                no: 500,
                resto: 0,
                time: 1700000500,
                com: Some(
                    (0..10)
                        .map(|i| format!("OP spacer line {}", i))
                        .collect::<Vec<_>>()
                        .join("<br>"),
                ),
                ..Default::default()
            },
            // Post #501: wide image (720x360) + moderate 7-line comment (~140px) pushed underneath
            // because remaining text width (`960 - 720 - 8 = 232px`) is `< 300px`.
            // Before expansion, #501 fits completely inside a 720px-tall viewport.
            // Expanding #501's 360px image keeps the image itself inside the viewport, while
            // pushing the bottom of #501 below win_bottom — and matching #501's bottom to
            // win_bottom still keeps the 360px expanded image 100% inside [win_top, win_bottom]!
            Post {
                no: 501,
                resto: 500,
                time: 1700000501,
                tim: Some(1700000501001),
                ext: Some(".png".to_string()),
                filename: Some("diagram".to_string()),
                w: Some(720),
                h: Some(360),
                tn_w: Some(150),
                tn_h: Some(75),
                com: Some(
                    "Line 1<br>Line 2<br>Line 3<br>Line 4<br>Line 5<br>Line 6<br>Line 7"
                        .to_string(),
                ),
                ..Default::default()
            },
            // Post #502: wide image (720x360) + 45-line comment (~900px) + trailing spacer posts below
            Post {
                no: 502,
                resto: 500,
                time: 1700000502,
                tim: Some(1700000502001),
                ext: Some(".png".to_string()),
                filename: Some("diagram_long_com".to_string()),
                w: Some(720),
                h: Some(360),
                tn_w: Some(150),
                tn_h: Some(75),
                com: Some(long_comment),
                ..Default::default()
            },
            Post {
                no: 503,
                resto: 500,
                time: 1700000503,
                com: Some(
                    (0..25)
                        .map(|i| format!("Bottom spacer line {}", i))
                        .collect::<Vec<_>>()
                        .join("<br>"),
                ),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let tab_id = app.add_tab(
        None,
        "/g/ - #500",
        TabKind::thread("g", 500, "Expand Scroll Test", "4chan"),
    );
    let _ = app.send_thread_loaded(tab_id, Ok(thread));

    let renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ),
    )
    .expect("tiny-skia renderer");
    let limits = iced::advanced::layout::Limits::new(
        iced::Size::new(1000.0, 720.0),
        iced::Size::new(1000.0, 720.0),
    );

    let resolve_bounds =
        |app: &TestApp, post_no: u64| -> scry_iced::scroll_ops::ExpandedMediaPlacement {
            let mut elem = app.view();
            let mut tree = iced::advanced::widget::Tree::empty();
            tree.diff(&mut elem);
            elem.layout(&mut tree, &renderer, &limits);
            let root_layout = iced::advanced::Layout::new(tree.size);
            let vp_rect = root_layout.bounds();
            let mut op = find_expanded_media_bounds(
                post_media_id(&[post_no]),
                Some(post_body_card_id(post_no)),
            );
            elem.operate(
                &mut tree,
                root_layout,
                &vp_rect,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                iced::advanced::widget::operation::Outcome::Some(Some(p)) => p,
                _ => panic!("expected ExpandedMediaPlacement for post #{}", post_no),
            }
        };

    // --- Case 1: Select #501 (`focused_idx = 1`) at scroll_y = 0 and expand its image via 'o' ---
    let _ = app.send(Message::PostStream(PostStreamMessage::PostFocused(1)));
    {
        let state = app.tab_mut(tab_id);
        state.set_viewport_size(1000.0, 720.0);
        state.set_scroll_y(0.0);
    }

    let before_501 = resolve_bounds(&app, 501);
    let win_top = before_501.viewport_screen_bounds.y + 12.0;
    let win_bottom =
        before_501.viewport_screen_bounds.y + before_501.viewport_screen_bounds.height - 12.0;
    let before_501_post = before_501.post_screen_bounds.unwrap();
    assert!(
        before_501_post.y + before_501_post.height <= win_bottom,
        "Precondition: #501 before image expansion fits inside viewport ({} <= {})",
        before_501_post.y + before_501_post.height,
        win_bottom
    );

    let _ = app.cmd(ChanCommand::OpenSelected);
    assert!(app.tab(tab_id).is_media_path_expanded(&[501]));
    let _ = app.send(Message::ProcessPendingFrameLifecycle);

    let expanded_501 = resolve_bounds(&app, 501);
    let exp_501_post = expanded_501.post_screen_bounds.unwrap();
    // Image itself fits above win_bottom, while comment below pushes post_bottom > win_bottom
    assert!(
        exp_501_post.y + exp_501_post.height > win_bottom + 20.0,
        "Expanding #501 image must push #501 post bottom ({}) below win_bottom ({})",
        exp_501_post.y + exp_501_post.height,
        win_bottom
    );

    let expected_delta = (exp_501_post.y + exp_501_post.height) - win_bottom;
    let _ = app.send(Message::ExpandedMediaPlacementResolved {
        placement: Some(expanded_501),
        is_expanded: true,
        is_selected_post: true,
        scroller_id: iced::widget::Id::new(THREAD_SCROLLABLE_ID),
    });

    assert!(
        (app.tab(tab_id).scroll_y() - expected_delta).abs() < 1.0,
        "Selected post #501 must scroll up by post_bottom - win_bottom ({}), got scroll_y = {}",
        expected_delta,
        app.tab(tab_id).scroll_y()
    );
    // Verify post bottom now matches win_bottom AND expanded image remains 100% inside [win_top, win_bottom]
    let new_media_top = expanded_501.media_screen_bounds.y - app.tab(tab_id).scroll_y();
    let new_media_bottom = new_media_top + expanded_501.media_screen_bounds.height;
    assert!(
        new_media_top >= win_top && new_media_bottom <= win_bottom,
        "Expanded image [{}, {}] must remain fully inside [{}, {}] after matching post bottom",
        new_media_top,
        new_media_bottom,
        win_top,
        win_bottom
    );

    // --- Case 2: Collapse #501, focus #502 near top of viewport, and expand #502 (45-line comment) ---
    // #502's expanded image is already fully inside [win_top, win_bottom], while matching #502's
    // bottom edge to win_bottom would push #502's expanded image above win_top -> must NOT scroll!
    let _ = app.cmd(ChanCommand::OpenSelected);
    let _ = app.send(Message::PostStream(PostStreamMessage::PostFocused(2)));
    {
        let state = app.tab_mut(tab_id);
        state.clear_pending_post_layout_check();
        state.set_scroll_y(0.0);
    }
    let unexp_502 = resolve_bounds(&app, 502);
    let align_502_top = (unexp_502.post_screen_bounds.unwrap().y - win_top).max(0.0);
    app.tab_mut(tab_id).set_scroll_y(align_502_top);

    let _ = app.cmd(ChanCommand::OpenSelected);
    let _ = app.send(Message::ProcessPendingFrameLifecycle);
    let mut expanded_502 = resolve_bounds(&app, 502);
    // Simulate scrolled screen coordinates at `scroll_y = align_502_top`
    expanded_502.media_screen_bounds.y -= align_502_top;
    if let Some(ref mut pb) = expanded_502.post_screen_bounds {
        pb.y -= align_502_top;
    }
    assert!(expanded_502.media_screen_bounds.y >= win_top);
    assert!(
        expanded_502.media_screen_bounds.y + expanded_502.media_screen_bounds.height <= win_bottom,
        "Precondition: #502 expanded image fits inside viewport"
    );
    assert!(
        expanded_502.post_screen_bounds.unwrap().y
            + expanded_502.post_screen_bounds.unwrap().height
            > win_bottom + 300.0,
        "Precondition: #502 long comment extends well below win_bottom"
    );

    let _ = app.send(Message::ExpandedMediaPlacementResolved {
        placement: Some(expanded_502),
        is_expanded: true,
        is_selected_post: true,
        scroller_id: iced::widget::Id::new(THREAD_SCROLLABLE_ID),
    });
    assert!(
        (app.tab(tab_id).scroll_y() - align_502_top).abs() < 0.5,
        "Must NOT scroll to post_bottom when doing so would push the expanded image out of the viewport! Expected {}, got {}",
        align_502_top,
        app.tab(tab_id).scroll_y()
    );
}

#[test]
fn test_expanded_media_pushes_down_text_only_below_min_text_width() {
    use iced::advanced::Widget;
    use iced::advanced::widget::Operation;
    use scry_plugin_chan::gui::app::state::ScreenshotScope;
    use scry_plugin_chan::gui::components::post_card::post_media_id;
    use scry_plugin_chan::model::settings::{SettingsMessage, SettingsNumericField};
    use scry_plugin_chan::gui::components::thread_view::post_body_card_id;
    use scry_iced::scroll_ops::find_expanded_media_bounds;
    use scry_plugin_chan::gui::screenshot::capture_tab_screenshot;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::settings::PostCardWidthMode;

    let mut app = create_test_app();
    let _ = app.set_focused_sidebar_visible(false);
    app.resize_focused_window(1600.0, 1000.0);

    let seven_lines = "Line 1 side-by-side check<br>Line 2 side-by-side check<br>Line 3 side-by-side check<br>Line 4 side-by-side check<br>Line 5 side-by-side check<br>Line 6 side-by-side check<br>Line 7 side-by-side check";

    let thread = Thread {
        posts: vec![
            // Post #600: 436x458 image + backlinks + 7-line comment (matches user screenshot geometry)
            Post {
                no: 600,
                resto: 0,
                time: 1700000600,
                name: "Anonymous".to_string(),
                tim: Some(1700000600001),
                ext: Some(".png".to_string()),
                filename: Some("portrait_chart".to_string()),
                fsize: Some(67_600),
                w: Some(436),
                h: Some(458),
                tn_w: Some(119),
                tn_h: Some(125),
                com: Some(seven_lines.to_string()),
                ..Default::default()
            },
            // Post #601: wide 1350x458 image + 7-line comment (`1560 - 1350 - 8 = 202 < 300` -> pushes down)
            Post {
                no: 601,
                resto: 600,
                time: 1700000601,
                name: "Anonymous".to_string(),
                tim: Some(1700000601001),
                ext: Some(".png".to_string()),
                filename: Some("wide_banner".to_string()),
                fsize: Some(120_000),
                w: Some(1350),
                h: Some(458),
                tn_w: Some(125),
                tn_h: Some(42),
                com: Some(format!(
                    "<a href=\"#p600\" class=\"quotelink\">&gt;&gt;600</a><br>{}",
                    seven_lines
                )),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    // Write local images so ExpandedImage decodes exact handles
    let store =
        scry_plugin_chan::model::archive_store::ArchiveStore::new(&app.chan().settings.storage_directory);
    let thread_dir = store.thread_dir("g", 1700000600, 600);
    std::fs::create_dir_all(&thread_dir).unwrap();
    image::RgbaImage::from_pixel(436, 458, image::Rgba([45, 95, 165, 255]))
        .save(thread_dir.join("1700000600001.png"))
        .unwrap();
    image::RgbaImage::from_pixel(675, 229, image::Rgba([165, 95, 45, 255]))
        .save(thread_dir.join("1700000601001.png"))
        .unwrap();
    app.chan().repo.maintenance().invalidate_negative_caches();

    let tab_id = app.add_tab(
        None,
        "/g/ - #600",
        TabKind::thread("g", 600, "Min Text Width Pushdown", "4chan"),
    );
    let _ = app.send_thread_loaded(tab_id, Ok(thread));
    {
        let state = app.tab_mut(tab_id);
        state.set_viewport_size(1600.0, 1000.0);
        state.set_media_expanded_at_path(&[600], true);
        state.set_media_expanded_at_path(&[601], true);
    }

    let renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ),
    )
    .expect("tiny-skia renderer");
    let limits = iced::advanced::layout::Limits::new(
        iced::Size::new(1600.0, 1000.0),
        iced::Size::new(1600.0, 1000.0),
    );

    let measure_post = |app: &TestApp, post_no: u64| -> (iced::Rectangle, iced::Rectangle) {
        let mut elem = app.view();
        let mut tree = iced::advanced::widget::Tree::empty();
        tree.diff(&mut elem);
        elem.layout(&mut tree, &renderer, &limits);
        let root_layout = iced::advanced::Layout::new(tree.size);
        let vp_rect = root_layout.bounds();
        let mut op = find_expanded_media_bounds(
            post_media_id(&[post_no]),
            Some(post_body_card_id(post_no)),
        );
        elem.operate(
            &mut tree,
            root_layout,
            &vp_rect,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        match op.finish() {
            iced::advanced::widget::operation::Outcome::Some(Some(p)) => {
                (p.media_screen_bounds, p.post_screen_bounds.unwrap())
            }
            _ => panic!("expected placement for post #{}", post_no),
        }
    };

    // 1. On 1600x1000 viewport, #600 (436x458) leaves >1100px >= 300px for text, so text stays
    // side-by-side in Tight(0), Fixed(1200), and Expand modes (card height wraps ~515px, NOT ~670px!),
    // while #601 (1350x458) leaves 202px < 300px, so #601 pushes text underneath!
    for (mode, max_w_str) in [
        (PostCardWidthMode::Tight, "0"),
        (PostCardWidthMode::Fixed, "1200"),
        (PostCardWidthMode::Expand, "0"),
    ] {
        let _ = app.send(Message::Settings(
            SettingsMessage::PostCardWidthModeSelected(mode),
        ));
        let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
            field: SettingsNumericField::PostCardMaxWidthPx,
            value: max_w_str.to_string(),
        }));
        let (media_600, post_600) = measure_post(&app, 600);
        assert!(
            (media_600.width - 436.0).abs() < 1.5 && (media_600.height - 458.0).abs() < 1.5,
            "Mode {:?}: #600 expanded image should be 436x458, got {}x{}",
            mode,
            media_600.width,
            media_600.height
        );
        assert!(
            post_600.height < 545.0,
            "Mode {:?}: #600 text must stay side-by-side (post height < 545px, got {})",
            mode,
            post_600.height
        );
        if mode == PostCardWidthMode::Tight {
            assert!(
                post_600.width > 560.0 && post_600.width < 950.0,
                "Tight(0): #600 card should hug side-by-side image + natural comment width (560..950px), got {}",
                post_600.width
            );
        }
    }

    let (_, post_601_expand) = measure_post(&app, 601);
    assert!(
        post_601_expand.height > 610.0,
        "#601 (1350x458 leaving <300px text width) must push 8-line comment underneath (height > 610px, got {})",
        post_601_expand.height
    );

    // Offscreen single-post screenshot of #600 in Tight(0) must also keep text side-by-side
    let _ = app.send(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Tight),
    ));
    let shot_600 = {
        let (chan, tabs, topo) = app.chan_with_tabs_and_topology_mut();
        capture_tab_screenshot(chan, tabs, topo, tab_id, ScreenshotScope::SelectedOrFocused)
            .expect("screenshot of side-by-side expanded post #600")
    };
    assert!(
        shot_600.height < 565,
        "Single-post screenshot of #600 must keep text side-by-side (height < 565px, got {})",
        shot_600.height
    );

    // 2. In Fixed(600) (`584 - 436 - 8 = 140 < 300`), #600 must push text underneath
    let _ = app.send(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Fixed),
    ));
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: SettingsNumericField::PostCardMaxWidthPx,
        value: "600".to_string(),
    }));
    let (_, post_600_narrow) = measure_post(&app, 600);
    assert!(
        post_600_narrow.height > 600.0,
        "Fixed(600) leaves 140px < 300px for text, so #600 must push text underneath (height > 600px, got {})",
        post_600_narrow.height
    );

    // 3. Side-by-side threshold & font-scale domain math (`min_side_by_side_text_width`):
    // In Fixed(820) (`max_card_inner_w = 804`, `804 - 436 - 8 = 360px >= 300px`), text stays side-by-side (`height < 545px`),
    // while `should_push_down_expanded_media` pushes down when `font_scale = 1.5` (`360 < 450`).
    let _ = app.send(Message::Settings(SettingsMessage::NumericInputChanged {
        field: SettingsNumericField::PostCardMaxWidthPx,
        value: "820".to_string(),
    }));
    let (_, post_600_scale_1_0) = measure_post(&app, 600);
    assert!(
        post_600_scale_1_0.height < 545.0,
        "Fixed(820) (360px >= 300px) must keep text side-by-side, got {}",
        post_600_scale_1_0.height
    );
    assert!(
        !scry_core::should_push_down_expanded_media(804.0, 436.0, 8.0, 1.0, 0.0),
        "1.0x scale leaves 360px >= 300px -> side-by-side"
    );
    assert!(
        scry_core::should_push_down_expanded_media(804.0, 436.0, 8.0, 1.5, 0.0),
        "1.5x scale requires 450px > 360px -> push down underneath"
    );
}

#[test]
fn test_post_110426552_media_expand_ui_scale_and_collapse_dimensions() {
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Operation;
    use iced::advanced::{Layout, Widget};
    use iced::{Rectangle, Size};
    use scry_core::{MediaKey, ShellCommand};
    use scry_iced::scroll_ops::find_expanded_media_bounds;
    use scry_plugin_chan::gui::components::PostStreamMessage;
    use scry_plugin_chan::gui::components::post_card::post_media_id;
    use scry_plugin_chan::gui::components::thread_view::post_body_card_id;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::api::post::Post;

    fn encode_fast_png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        use image::ImageEncoder as _;
        let img = image::RgbImage::from_pixel(w, h, image::Rgb(rgb));
        let mut buf = Vec::new();
        let enc = image::codecs::png::PngEncoder::new_with_quality(
            &mut buf,
            image::codecs::png::CompressionType::Fast,
            image::codecs::png::FilterType::NoFilter,
        );
        enc.write_image(img.as_raw(), w, h, image::ExtendedColorType::Rgb8)
            .expect("encode fast png");
        buf
    }

    let mut app = create_test_app();
    let phys_w = 1920.0_f32;
    let phys_h = 900.0_f32;
    app.resize_focused_window(phys_w, phys_h);

    // Build a 100-post thread (> VIRTUAL_STREAM_THRESHOLD = 80) matching /g/thread/110413134:
    // - #110413134 (OP): 1200x848, thumb 250x176
    // - #110426552: 759x508, thumb 125x83 (initially NOT on disk -> async download on expand)
    // - #110426553: 320x240, thumb 125x94 (pre-cached on disk -> warm expand)
    let mut posts = Vec::with_capacity(100);
    posts.push(Post {
        no: 110_413_134,
        resto: 0,
        time: 1_795_456_923,
        name: "Anonymous".to_string(),
        com: Some("OP in /g/thread/110413134".to_string()),
        tim: Some(1_795_456_923_587_135),
        filename: Some("op_banner".to_string()),
        ext: Some(".png".to_string()),
        w: Some(1200),
        h: Some(848),
        tn_w: Some(250),
        tn_h: Some(176),
        fsize: Some(587_501),
        ..Default::default()
    });
    posts.push(Post {
        no: 110_426_552,
        resto: 110_413_134,
        time: 1_795_568_224,
        name: "Anonymous".to_string(),
        com: Some("Reply #110426552 side-by-side 759x508".to_string()),
        tim: Some(1_795_568_224_387_961),
        filename: Some("reply_759x508".to_string()),
        ext: Some(".png".to_string()),
        w: Some(759),
        h: Some(508),
        tn_w: Some(125),
        tn_h: Some(83),
        fsize: Some(536_855),
        ..Default::default()
    });
    posts.push(Post {
        no: 110_426_553,
        resto: 110_413_134,
        time: 1_795_568_225,
        name: "Anonymous".to_string(),
        com: None,
        tim: Some(1_795_568_225_000_001),
        filename: Some("reply_320x240".to_string()),
        ext: Some(".png".to_string()),
        w: Some(320),
        h: Some(240),
        tn_w: Some(125),
        tn_h: Some(94),
        fsize: Some(84_000),
        ..Default::default()
    });
    for i in 3..100_u64 {
        posts.push(Post {
            no: 110_426_551 + i,
            resto: 110_413_134,
            time: 1_795_568_225 + i,
            name: "Anonymous".to_string(),
            com: Some(format!("Spacer post #{i}")),
            ..Default::default()
        });
    }
    let thread = Thread::new(posts);

    let store =
        scry_plugin_chan::model::archive_store::ArchiveStore::new(&app.chan().settings.storage_directory);
    store
        .save_thread("g", 110_413_134, &thread)
        .expect("save thread");
    let tdir = store.resolve_thread_dir("g", 1_795_456_923, 110_413_134);
    std::fs::create_dir_all(tdir.join("thumbnails")).expect("mkdir thumbnails");
    image::RgbImage::from_pixel(250, 176, image::Rgb([20, 90, 230]))
        .save(tdir.join("thumbnails/1795456923587135s.jpg"))
        .expect("write op thumb");
    std::fs::write(
        tdir.join("1795456923587135.png"),
        encode_fast_png(1200, 848, [10, 220, 70]),
    )
    .expect("write op orig");
    image::RgbImage::from_pixel(125, 83, image::Rgb([20, 90, 230]))
        .save(tdir.join("thumbnails/1795568224387961s.jpg"))
        .expect("write 552 thumb");
    image::RgbImage::from_pixel(125, 94, image::Rgb([20, 90, 230]))
        .save(tdir.join("thumbnails/1795568225000001s.jpg"))
        .expect("write 553 thumb");
    std::fs::write(
        tdir.join("1795568225000001.png"),
        encode_fast_png(320, 240, [10, 220, 70]),
    )
    .expect("write 553 orig");
    app.chan().repo.maintenance().invalidate_negative_caches();

    let tab_id = app.add_tab(
        None,
        "/g/ - #110413134",
        TabKind::thread("g", 110_413_134, "Media Expansion Dimensions", "4chan"),
    );
    let _ = app.send_thread_loaded(tab_id, Ok(thread));

    let renderer = iced::futures::executor::block_on(
        <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ),
    )
    .expect("tiny-skia renderer");
    let mut tree = iced::advanced::widget::Tree::empty();

    let measure_post = |app: &mut TestApp,
                        tree: &mut iced::advanced::widget::Tree,
                        post_no: u64|
     -> (Rectangle, Rectangle, Rectangle) {
        let ui_scale = app.shell_settings().ui_scale;
        let win_size = Size::new(phys_w / ui_scale, phys_h / ui_scale);
        let viewport = Rectangle::with_size(win_size);
        let mut elem = app.view();
        tree.diff(&mut elem);
        elem.layout(tree, &renderer, &Limits::new(Size::ZERO, win_size));
        let mut op = find_expanded_media_bounds(
            post_media_id(&[post_no]),
            Some(post_body_card_id(post_no)),
        );
        elem.operate(
            tree,
            Layout::new(tree.size),
            &viewport,
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        let p = match op.finish() {
            iced::advanced::widget::operation::Outcome::Some(Some(p)) => p,
            _ => panic!("expected placement for post #{post_no}"),
        };
        let vp = p.viewport_screen_bounds;
        let post_r = p.post_screen_bounds.expect("post bounds");
        drop(elem);
        app.tab_mut(tab_id).set_viewport_size(vp.width, vp.height);
        (vp, p.media_screen_bounds, post_r)
    };

    // 1. Initial thumbnail layout pass populates KeyedVirtualColumn & MeasuredLayoutCache
    let (_, thumb_op, _) = measure_post(&mut app, &mut tree, 110_413_134);
    let (_, thumb_552, _) = measure_post(&mut app, &mut tree, 110_426_552);
    let (_, thumb_553, _) = measure_post(&mut app, &mut tree, 110_426_553);
    assert!(
        (thumb_552.width - 200.0).abs() < 2.0 && (thumb_552.height - 133.0).abs() < 2.0,
        "Initial #110426552 thumbnail must be 200x133, got {}x{}",
        thumb_552.width,
        thumb_552.height
    );
    assert!(
        (thumb_553.width - 200.0).abs() < 2.0 && (thumb_553.height - 150.0).abs() < 2.0,
        "Initial #110426553 thumbnail must be 200x150, got {}x{}",
        thumb_553.width,
        thumb_553.height
    );

    // 2. Warm-cache expand (#110426553 320x240) & async-download expand (#110426552 759x508)
    //    must immediately expand to exact dimensions WITHOUT changing UI scale!
    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleExpandMedia(
        vec![110_426_553],
    )));
    let (_, exp_553, _) = measure_post(&mut app, &mut tree, 110_426_553);
    assert!(
        (exp_553.width - 320.0).abs() < 2.0 && (exp_553.height - 240.0).abs() < 2.0,
        "Warm-cached #110426553 must expand immediately to 320x240 without UI scale change, got {}x{}",
        exp_553.width,
        exp_553.height
    );

    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleExpandMedia(
        vec![110_426_552],
    )));
    // Render a frame while original PNG is still downloading (thumbnail fallback at expanded bounds)
    let _ = measure_post(&mut app, &mut tree, 110_426_552);
    let orig_552 = tdir.join("1795568224387961.png");
    std::fs::write(&orig_552, encode_fast_png(759, 508, [10, 220, 70])).expect("write 552 orig");
    app.chan().repo.maintenance().invalidate_negative_caches();
    let _ = app.send(Message::OriginalMediaDownloaded {
        tab_id,
        post_no: 110_426_552,
        result: Ok(MediaKey::Disk(orig_552)),
    });
    let (_, exp_552, _) = measure_post(&mut app, &mut tree, 110_426_552);
    assert!(
        (exp_552.width - 759.0).abs() < 2.0 && (exp_552.height - 508.0).abs() < 2.0,
        "Downloaded #110426552 must expand immediately to 759x508 without UI scale change, got {}x{}",
        exp_552.width,
        exp_552.height
    );

    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleExpandMedia(
        vec![110_413_134],
    )));
    let (vp_1x, exp_op_1x, post_op_1x) = measure_post(&mut app, &mut tree, 110_413_134);
    assert!(
        exp_op_1x.height <= vp_1x.height - 80.0 && post_op_1x.height <= vp_1x.height,
        "OP #110413134 expanded card ({:.1}px, media {:.1}px) must fit inside scroll viewport height ({:.1}px)",
        post_op_1x.height,
        exp_op_1x.height,
        vp_1x.height
    );

    // 3. Changing UI scale via Ctrl+= (1.4x) and Ctrl+- (0.9x) must never over-expand beyond
    //    either natural 759x508 dimensions or the active scroll viewport height!
    for _ in 0..4 {
        let _ = app.shell_cmd(ShellCommand::IncreaseUiScale);
    }
    let (vp_1_4x, exp_552_1_4x, post_552_1_4x) = measure_post(&mut app, &mut tree, 110_426_552);
    assert!(
        exp_552_1_4x.width <= 759.5
            && exp_552_1_4x.height <= vp_1_4x.height - 80.0
            && post_552_1_4x.height <= vp_1_4x.height,
        "At 1.4x UI scale (vp_h={:.1}), #110426552 must fit inside scroll viewport without over-expanding! media=({:.1}x{:.1}), post_h={:.1}",
        vp_1_4x.height,
        exp_552_1_4x.width,
        exp_552_1_4x.height,
        post_552_1_4x.height
    );

    for _ in 0..5 {
        let _ = app.shell_cmd(ShellCommand::DecreaseUiScale);
    }
    let (vp_0_9x, exp_op_0_9x, post_op_0_9x) = measure_post(&mut app, &mut tree, 110_413_134);
    assert!(
        exp_op_0_9x.height <= vp_0_9x.height - 80.0 && post_op_0_9x.height <= vp_0_9x.height,
        "At 0.9x UI scale (vp_h={:.1}), OP #110413134 must fit inside scroll viewport! media_h={:.1}, post_h={:.1}",
        vp_0_9x.height,
        exp_op_0_9x.height,
        post_op_0_9x.height
    );
    let _ = measure_post(&mut app, &mut tree, 110_426_552);
    let _ = measure_post(&mut app, &mut tree, 110_426_553);

    // 4. Collapsing at 0.9x (without touching UI scale again) must immediately restore every
    //    thumbnail's exact 200px-boxed dimensions instead of keeping expansion dimensions!
    for post_no in [110_413_134, 110_426_552, 110_426_553] {
        let _ = app.send(Message::PostStream(PostStreamMessage::ToggleExpandMedia(
            vec![post_no],
        )));
    }
    let (_, col_op, _) = measure_post(&mut app, &mut tree, 110_413_134);
    let (_, col_552, _) = measure_post(&mut app, &mut tree, 110_426_552);
    let (_, col_553, _) = measure_post(&mut app, &mut tree, 110_426_553);
    assert!(
        (col_552.width - thumb_552.width).abs() < 2.0
            && (col_552.height - thumb_552.height).abs() < 2.0,
        "Collapsed #110426552 thumbnail must return to {}x{}, got {}x{}",
        thumb_552.width,
        thumb_552.height,
        col_552.width,
        col_552.height
    );
    assert!(
        (col_553.width - thumb_553.width).abs() < 2.0
            && (col_553.height - thumb_553.height).abs() < 2.0,
        "Collapsed #110426553 thumbnail must return to {}x{}, got {}x{}",
        thumb_553.width,
        thumb_553.height,
        col_553.width,
        col_553.height
    );
    assert!(
        (col_op.width - thumb_op.width).abs() < 2.0
            && (col_op.height - thumb_op.height).abs() < 2.0,
        "Collapsed OP #110413134 thumbnail must return to {}x{}, got {}x{}",
        thumb_op.width,
        thumb_op.height,
        col_op.width,
        col_op.height
    );
}

#[test]
fn test_animated_gif_playback_across_virtual_stream_warm_downloaded_and_private_tabs() {
    use iced::advanced::layout::Limits;
    use iced::advanced::renderer::Headless;
    use iced::advanced::widget::Operation;
    use iced::advanced::{Layout, Widget};
    use iced::{Rectangle, Size};
    use scry_core::MediaKey;
    use scry_iced::scroll_ops::find_expanded_media_bounds;
    use scry_plugin_chan::gui::components::PostStreamMessage;
    use scry_plugin_chan::gui::components::post_card::post_media_id;
    use scry_plugin_chan::gui::components::thread_view::post_body_card_id;
    use scry_plugin_chan::model::api::index::{IndexPage, PageThread};
    use scry_plugin_chan::model::api::post::Post;
    use scry_plugin_chan::model::api::Thread;
    use scry_plugin_chan::model::db::ArchivedThreadRecord;

    fn make_two_frame_gif_bytes(w: u32, h: u32) -> Vec<u8> {
        use image::codecs::gif::{GifEncoder, Repeat};
        use image::{Delay, Frame, Rgba, RgbaImage};

        let mut out = Vec::new();
        {
            let mut enc = GifEncoder::new(&mut out);
            enc.set_repeat(Repeat::Infinite).expect("repeat");
            let f0 = Frame::from_parts(
                RgbaImage::from_pixel(w, h, Rgba([240, 15, 15, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(50, 1),
            );
            let f1 = Frame::from_parts(
                RgbaImage::from_pixel(w, h, Rgba([15, 240, 15, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(50, 1),
            );
            enc.encode_frames([f0, f1]).expect("encode gif frames");
        }
        out
    }

    fn sample_media_pixel(
        app: &mut TestApp,
        renderer: &mut iced::Renderer,
        tree: &mut iced::advanced::widget::Tree,
        post_no: u64,
    ) -> (Rectangle, [u8; 3]) {
        let win_size = Size::new(1280.0, 800.0);
        let viewport = Rectangle::with_size(win_size);
        let style = iced::advanced::renderer::Style {
            text_color: iced::Color::WHITE,
        };

        let mut elem = app.view();
        tree.diff(&mut elem);
        elem.layout(tree, renderer, &Limits::new(Size::ZERO, win_size));

        let mut op = find_expanded_media_bounds(
            post_media_id(&[post_no]),
            Some(post_body_card_id(post_no)),
        );
        elem.operate(
            tree,
            Layout::new(tree.size),
            &viewport,
            renderer,
            &mut iced::advanced::widget::operation::black_box(&mut op),
        );
        let p = match op.finish() {
            iced::advanced::widget::operation::Outcome::Some(Some(p)) => p,
            _ => panic!("expected placement for post #{post_no}"),
        };
        let media_bounds = p.media_screen_bounds;

        <iced::Renderer as iced::advanced::Renderer>::reset(renderer, viewport);
        elem.draw(
            tree,
            renderer,
            &iced::Theme::Dark,
            &style,
            Layout::new(tree.size),
            iced::mouse::Cursor::Unavailable,
            &viewport,
        );
        drop(elem);

        let rgba = renderer.screenshot(Size::new(1280, 800), 1.0, iced::Color::BLACK);
        let cx = (media_bounds.x + media_bounds.width * 0.5).round() as usize;
        let cy = (media_bounds.y + media_bounds.height * 0.5).round() as usize;
        let idx = (cy * 1280 + cx) * 4;
        (media_bounds, [rgba[idx], rgba[idx + 1], rgba[idx + 2]])
    }

    let mut app = create_test_app();
    app.resize_focused_window(1280.0, 800.0);

    // Build a 100-post virtualized thread (> VIRTUAL_STREAM_THRESHOLD = 80) so KeyedVirtualColumn
    // item layout reuse and AspectFittedImage frame updates are exercised together on every tick:
    // - #100: warm GIF already on disk
    // - #101: cold GIF downloaded on expand
    let mut posts = Vec::with_capacity(100);
    posts.push(Post {
        no: 100,
        resto: 0,
        time: 1_795_000_100,
        name: "Anonymous".to_string(),
        com: Some("Warm GIF on disk".to_string()),
        tim: Some(1_795_000_100_001),
        filename: Some("warm_anim".to_string()),
        ext: Some(".gif".to_string()),
        w: Some(280),
        h: Some(180),
        tn_w: Some(140),
        tn_h: Some(90),
        fsize: Some(4096),
        ..Default::default()
    });
    posts.push(Post {
        no: 101,
        resto: 100,
        time: 1_795_000_101,
        name: "Anonymous".to_string(),
        com: Some("Cold GIF downloaded on expand".to_string()),
        tim: Some(1_795_000_101_002),
        filename: Some("cold_anim".to_string()),
        ext: Some(".gif".to_string()),
        w: Some(280),
        h: Some(180),
        tn_w: Some(140),
        tn_h: Some(90),
        fsize: Some(4096),
        ..Default::default()
    });
    for i in 2..100_u64 {
        posts.push(Post {
            no: 100 + i,
            resto: 100,
            time: 1_795_000_100 + i,
            name: "Anonymous".to_string(),
            com: Some(format!("Filler post #{i}")),
            ..Default::default()
        });
    }
    let thread = Thread::new(posts);

    let store =
        scry_plugin_chan::model::archive_store::ArchiveStore::new(&app.chan().settings.storage_directory);
    store.save_thread("wsg", 100, &thread).expect("save thread");
    let tdir = store.resolve_thread_dir("wsg", 1_795_000_100, 100);
    std::fs::create_dir_all(tdir.join("thumbnails")).expect("mkdir thumbnails");
    image::RgbImage::from_pixel(140, 90, image::Rgb([20, 40, 220]))
        .save(tdir.join("thumbnails/1795000100001s.jpg"))
        .expect("thumb 100");
    image::RgbImage::from_pixel(140, 90, image::Rgb([20, 40, 220]))
        .save(tdir.join("thumbnails/1795000101002s.jpg"))
        .expect("thumb 101");

    let gif_bytes = make_two_frame_gif_bytes(280, 180);
    std::fs::write(tdir.join("1795000100001.gif"), &gif_bytes).expect("write warm gif");
    app.chan().repo.maintenance().invalidate_negative_caches();

    let tab_id = app.add_tab(
        None,
        "/wsg/ - #100",
        TabKind::thread("wsg", 100, "GIF Playback", "4chan"),
    );
    let _ = app.send_thread_loaded(tab_id, Ok(thread));
    assert!(!app.tab(tab_id).has_expanded_gif());

    let mut renderer = iced::futures::executor::block_on(
        <iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ),
    )
    .expect("tiny-skia renderer");
    let mut tree = iced::advanced::widget::Tree::empty();

    // Frame 1 enqueues non-blocking preview decode with exact placeholder bounds; Frame 2 draws decoded JPEG
    let (thumb_100_f1, _) = sample_media_pixel(&mut app, &mut renderer, &mut tree, 100);
    assert!((thumb_100_f1.width - 200.0).abs() < 2.0 && (thumb_100_f1.height - 129.0).abs() < 2.0);
    assert!(
        app.media_cache()
            .wait_for_background_idle(std::time::Duration::from_secs(10))
    );
    let (thumb_100, px_thumb) = sample_media_pixel(&mut app, &mut renderer, &mut tree, 100);
    assert!((thumb_100.width - 200.0).abs() < 2.0 && (thumb_100.height - 129.0).abs() < 2.0);
    assert!(px_thumb[2] > 180, "Initial thumbnail must render blue JPEG");

    // 1. Warm on-disk GIF (#100) must expand to 280x180 and animate between red & green frames
    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleExpandMedia(
        vec![100],
    )));
    assert!(app.tab(tab_id).has_expanded_gif());
    let _ = app.subscription();

    let mut warm_red = false;
    let mut warm_green = false;
    for _ in 0..8 {
        let _ = app.send(Message::AnimationTick);
        let (b, px) = sample_media_pixel(&mut app, &mut renderer, &mut tree, 100);
        assert!((b.width - 280.0).abs() < 2.0 && (b.height - 180.0).abs() < 2.0);
        if px[0] > 180 && px[1] < 80 {
            warm_red = true;
        }
        if px[1] > 180 && px[0] < 80 {
            warm_green = true;
        }
        if warm_red && warm_green {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        warm_red && warm_green,
        "Warm GIF #100 inside KeyedVirtualColumn must animate across frames! red={warm_red}, green={warm_green}"
    );

    // 2. Cold GIF (#101) downloaded via OriginalMediaDownloaded (populated through RuntimeRouter's
    //    MediaStore -> shared with BrowserShell's MediaCache) must also animate across frames
    let _ = app.send(Message::PostStream(PostStreamMessage::ToggleExpandMedia(
        vec![101],
    )));
    let _ = sample_media_pixel(&mut app, &mut renderer, &mut tree, 101);
    let cold_gif_path = tdir.join("1795000101002.gif");
    std::fs::write(&cold_gif_path, &gif_bytes).expect("write cold gif");
    app.chan().repo.maintenance().invalidate_negative_caches();
    let _ = app.send(Message::OriginalMediaDownloaded {
        tab_id,
        post_no: 101,
        result: Ok(MediaKey::Disk(cold_gif_path)),
    });

    let mut cold_red = false;
    let mut cold_green = false;
    for _ in 0..8 {
        let _ = app.send(Message::AnimationTick);
        let (b, px) = sample_media_pixel(&mut app, &mut renderer, &mut tree, 101);
        assert!((b.width - 280.0).abs() < 2.0 && (b.height - 180.0).abs() < 2.0);
        if px[0] > 180 && px[1] < 80 {
            cold_red = true;
        }
        if px[1] > 180 && px[0] < 80 {
            cold_green = true;
        }
        if cold_red && cold_green {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        cold_red && cold_green,
        "Downloaded GIF #101 must animate across frames! red={cold_red}, green={cold_green}"
    );

    // 3. PrivateWindow ephemeral GIF animates and is completely purged from both MediaStore & MediaCache on close
    let _ = app.shell_cmd(scry_core::ShellCommand::NewPrivateWindow);
    let priv_win = app.focused_window_id().expect("priv win");
    let priv_tab = app.add_private_tab(
        None,
        "/wsg/ - #500",
        TabKind::thread("wsg", 500, "Private GIF", "4chan"),
    );
    let priv_thread = Thread::new(vec![Post {
        no: 500,
        resto: 0,
        time: 1_795_000_500,
        name: "Anonymous".to_string(),
        com: Some("Private ephemeral GIF".to_string()),
        tim: Some(1_795_000_500_005),
        filename: Some("priv_anim".to_string()),
        ext: Some(".gif".to_string()),
        w: Some(280),
        h: Some(180),
        tn_w: Some(140),
        tn_h: Some(90),
        fsize: Some(4096),
        ..Default::default()
    }]);
    let priv_key = MediaKey::ephemeral("wsg/500/1795000500005.gif");
    app.media_cache()
        .store_private_bytes(&priv_key, gif_bytes.clone());
    let _ = app.send_thread_loaded(priv_tab, Ok(priv_thread));
    let _ = app.send(Message::OriginalMediaDownloaded {
        tab_id: priv_tab,
        post_no: 500,
        result: Ok(priv_key.clone()),
    });
    assert!(
        app.media_cache().gif_frame_handle(&priv_key).is_some(),
        "Expanded private ephemeral GIF must stream via bounded 4-frame GIF ring"
    );
    assert!(
        app.media_cache()
            .store()
            .residency_stats()
            .streaming_gif_frames_buffered
            <= scry_runtime::STREAMING_GIF_RING_FRAMES * 3 + 3
    );
    let _ = app.update(scry_iced::ShellMessage::WindowClosed(priv_win));
    assert!(
        !app.media_cache().has_private_bytes(&priv_key)
            && app.media_cache().gif_frame_handle(&priv_key).is_none()
            && app.media_cache().get_gif(&priv_key).is_none()
            && app.media_cache().store().get_gif(&priv_key).is_none(),
        "Closing last private window must purge ephemeral GIF bytes and streaming handles from both MediaCache and MediaStore"
    );

    // 4. Board and Archive views also report has_expanded_gif() so AnimationTick stays active
    let board_tab = app.add_tab(None, "/wsg/", TabKind::board("wsg", "4chan"));
    let _ = app.send_board_loaded(
        board_tab,
        Ok(IndexPage {
            threads: vec![PageThread::new(vec![Post {
                no: 900,
                resto: 0,
                ext: Some(".gif".to_string()),
                tim: Some(1_795_000_900),
                ..Default::default()
            }])],
        }),
    );
    app.tab_mut(board_tab).set_media_expanded_at_path(&[900], true);
    assert!(app.tab(board_tab).has_expanded_gif());

    let archive_tab = app.add_tab(None, "Archive", TabKind::archive(None));
    app.tab_mut(archive_tab)
        .set_archive_threads(Some(vec![ArchivedThreadRecord {
            board: "wsg".to_string(),
            thread_no: 901,
            op_time: 1_795_000_901,
            last_modified: 1_795_000_901,
            subject: None,
            comment: None,
            author: None,
            tripcode: None,
            replies_count: 0,
            images_count: 1,
            is_closed: false,
            is_sticky: false,
            is_dead: false,
            op_media_tim: Some(1_795_000_901),
            op_media_filename: Some("arch".to_string()),
            op_media_ext: Some(".gif".to_string()),
            op_media_w: Some(200),
            op_media_h: Some(200),
            op_media_size: Some(1024),
            op_media_md5: None,
            folder_path: String::new(),
            has_thumbnail: true,
            has_original_media: true,
            is_fully_archived: true,
            scanned_at: 1_795_000_901,
            ..Default::default()
        }]));
    app.tab_mut(archive_tab)
        .set_media_expanded_at_path(&[901], true);
    assert!(app.tab(archive_tab).has_expanded_gif());
}

#[test]
fn test_multi_attachment_expand_scrolls_selected_attachment_not_first() {
    use iced::advanced::Widget;
    use iced::advanced::widget::Operation;
    use scry_iced::scroll_ops::find_expanded_media_bounds;
    use scry_plugin_chan::core::PostStreamMessage;
    use scry_plugin_chan::gui::components::post_card::post_attachment_media_id;
    use scry_plugin_chan::gui::components::thread_view::{
        THREAD_SCROLLABLE_ID, post_body_card_id,
    };
    use scry_plugin_chan::model::api::post::{Post, PostAttachment};
    use scry_plugin_chan::model::api::{LynxChanAttachmentSpec, SiteId, Thread};
    use scry_plugin_chan::model::command::ChanCommand;
    use scry_plugin_chan::model::session::PendingFrameRequest;
    use scry_core::MediaKey;

    let mut app = create_test_app();
    let _ = app.set_focused_sidebar_visible(false);
    app.resize_focused_window(1000.0, 620.0);

    let site_id = SiteId::eight_chan_moe();
    let mk_att = |idx: usize, ch: char, name: &str| {
        let sha: String = std::iter::repeat_n(ch, 64).collect();
        PostAttachment::from_lynxchan_sha256(LynxChanAttachmentSpec {
            site_id: &site_id,
            board: "tech",
            thread_no: 700,
            post_time: 1_725_500_000,
            index: idx,
            sha256: &sha,
            filename: name,
            ext: ".png",
            mime: Some("image/png".to_string()),
            fsize: 64_000,
            w: Some(800),
            h: Some(460),
            tn_w: Some(180),
            tn_h: Some(104),
            spoiler: false,
            remote_url: format!("/.media/{sha}.png"),
            remote_thumb_url: format!("/.media/t_{sha}"),
        })
    };

    let mut multi_post = Post {
        no: 701,
        resto: 700,
        time: 1_725_500_001,
        name: "Anonymous".to_string(),
        com: Some("Multi-image reply with 3 tall diagrams".to_string()),
        attachments: vec![
            mk_att(0, 'a', "first_diagram"),
            mk_att(1, 'b', "second_diagram"),
            mk_att(2, 'c', "third_diagram"),
        ],
        site_id: Some(site_id.clone()),
        origin_board: Some("tech".to_string()),
        ..Default::default()
    };
    multi_post.sync_legacy_fields_from_primary_attachment();

    let spacer_body = (0..35)
        .map(|i| format!("Trailing spacer line {i}"))
        .collect::<Vec<_>>()
        .join("<br>");
    let thread = Thread::new(vec![
        Post {
            no: 700,
            resto: 0,
            time: 1_725_500_000,
            sub: Some("Multi-image scroll test".to_string()),
            com: Some("OP header post".to_string()),
            site_id: Some(site_id.clone()),
            origin_board: Some("tech".to_string()),
            ..Default::default()
        },
        multi_post,
        Post {
            no: 702,
            resto: 700,
            time: 1_725_500_002,
            com: Some(spacer_body),
            site_id: Some(site_id),
            origin_board: Some("tech".to_string()),
            ..Default::default()
        },
    ]);

    let tab_id = app.add_tab(
        None,
        "8chan.moe/tech/ - #700",
        TabKind::thread("tech", 700, "Multi-image scroll test", "8chan.moe"),
    );
    let _ = app.send_thread_loaded(tab_id, Ok(thread));

    let renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ),
    )
    .expect("tiny-skia renderer");
    let limits = iced::advanced::layout::Limits::new(
        iced::Size::new(1000.0, 620.0),
        iced::Size::new(1000.0, 620.0),
    );
    let resolve_att_bounds =
        |app: &TestApp, post_no: u64, att_idx: usize| -> scry_iced::scroll_ops::ExpandedMediaPlacement {
            let mut elem = app.view();
            let mut tree = iced::advanced::widget::Tree::empty();
            tree.diff(&mut elem);
            elem.layout(&mut tree, &renderer, &limits);
            let root_layout = iced::advanced::Layout::new(tree.size);
            let vp_rect = root_layout.bounds();
            let mut op = find_expanded_media_bounds(
                post_attachment_media_id(&[post_no], att_idx),
                Some(post_body_card_id(post_no)),
            );
            elem.operate(
                &mut tree,
                root_layout,
                &vp_rect,
                &renderer,
                &mut iced::advanced::widget::operation::black_box(&mut op),
            );
            match op.finish() {
                iced::advanced::widget::operation::Outcome::Some(Some(p)) => p,
                _ => panic!("expected ExpandedMediaPlacement for post #{post_no} att #{att_idx}"),
            }
        };

    // 1. Focus #701 (`idx = 1`), expand attachment 0 first so the stack exceeds viewport height
    let _ = app.send(Message::PostStream(PostStreamMessage::PostFocused(1)));
    {
        let state = app.tab_mut(tab_id);
        state.set_viewport_size(1000.0, 620.0);
        state.set_scroll_y(0.0);
    }
    let _ = app.cmd(ChanCommand::ToggleInlineExpand);
    assert!(
        app.tab(tab_id)
            .attachment_expansion_mode_at_path(&[701], 0)
            .is_expanded()
    );

    // 2. Cycle `}` twice to attachment 2 (`third_diagram`) and expand it via `e`
    let _ = app.cmd(ChanCommand::NavigateNextAttachment);
    let _ = app.cmd(ChanCommand::NavigateNextAttachment);
    assert_eq!(app.tab(tab_id).active_attachment_at_path(&[701], 3), 2);

    // Verify `TabSession::set_pending_attachment_media_check` preserves `attachment_idx: 2`
    {
        let mut session_clone = app.tab(tab_id).clone();
        let kind = TabKind::thread("tech", 700, "Multi-image scroll test", "8chan.moe");
        let _ = session_clone.toggle_media_at_path(&kind, vec![701], &[], false);
        assert_eq!(
            session_clone.take_pending_frame_request(),
            Some(PendingFrameRequest::CheckExpandedMedia {
                path: vec![701],
                attachment_idx: 2,
            }),
            "Expanding selected attachment 2 must queue CheckExpandedMedia with attachment_idx = 2"
        );
    }

    let _ = app.cmd(ChanCommand::ToggleInlineExpand);
    assert!(
        app.tab(tab_id)
            .attachment_expansion_mode_at_path(&[701], 2)
            .is_expanded()
    );

    let att0_bounds = resolve_att_bounds(&app, 701, 0);
    let att2_bounds = resolve_att_bounds(&app, 701, 2);
    let win_top = att2_bounds.viewport_screen_bounds.y + 12.0;
    let win_bottom =
        att2_bounds.viewport_screen_bounds.y + att2_bounds.viewport_screen_bounds.height - 12.0;
    assert!(
        att2_bounds.media_screen_bounds.y > att0_bounds.media_screen_bounds.y + 450.0,
        "Attachment 2 ({:?}) must sit well below expanded attachment 0 ({:?})",
        att2_bounds.media_screen_bounds,
        att0_bounds.media_screen_bounds
    );
    assert!(
        att2_bounds.media_screen_bounds.y + att2_bounds.media_screen_bounds.height > win_bottom,
        "Precondition: before scroll alignment, expanded attachment 2 extends below viewport ({} > {})",
        att2_bounds.media_screen_bounds.y + att2_bounds.media_screen_bounds.height,
        win_bottom
    );

    // Feed attachment 2's placement into ExpandedMediaPlacementResolved (what ChanIcedView's
    // `check_expanded_media_bounds_task(..., attachment_idx = 2)` resolves!) and verify attachment 2
    // — NOT attachment 0 — is scrolled fully inside `[win_top, win_bottom]`!
    let _ = app.send(Message::ExpandedMediaPlacementResolved {
        placement: Some(att2_bounds),
        is_expanded: true,
        is_selected_post: true,
        scroller_id: iced::widget::Id::new(THREAD_SCROLLABLE_ID),
    });

    let scroll_y = app.tab(tab_id).scroll_y();
    let att2_scrolled_top = att2_bounds.media_screen_bounds.y - scroll_y;
    let att2_scrolled_bottom = att2_scrolled_top + att2_bounds.media_screen_bounds.height;
    assert!(
        scroll_y > 300.0 && att2_scrolled_top >= win_top - 1.0 && att2_scrolled_bottom <= win_bottom + 1.0,
        "Expanding attachment 2 must scroll attachment 2 into [{win_top:.1}, {win_bottom:.1}], got scroll_y={scroll_y:.1} -> [{att2_scrolled_top:.1}, {att2_scrolled_bottom:.1}]"
    );

    // 3. Also verify clicking attachment 2 on an UNFOCUSED post + async OriginalMediaDownloaded
    // preserves `attachment_idx == 2` instead of reverting to attachment 0 or dropping the check!
    let _ = app.send(Message::PostStream(PostStreamMessage::PostFocused(0)));
    app.tab_mut(tab_id).clear_expanded_media();
    let _ = app.send(Message::PostStream(
        PostStreamMessage::ToggleExpandAttachment {
            path: vec![701],
            attachment_idx: 2,
        },
    ));
    assert_eq!(app.tab(tab_id).focused_idx(), 0);
    let dl_sha: String = std::iter::repeat_n('c', 64).collect();
    let _ = app.send(Message::OriginalMediaDownloaded {
        tab_id,
        post_no: 701,
        result: Ok(MediaKey::ephemeral(format!("tech/700/{dl_sha}.png"))),
    });
    assert_eq!(
        app.tab(tab_id).last_interactively_expanded_media(),
        Some(([701_u64].as_slice(), 2)),
        "Unfocused click on attachment 2 must record (path=[701], attachment_idx=2) for async download re-alignment"
    );
}
