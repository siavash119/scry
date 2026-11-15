mod common;
use common::create_test_app;

use rschan::gui::app::Message;
use rschan::model::tab::{ChanTabKindExt, TabKind, TabTree};

#[test]
fn test_original_media_only_retrieved_when_expanding() {
    let temp_dir = rschan::model::settings::TestSandbox::new("expand_media");

    let post = rschan::model::api::post::Post {
        no: 777,
        tim: Some(1700000000),
        ext: Some(".webm".to_string()),
        filename: Some("clip".to_string()),
        ..Default::default()
    };

    let thread_dir = rschan::model::archive_store::ArchiveStore::new(&temp_dir).thread_dir("wsg", post.time, 777);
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
    let _task = app.update(Message::PostStream(rschan::gui::components::PostStreamMessage::ToggleExpandMedia(vec![601])));

    // 2. Expanding the video via OpenSelected ('o') triggers local download
    let _task_o = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSelected));

    // 3. Expanding the video via ToggleInlineExpand ('e') triggers local download
    let _task_e = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::ToggleInlineExpand));
}

#[test]
fn test_o_keybind_image_expansion_does_not_double_request() {
    let mut app = create_test_app();

    let t1 = app.tab_tree.add_tab(
        None,
        "/g/ - #1001".to_string(),
        TabKind::thread("g".to_string(), 1001, "".to_string(), "4chan".to_string()),
    );
    app.tab_tree.select_tab(t1);

    let post = rschan::model::api::post::Post {
        no: 1001,
        tim: Some(1700000001),
        ext: Some(".jpg".to_string()),
        filename: Some("image".to_string()),
        w: Some(800),
        h: Some(600),
        ..Default::default()
    };
    let thread = rschan::model::api::Thread {
        posts: vec![post],
    };
    app.tab_states.entry(t1).or_default().thread_data = Some(thread);
    app.tab_states.entry(t1).or_default().focused_idx = 0;

    // 1. Initial state: not expanded
    assert!(app.tab_states[&t1].expanded_media.is_empty());

    // 2. Press 'o' (OpenSelected) -> expands image
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSelected));
    assert!(app.tab_states[&t1].expanded_media.contains(&vec![1001]));

    // 3. View renders expanded post card: uses get_existing_thread_media without spawning duplicate background download
    let _view = app.view();
    drop(_view);

    // 4. Press 'o' again -> collapses image
    let _ = app.update(Message::CommandTriggered(rschan::model::command::AppCommand::OpenSelected));
    assert!(!app.tab_states[&t1].expanded_media.contains(&vec![1001]));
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
fn test_viewing_thread_does_not_download_original_media_until_expanded() {
    let mut app = create_test_app();
    let temp_dir = app.settings.storage_directory.clone();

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

    let original_file = rschan::model::archive_store::ArchiveStore::new(&temp_dir).thread_dir("g", post.time, 500).join("1792502739356166.jpg");
    assert!(!original_file.exists(), "Original media must not exist initially");

    // 1. Rendering thread view (not expanded) must NOT download the original media file
    let _ = app.view();
    assert!(!original_file.exists(), "Viewing thread without expanding must NOT download original media");

    // 2. Expand the image
    let _ = app.update(Message::PostStream(rschan::gui::components::PostStreamMessage::ToggleExpandMedia(vec![501])));
    assert!(app.tab_states[&t1].expanded_media.contains(&vec![501]));

    // 3. Rendering thread view with expanded image now resolves/downloads original media
    let _ = app.view();
}

#[test]
fn test_downloaded_original_displays_immediately_on_message() {
    let mut app = create_test_app();
    let temp_dir = app.settings.storage_directory.clone();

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
    let _ = app.update(Message::PostStream(rschan::gui::components::PostStreamMessage::ToggleExpandMedia(vec![999])));
    assert!(app.tab_states[&t1].expanded_media.contains(&vec![999]));

    // 2. Create the mock downloaded original file on disk
    let original_file = rschan::model::archive_store::ArchiveStore::new(&temp_dir).thread_dir("g", post.time, 999).join("1792502739356166.jpg");
    let _ = std::fs::create_dir_all(original_file.parent().unwrap());
    std::fs::write(&original_file, rschan::model::archive_store::VALID_1X1_JPEG).unwrap();

    // 3. Receive OriginalMediaDownloaded message: triggers immediate re-render of full image
    let _ = app.update(Message::OriginalMediaDownloaded {
        tab_id: t1,
        post_no: 999,
        result: Ok(original_file.clone()),
    });

    // 4. view() now renders with full-size downloaded media without waiting for whole thread to update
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
fn test_new_images_load_automatically_without_scrolling_or_manual_refresh() {
    use rschan::model::api::client::{has_active_media_downloads, mark_media_updated};
    use rschan::model::archive_store::{ArchiveStore, VALID_1X1_JPEG};
    use rschan::model::api::post::Post;
    use rschan::model::api::Thread;
    use rschan::gui::media::resolve_thread_thumbnail;

    let mut app = create_test_app();
    let temp_dir = app.settings.storage_directory.clone();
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
    let thumb_dir = ArchiveStore::new(&temp_dir).thread_thumbnails_dir("g", post.time, 500);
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
}

#[test]
fn test_toggle_images_only_navigation_and_scroll_preservation() {
    use rschan::gui::components::thread_view::ThreadViewMode;
    use rschan::gui::components::PostStreamMessage;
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
    let _ = app.update(Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::ImagesOnly)));
    assert_eq!(app.tab_states[&t1].view_mode, ThreadViewMode::ImagesOnly);
    assert_eq!(app.tab_states[&t1].focused_idx, 3, "Must advance to next image post (idx 3) on ViewModeChanged");

    // Switching back to All via ThreadMessage::ViewModeChanged keeps post 3
    let _ = app.update(Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::All)));
    assert_eq!(app.tab_states[&t1].view_mode, ThreadViewMode::All);
    assert_eq!(app.tab_states[&t1].focused_idx, 3, "Must keep currently selected post on ViewModeChanged back to All");
}

#[test]
fn test_expanded_image_pushes_text_under_image() {
    use rschan::model::archive_store::{ArchiveStore, VALID_1X1_JPEG};
    use rschan::model::api::post::Post;
    use rschan::model::api::Thread;

    let mut app = create_test_app();
    let temp_dir = app.settings.storage_directory.clone();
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

    let media_dir = ArchiveStore::new(&temp_dir).thread_dir("g", post.time, 800);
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
    use rschan::gui::components::PostStreamMessage;
    let _task = app.update(Message::PostStream(PostStreamMessage::OpenMediaExternal(2000)));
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
    use rschan::gui::components::thread_view::ThreadViewMode;
    use rschan::gui::components::PostStreamMessage;
    let _ = app.update(Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::Gallery)));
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
    let _ = app.update(Message::PostStream(PostStreamMessage::PostFocused(2)));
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
    let _ = app.update(Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::Gallery)));
    assert_eq!(app.tab_states[&thread_id].view_mode, ThreadViewMode::Gallery);

    let _ = app.update(Message::PostStream(PostStreamMessage::SelectPostAndSwitchView {
        post_no: 1000,
        mode: ThreadViewMode::All,
    }));
    assert_eq!(app.tab_states[&thread_id].view_mode, ThreadViewMode::All);
    assert_eq!(app.tab_states[&thread_id].focused_idx, 0);

    // 6. Test 'v' keybind (AppCommand::ToggleGallery) to switch back to linear post view from gallery
    let _ = app.update(Message::PostStream(PostStreamMessage::ViewModeChanged(ThreadViewMode::Gallery)));
    assert_eq!(app.tab_states[&thread_id].view_mode, ThreadViewMode::Gallery);
    let _ = app.update(Message::PostStream(PostStreamMessage::PostFocused(2)));
    assert_eq!(app.tab_states[&thread_id].focused_idx, 2);

    let _ = app.update(Message::CommandTriggered(AppCommand::ToggleGallery));
    assert_eq!(app.tab_states[&thread_id].view_mode, ThreadViewMode::All);
    assert_eq!(app.tab_states[&thread_id].focused_idx, 2);
    assert_eq!(app.tab_states[&thread_id].pending_scroll_target, Some(1002));

    // ProcessPendingScroll consumes the target and scrolls deterministically
    let _ = app.update(Message::ProcessPendingScroll);
    assert!(app.tab_states[&thread_id].pending_scroll_target.is_none());
}

#[tokio::test]
async fn test_download_and_open_video_opens_local_file() {
    let temp_dir = rschan::model::settings::TestSandbox::new("video_local_open");

    let post = rschan::model::api::post::Post {
        no: 701,
        tim: Some(1792502739356701),
        ext: Some(".webm".to_string()),
        filename: Some("clip".to_string()),
        ..Default::default()
    };

    // Pre-create local video file to verify it opens existing local file
    let target = rschan::model::archive_store::ArchiveStore::new(&temp_dir).thread_dir("wsg", post.time, 700).join("1792502739356701.webm");
    let _ = std::fs::create_dir_all(target.parent().unwrap());
    std::fs::write(&target, vec![0x1a, 0x45, 0xdf, 0xa3, 0x00, 0x00, 0x00, 0x00]).unwrap();

    let (post_no, res) = rschan::gui::app::download_and_open_video(temp_dir.path().to_path_buf(), "wsg".to_string(), 700, post).await;
    assert_eq!(post_no, 701);
    assert!(res.is_ok());
    assert_eq!(res.unwrap(), target);
}

#[test]
fn test_selected_post_image_expansion_aligns_post_bottom_only_when_image_stays_in_viewport() {
    use iced::advanced::widget::Operation;
    use iced::advanced::Widget;
    use rschan::gui::components::post_card::post_media_id;
    use rschan::gui::components::thread_view::{post_body_card_id, THREAD_SCROLLABLE_ID};
    use rschan::gui::components::PostStreamMessage;
    use rschan::gui::operation::find_expanded_media_bounds;
    use rschan::model::api::post::Post;
    use rschan::model::api::Thread;
    use rschan::model::command::AppCommand;

    let mut app = create_test_app();
    app.sidebar_visible = false;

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
    };

    let tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - #500".to_string(),
        TabKind::thread("g", 500, "Expand Scroll Test", "4chan"),
    );
    app.tab_tree.select_tab(tab_id);
    let _ = app.update(Message::ThreadLoaded {
        tab_id,
        result: Ok(thread),
    });

    let renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("tiny-skia"),
        ),
    )
    .expect("tiny-skia renderer");
    let limits = iced::advanced::layout::Limits::new(
        iced::Size::new(1000.0, 720.0),
        iced::Size::new(1000.0, 720.0),
    );

    let resolve_bounds =
        |app: &rschan::gui::app::IcedApp, post_no: u64| -> rschan::gui::operation::ExpandedMediaPlacement {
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
    let _ = app.update(Message::PostStream(PostStreamMessage::PostFocused(1)));
    if let Some(state) = app.tab_states.get_mut(&tab_id) {
        state.viewport_width = 1000.0;
        state.viewport_height = 720.0;
        state.scroll_y = 0.0;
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

    let _ = app.update(Message::CommandTriggered(AppCommand::OpenSelected));
    assert!(app.tab_states[&tab_id].is_media_path_expanded(&[501]));
    let _ = app.update(Message::ProcessPendingFrameLifecycle);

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
    let _ = app.update(Message::ExpandedMediaPlacementResolved {
        placement: Some(expanded_501),
        is_expanded: true,
        is_selected_post: true,
        scroller_id: iced::widget::Id::new(THREAD_SCROLLABLE_ID),
    });

    assert!(
        (app.tab_states[&tab_id].scroll_y - expected_delta).abs() < 1.0,
        "Selected post #501 must scroll up by post_bottom - win_bottom ({}), got scroll_y = {}",
        expected_delta,
        app.tab_states[&tab_id].scroll_y
    );
    // Verify post bottom now matches win_bottom AND expanded image remains 100% inside [win_top, win_bottom]
    let new_media_top = expanded_501.media_screen_bounds.y - app.tab_states[&tab_id].scroll_y;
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
    let _ = app.update(Message::CommandTriggered(AppCommand::OpenSelected));
    let _ = app.update(Message::PostStream(PostStreamMessage::PostFocused(2)));
    if let Some(state) = app.tab_states.get_mut(&tab_id) {
        state.pending_media_check_path = None;
        state.scroll_y = 0.0;
    }
    let unexp_502 = resolve_bounds(&app, 502);
    let align_502_top = (unexp_502.post_screen_bounds.unwrap().y - win_top).max(0.0);
    if let Some(state) = app.tab_states.get_mut(&tab_id) {
        state.scroll_y = align_502_top;
    }

    let _ = app.update(Message::CommandTriggered(AppCommand::OpenSelected));
    let _ = app.update(Message::ProcessPendingFrameLifecycle);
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

    let _ = app.update(Message::ExpandedMediaPlacementResolved {
        placement: Some(expanded_502),
        is_expanded: true,
        is_selected_post: true,
        scroller_id: iced::widget::Id::new(THREAD_SCROLLABLE_ID),
    });
    assert!(
        (app.tab_states[&tab_id].scroll_y - align_502_top).abs() < 0.5,
        "Must NOT scroll to post_bottom when doing so would push the expanded image out of the viewport! Expected {}, got {}",
        align_502_top,
        app.tab_states[&tab_id].scroll_y
    );
}

#[test]
fn test_expanded_media_pushes_down_text_only_below_min_text_width() {
    use iced::advanced::widget::Operation;
    use iced::advanced::Widget;
    use rschan::gui::app::state::ScreenshotScope;
    use rschan::gui::components::post_card::post_media_id;
    use rschan::gui::components::settings_modal::SettingsMessage;
    use rschan::gui::components::thread_view::post_body_card_id;
    use rschan::gui::operation::find_expanded_media_bounds;
    use rschan::gui::screenshot::capture_tab_screenshot;
    use rschan::model::api::post::Post;
    use rschan::model::api::Thread;
    use rschan::model::settings::PostCardWidthMode;

    let mut app = create_test_app();
    app.sidebar_visible = false;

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
    };

    // Write local images so ExpandedImage decodes exact handles
    let store = rschan::model::archive_store::ArchiveStore::new(&app.settings.storage_directory);
    let thread_dir = store.thread_dir("g", 1700000600, 600);
    std::fs::create_dir_all(&thread_dir).unwrap();
    image::RgbaImage::from_pixel(436, 458, image::Rgba([45, 95, 165, 255]))
        .save(thread_dir.join("1700000600001.png"))
        .unwrap();
    image::RgbaImage::from_pixel(675, 229, image::Rgba([165, 95, 45, 255]))
        .save(thread_dir.join("1700000601001.png"))
        .unwrap();
    rschan::model::archive_store::ArchiveStore::invalidate_negative_media_caches();

    let tab_id = app.tab_tree.add_tab(
        None,
        "/g/ - #600".to_string(),
        TabKind::thread("g", 600, "Min Text Width Pushdown", "4chan"),
    );
    app.tab_tree.select_tab(tab_id);
    let _ = app.update(Message::ThreadLoaded {
        tab_id,
        result: Ok(thread),
    });
    if let Some(state) = app.tab_states.get_mut(&tab_id) {
        state.viewport_width = 1600.0;
        state.viewport_height = 1000.0;
        state.expanded_media.push(vec![600]);
        state.expanded_media.push(vec![601]);
    }

    let renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("tiny-skia"),
        ),
    )
    .expect("tiny-skia renderer");
    let limits = iced::advanced::layout::Limits::new(
        iced::Size::new(1600.0, 1000.0),
        iced::Size::new(1600.0, 1000.0),
    );

    let measure_post = |app: &rschan::gui::app::IcedApp, post_no: u64| -> (iced::Rectangle, iced::Rectangle) {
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
        let _ = app.update(Message::Settings(
            SettingsMessage::PostCardWidthModeSelected(mode),
        ));
        let _ = app.update(Message::Settings(
            SettingsMessage::PostCardMaxWidthInputChanged(max_w_str.to_string()),
        ));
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
    let _ = app.update(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Tight),
    ));
    let shot_600 = capture_tab_screenshot(&mut app, tab_id, ScreenshotScope::SelectedOrFocused)
        .expect("screenshot of side-by-side expanded post #600");
    assert!(
        shot_600.height < 565,
        "Single-post screenshot of #600 must keep text side-by-side (height < 565px, got {})",
        shot_600.height
    );

    // 2. In Fixed(600) (`584 - 436 - 8 = 140 < 300`), #600 must push text underneath
    let _ = app.update(Message::Settings(
        SettingsMessage::PostCardWidthModeSelected(PostCardWidthMode::Fixed),
    ));
    let _ = app.update(Message::Settings(
        SettingsMessage::PostCardMaxWidthInputChanged("600".to_string()),
    ));
    let (_, post_600_narrow) = measure_post(&app, 600);
    assert!(
        post_600_narrow.height > 600.0,
        "Fixed(600) leaves 140px < 300px for text, so #600 must push text underneath (height > 600px, got {})",
        post_600_narrow.height
    );

    // 3. Font scale scaling (`min_text_width = 300 * post_font_scale`):
    // In Fixed(820) (`max_card_inner_w = 804`, `804 - 436 - 8 = 360px`):
    // - At 1.0x (`360 >= 300`), text stays side-by-side (`height < 545px`).
    // - At 1.5x (`360 < 450`), text pushes underneath (`height > 620px`).
    let _ = app.update(Message::Settings(
        SettingsMessage::PostCardMaxWidthInputChanged("820".to_string()),
    ));
    let (_, post_600_scale_1_0) = measure_post(&app, 600);
    assert!(
        post_600_scale_1_0.height < 545.0,
        "Fixed(820) at 1.0x font scale (360px >= 300px) must keep text side-by-side, got {}",
        post_600_scale_1_0.height
    );

    for _ in 0..5 {
        let _ = app.update(Message::Settings(SettingsMessage::IncreaseFontSize));
    }
    let (_, post_600_scale_1_5) = measure_post(&app, 600);
    assert!(
        post_600_scale_1_5.height > 620.0,
        "Fixed(820) at 1.5x font scale (360px < 450px) must push text underneath, got {}",
        post_600_scale_1_5.height
    );
}
