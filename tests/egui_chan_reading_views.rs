#![cfg(feature = "egui")]

use bough_core::{ShellTabKind, TabTree, TestSandbox};
use bough_egui::{BrowserShell, PluginRoute, ShellProfile, ViewRouter};
use rschan::model::api::{Post, Thread};
use rschan::model::settings::{PostCardWidthMode, SettingsMessage};
use rschan::{CHAN_PLUGIN_ID, ChanPlugin, Message};

fn collect_shape_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
    match shape {
        egui::epaint::Shape::Text(text_shape) => {
            out.push(text_shape.galley.text().to_string());
        }
        egui::epaint::Shape::Vec(shapes) => {
            for s in shapes {
                collect_shape_texts(s, out);
            }
        }
        _ => {}
    }
}

fn rendered_texts(output: &egui::FullOutput) -> Vec<String> {
    let mut out = Vec::new();
    for clipped in &output.shapes {
        collect_shape_texts(&clipped.shape, &mut out);
    }
    out
}

fn contains_rendered_substr(output: &egui::FullOutput, needle: &str) -> bool {
    rendered_texts(output).iter().any(|t| t.contains(needle))
}

fn create_sandboxed_chan_egui_shell(test_name: &str) -> (TestSandbox, BrowserShell, egui::Context) {
    let sandbox = TestSandbox::new(test_name);
    let profile =
        ShellProfile::sandboxed("rschan-egui", "rschan", true, &sandbox).with_toolkit_id("egui");

    let mut router = ViewRouter::new();
    router.register_plugin(ChanPlugin::new_plugin());

    let mut init_tree: TabTree<PluginRoute> = TabTree::new();
    init_tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);

    let mut shell = BrowserShell::new_with_tree(profile, router, init_tree);
    for msg in [
        SettingsMessage::SiteApiBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteImageBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteStaticBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SiteSysBaseChanged("http://127.0.0.1:9".to_string()),
        SettingsMessage::SaveSiteConfig,
    ] {
        shell.send_plugin_message::<ChanPlugin>(CHAN_PLUGIN_ID, Message::Settings(msg));
    }

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    (sandbox, shell, ctx)
}

fn open_url_and_settle(
    shell: &mut BrowserShell,
    ctx: &egui::Context,
    screen: egui::Rect,
    url: &str,
) -> bough_core::TabId {
    shell.submit_url(url);
    std::thread::sleep(std::time::Duration::from_millis(15));
    shell.run_headless_frame(
        ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active tab after submit_url")
}

#[test]
fn test_thread_post_stream_renders_post_cards_width_modes_and_vim_navigation() {
    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_thread_post_cards_and_vim_nav");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/500100");

    let posts: Vec<Post> = (0..40_u64)
        .map(|i| {
            let no = 500_100 + i;
            Post {
                no,
                resto: if i == 0 { 0 } else { 500_100 },
                sticky: (i == 0).then_some(1),
                deleted: (i == 3).then_some(1),
                time: 1_710_500_000 + i,
                now: Some(format!("03/15/24(Fri)10:00:{:02}", i % 60)),
                name: "Anonymous".to_string(),
                trip: (i == 1).then(|| "!DevTrip".to_string()),
                country: (i == 0).then(|| "US".to_string()),
                country_name: (i == 0).then(|| "United States".to_string()),
                sub: (i == 0).then(|| "Rust Immediate Mode Thread".to_string()),
                com: Some(if i == 2 {
                    "&gt;&gt;500101 Replying to your post!<br>&gt;greentext line".to_string()
                } else {
                    format!("Short reply #{no}")
                }),
                tim: (i == 0).then_some(1_710_500_000_000),
                filename: (i == 0).then(|| "diagram".to_string()),
                ext: (i == 0).then(|| ".png".to_string()),
                w: (i == 0).then_some(800),
                h: (i == 0).then_some(600),
                tn_w: (i == 0).then_some(125),
                tn_h: (i == 0).then_some(94),
                fsize: (i == 0).then_some(120_000),
                ..Default::default()
            }
        })
        .collect();

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::ThreadLoaded {
            tab_id,
            result: Ok(Thread { posts }),
        },
    );
    // Mark #500101 as `(You)` so #500101 renders `(You)` and #500102 renders `↩ (You)`
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(rschan::core::PostStreamMessage::TogglePostYou(500_101)),
    );

    let out_initial = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        !contains_rendered_substr(&out_initial, "Route view not yet ported"),
        "ChanEguiView must render real Thread PostStream instead of placeholder"
    );
    assert!(contains_rendered_substr(&out_initial, "Thread #500100"));
    assert!(contains_rendered_substr(
        &out_initial,
        "Rust Immediate Mode Thread"
    ));
    assert!(contains_rendered_substr(&out_initial, "OP"));
    assert!(contains_rendered_substr(&out_initial, "Sticky"));
    assert!(contains_rendered_substr(&out_initial, "(You)"));
    assert!(contains_rendered_substr(&out_initial, "↩ (You)"));
    assert!(contains_rendered_substr(&out_initial, "Deleted"));
    assert!(contains_rendered_substr(&out_initial, "diagram.png"));

    // Verify all 3 CardWidthModes: Tight (default) < Fixed < Expand on short post #500101
    let card_500101_tight = bough_egui::card_rect_by_id(
        &ctx,
        egui::Id::unique(("chan_egui_post_card", tab_id, 500_101_u64)),
    )
    .expect("post 500101 card rect in Tight mode");

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::PostCardMaxWidthInputChanged(
            "680".to_string(),
        )),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::PostCardWidthModeSelected(
            PostCardWidthMode::Fixed,
        )),
    );
    let _out_fixed = shell.run_headless_frame(&ctx, frame_input());
    let card_500101_fixed = bough_egui::card_rect_by_id(
        &ctx,
        egui::Id::unique(("chan_egui_post_card", tab_id, 500_101_u64)),
    )
    .expect("post 500101 card rect in Fixed mode");

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Settings(SettingsMessage::PostCardWidthModeSelected(
            PostCardWidthMode::Expand,
        )),
    );
    let _out_expand = shell.run_headless_frame(&ctx, frame_input());
    let card_500101_expand = bough_egui::card_rect_by_id(
        &ctx,
        egui::Id::unique(("chan_egui_post_card", tab_id, 500_101_u64)),
    )
    .expect("post 500101 card rect in Expand mode");

    assert!(
        card_500101_tight.width() + 100.0 < card_500101_fixed.width(),
        "Tight card width ({:.1}) must be narrower than Fixed ({:.1})",
        card_500101_tight.width(),
        card_500101_fixed.width()
    );
    assert!(
        card_500101_fixed.width() + 50.0 < card_500101_expand.width(),
        "Fixed card width ({:.1}) must be narrower than Expand ({:.1})",
        card_500101_fixed.width(),
        card_500101_expand.width()
    );

    // Verify j / k / G / g g navigation
    let press_key = |shell: &mut BrowserShell, key: egui::Key, shift: bool| {
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers {
                        shift,
                        ..Default::default()
                    },
                }],
                ..Default::default()
            },
        );
    };

    press_key(&mut shell, egui::Key::J, false);
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx),
        Some(1)
    );

    press_key(&mut shell, egui::Key::G, true);
    shell.run_headless_frame(&ctx, frame_input());
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx),
        Some(39)
    );

    press_key(&mut shell, egui::Key::G, false);
    press_key(&mut shell, egui::Key::G, false);
    shell.run_headless_frame(&ctx, frame_input());
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx),
        Some(0)
    );
}

fn click_pos(
    shell: &mut BrowserShell,
    ctx: &egui::Context,
    screen: egui::Rect,
    pos: egui::Pos2,
    button: egui::PointerButton,
) -> egui::FullOutput {
    shell.run_headless_frame(
        ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    )
}

#[test]
fn test_board_index_renders_op_omitted_summary_preview_replies_collapsible_comment_and_pagination()
{
    use rschan::model::api::index::{IndexPage, PageThread};

    let (_sandbox, mut shell, ctx) = create_sandboxed_chan_egui_shell("egui_board_index_view");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let board_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/");

    let tall_body = (0..30)
        .map(|line_i| format!("Long OP paragraph line #{line_i} about systems architecture"))
        .collect::<Vec<_>>()
        .join("<br>");

    let index_page = IndexPage {
        threads: vec![PageThread {
            posts: vec![
                Post {
                    no: 700_001,
                    resto: 0,
                    time: 1_711_000_000,
                    name: "Anonymous".to_string(),
                    sub: Some("Systems Programming General".to_string()),
                    com: Some(tall_body),
                    replies: Some(84),
                    images: Some(19),
                    omitted_posts: Some(81),
                    omitted_images: Some(17),
                    ..Default::default()
                },
                Post {
                    no: 700_082,
                    resto: 700_001,
                    time: 1_711_000_500,
                    name: "Anonymous".to_string(),
                    com: Some("Preview reply #1 inside board index".to_string()),
                    ..Default::default()
                },
            ],
        }],
    };

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::BoardLoaded {
            tab_id: board_tab,
            result: Ok(index_page),
        },
    );

    let out = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        !contains_rendered_substr(&out, "Route view not yet ported"),
        "Board Index must render OP cards and preview replies instead of placeholder"
    );
    assert!(contains_rendered_substr(&out, "/g/ - Board Index"));
    assert!(contains_rendered_substr(&out, "Page 1"));
    assert!(contains_rendered_substr(&out, "Systems Programming General"));
    assert!(contains_rendered_substr(
        &out,
        "81 posts and 17 images omitted"
    ));
    assert!(contains_rendered_substr(
        &out,
        "Preview reply #1 inside board index"
    ));
    // Tall OP comment overflows op_comment_max_height -> shows expand button
    assert!(contains_rendered_substr(&out, "Show Full Post"));

    // Middle-click "Open Thread →" or OP card opens thread in a background child tab while keeping board_tab active!
    let op_rect = bough_egui::card_rect_by_id(
        &ctx,
        rschan::egui_view::egui_board_thread_card_id(board_tab, 700_001),
    )
    .expect("board OP card rect");
    click_pos(
        &mut shell,
        &ctx,
        screen,
        egui::pos2(op_rect.min.x + 120.0, op_rect.min.y + 40.0),
        egui::PointerButton::Middle,
    );
    let tree = shell.focused_tree().expect("focused tree");
    assert_eq!(
        tree.active_tab_id,
        Some(board_tab),
        "middle-click on board OP card must open thread in background without stealing active tab"
    );
    assert!(
        tree.nodes.values().any(|n| n.title.contains("Systems Programming")),
        "background thread tab must be added to TabTree"
    );

    // Pagination: NextPage -> Page 2
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Board(rschan::core::BoardMessage::NextPage),
    );
    std::thread::sleep(std::time::Duration::from_millis(15));
    let out_p2 = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_p2, "Page 2"));
}

#[test]
fn test_catalog_grid_renders_2d_wrapping_cards_sort_filter_and_child_background_open() {
    use rschan::model::api::catalog::{CatalogPage, CatalogThread};
    use rschan::model::session::CatalogSort;

    let (_sandbox, mut shell, ctx) = create_sandboxed_chan_egui_shell("egui_catalog_grid_view");
    let wide_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0));
    let narrow_screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(680.0, 900.0));

    let cat_tab = open_url_and_settle(&mut shell, &ctx, wide_screen, "/g/catalog");

    let threads: Vec<CatalogThread> = (0..8_u64)
        .map(|i| CatalogThread {
            no: 800_000 + i,
            time: 1_712_000_000 + i * 100,
            sticky: (i == 0).then_some(1),
            closed: (i == 1).then_some(1),
            sub: Some(format!("Catalog Topic #{i}")),
            com: Some(if i == 5 {
                "Special rust-kernel-zig discussion thread".to_string()
            } else {
                format!("Catalog teaser body #{i}")
            }),
            replies: Some((i as u32) * 15 + 3),
            images: Some((i as u32) * 4 + 1),
            ..Default::default()
        })
        .collect();

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::CatalogLoaded {
            tab_id: cat_tab,
            result: Ok(vec![CatalogPage { page: 1, threads }]),
        },
    );

    let out_wide = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(wide_screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    assert!(
        !contains_rendered_substr(&out_wide, "Route view not yet ported"),
        "Catalog view must render responsive 2D card grid instead of placeholder"
    );
    assert!(contains_rendered_substr(&out_wide, "/g/ - Catalog"));
    assert!(contains_rendered_substr(&out_wide, "8 threads"));
    assert!(contains_rendered_substr(&out_wide, "Catalog Topic #0"));
    assert!(contains_rendered_substr(&out_wide, "R: 108 / I: 29"));

    // Verify 2D multi-column wrapping: at wide_screen (~1150px content), card #0 and card #1 sit on row 0 (same y, increasing x)
    // and later cards wrap onto row 1 (larger y)!
    let r0 = bough_egui::card_rect_by_id(&ctx, rschan::egui_view::egui_catalog_card_id(cat_tab, 800_000))
        .expect("catalog card 800000");
    let r1 = bough_egui::card_rect_by_id(&ctx, rschan::egui_view::egui_catalog_card_id(cat_tab, 800_001))
        .expect("catalog card 800001");
    let r7 = bough_egui::card_rect_by_id(&ctx, rschan::egui_view::egui_catalog_card_id(cat_tab, 800_007))
        .expect("catalog card 800007");
    assert!((r0.min.y - r1.min.y).abs() < 2.0 && r1.min.x > r0.min.x + 150.0);
    assert!(r7.min.y > r0.min.y + 100.0, "8 cards must wrap onto multiple rows");

    // At narrow_screen, card #2 wraps earlier than at wide_screen
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(narrow_screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    let r2_narrow =
        bough_egui::card_rect_by_id(&ctx, rschan::egui_view::egui_catalog_card_id(cat_tab, 800_002))
            .expect("catalog card 800002 narrow");
    let r0_narrow =
        bough_egui::card_rect_by_id(&ctx, rschan::egui_view::egui_catalog_card_id(cat_tab, 800_000))
            .expect("catalog card 800000 narrow");
    assert!(
        r2_narrow.min.y > r0_narrow.min.y + 80.0,
        "narrow viewport must wrap catalog grid to fewer columns"
    );

    // Sort selector: Replies places #800007 (108 replies) first at top-left!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Catalog(rschan::core::CatalogMessage::SortChanged(
            CatalogSort::Replies,
        )),
    );
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(wide_screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    let r7_sorted =
        bough_egui::card_rect_by_id(&ctx, rschan::egui_view::egui_catalog_card_id(cat_tab, 800_007))
            .expect("card 800007 sorted");
    let r0_sorted =
        bough_egui::card_rect_by_id(&ctx, rschan::egui_view::egui_catalog_card_id(cat_tab, 800_000))
            .expect("card 800000 sorted");
    assert!(
        r7_sorted.min.y <= r0_sorted.min.y && r7_sorted.min.x < r0_sorted.min.x + 1.0,
        "Reply Count sort must place highest-reply thread #800007 before #800000"
    );

    // Search filter narrows catalog to matching thread #800005
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Catalog(rschan::core::CatalogMessage::FilterChanged(
            "rust-kernel-zig".to_string(),
        )),
    );
    let out_filtered = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(wide_screen),
            predicted_dt: 0.016,
            ..Default::default()
        },
    );
    assert!(contains_rendered_substr(&out_filtered, "1 threads"));
    assert!(contains_rendered_substr(&out_filtered, "Catalog Topic #5"));
    assert!(!contains_rendered_substr(&out_filtered, "Catalog Topic #0"));

    // Middle-click opens background child tab; left-click opens and activates child tab!
    let r5 = bough_egui::card_rect_by_id(&ctx, rschan::egui_view::egui_catalog_card_id(cat_tab, 800_005))
        .expect("card 800005");
    click_pos(
        &mut shell,
        &ctx,
        wide_screen,
        r5.center(),
        egui::PointerButton::Middle,
    );
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(cat_tab),
        "middle-click on Catalog card must open thread in background"
    );

    click_pos(
        &mut shell,
        &ctx,
        wide_screen,
        r5.center(),
        egui::PointerButton::Primary,
    );
    let active_after_click = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("active tab");
    assert_ne!(
        active_after_click, cat_tab,
        "left-click on Catalog card must open/focus child thread tab"
    );
}

#[test]
fn test_archive_explorer_virtualizes_threads_filters_boards_full_media_collapsible_op_and_rescan() {
    use rschan::egui_view::ChanEguiView;
    use rschan::model::db::ArchivedThreadRecord;

    let (_sandbox, mut shell, ctx) = create_sandboxed_chan_egui_shell("egui_archive_explorer_view");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::OpenArchive { board_code: None },
    );
    std::thread::sleep(std::time::Duration::from_millis(15));
    shell.run_headless_frame(&ctx, frame_input());
    let archive_tab = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("archive tab id");

    let tall_archive_com = (0..28)
        .map(|l| format!("Archived OP detailed history line #{l}"))
        .collect::<Vec<_>>()
        .join("<br>");

    let records: Vec<ArchivedThreadRecord> = (0..120_u64)
        .map(|i| ArchivedThreadRecord {
            board: if i % 2 == 0 {
                "g".to_string()
            } else {
                "a".to_string()
            },
            thread_no: 910_000 + i,
            op_time: 1_713_000_000 + i * 60,
            last_modified: 1_713_100_000 + i * 60,
            subject: Some(format!("Archived Thread Title #{i}")),
            comment: Some(if i == 0 {
                tall_archive_com.clone()
            } else {
                format!("Archived summary body #{i}")
            }),
            author: Some("Anonymous".to_string()),
            replies_count: 42 + (i as u32),
            images_count: 10 + (i as u32 % 8),
            is_sticky: i == 0,
            is_closed: i == 1,
            is_dead: i == 2,
            is_fully_archived: i % 5 == 0,
            folder_path: format!("g/2024-04/{}", 910_000 + i),
            ..Default::default()
        })
        .collect();

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::ArchiveThreadsLoaded {
            tab_id: archive_tab,
            result: Ok((records, vec!["g".to_string(), "a".to_string()])),
        },
    );

    let out = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        !contains_rendered_substr(&out, "Route view not yet ported"),
        "Archive Explorer must render virtualized thread list instead of placeholder"
    );
    assert!(contains_rendered_substr(&out, "Local Archive"));
    assert!(contains_rendered_substr(&out, "120 Threads"));
    assert!(contains_rendered_substr(&out, "Archived Thread Title #0"));
    assert!(contains_rendered_substr(&out, "Full Media"));
    assert!(contains_rendered_substr(&out, "Rescan Archive"));
    assert!(contains_rendered_substr(&out, "Show Full Post"));

    // Verify VirtualList bounds mounted items on 120 archived threads!
    let mounted = shell
        .router()
        .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
        .and_then(|v| v.archive_mounted_range(archive_tab))
        .expect("archive VirtualList mounted range");
    assert!(
        mounted.len() < 40,
        "Archive VirtualList must virtualize 120 threads (mounted {})",
        mounted.len()
    );

    // Toggle FullMediaArchive filter -> 120 / 5 = 24 threads!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Archive(rschan::core::ArchiveMessage::ToggleFullMediaOnly),
    );
    let out_full = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_full, "24 Threads"));

    // Open Board Picker dropdown -> renders board options ("All Boards", "g", "a")
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Archive(rschan::core::ArchiveMessage::ToggleBoardPicker),
    );
    let out_picker = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_picker, "All Boards"));

    // Select board "g" via BoardSelected
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Archive(rschan::core::ArchiveMessage::BoardSelected(
            "g".to_string(),
        )),
    );
    std::thread::sleep(std::time::Duration::from_millis(15));
    let out_board_g = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(
        &out_board_g,
        "/g/ - Local Archive"
    ));

    // Trigger RescanArchive control cleanly in sandboxed archive
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::Archive(rschan::core::ArchiveMessage::RescanArchive),
    );
    std::thread::sleep(std::time::Duration::from_millis(20));
    let _out_rescan = shell.run_headless_frame(&ctx, frame_input());
}

#[test]
fn test_selectable_layout_job_quotes_greentext_urls_nested_replies_jumplist_and_wheel_passthrough() {
    use rschan::egui_view::rich_comment::{RenderedCommentInspection, find_span_screen_rect};
    use rschan::model::api::post::QuoteTarget;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_layout_job_quotes_and_nesting");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let tab_id = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/510000");

    let mut posts = Vec::new();
    posts.push(Post {
        no: 510_000,
        resto: 0,
        time: 1_714_000_000,
        name: "Anonymous".to_string(),
        sub: Some("Quote & LayoutJob Test".to_string()),
        com: Some("Root OP post #510000".to_string()),
        ..Default::default()
    });
    posts.push(Post {
        no: 510_001,
        resto: 510_000,
        time: 1_714_000_010,
        name: "Anonymous".to_string(),
        com: Some("User's own post #510001".to_string()),
        ..Default::default()
    });
    posts.push(Post {
        no: 510_002,
        resto: 510_000,
        time: 1_714_000_020,
        name: "Anonymous".to_string(),
        com: Some(
            "&gt;&gt;510000 normal quote<br>&gt;&gt;510001 replying to you<br>&gt;greentext story line<br>Docs: https://example.org/spec".to_string(),
        ),
        ..Default::default()
    });
    for extra in 3..35_u64 {
        posts.push(Post {
            no: 510_000 + extra,
            resto: 510_000,
            time: 1_714_000_000 + extra,
            name: "Anonymous".to_string(),
            com: Some(format!(
                "Filler post #{extra} line 1<br>Filler line 2<br>Filler line 3"
            )),
            ..Default::default()
        });
    }

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::ThreadLoaded {
            tab_id,
            result: Ok(Thread { posts }),
        },
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(rschan::core::PostStreamMessage::TogglePostYou(510_001)),
    );

    shell.run_headless_frame(&ctx, frame_input());

    let palette = shell.global_palette();
    let com_id = rschan::egui_view::egui_post_comment_id(tab_id, &[510_002]);
    let inspection: RenderedCommentInspection = ctx
        .data(|d| d.get_temp::<RenderedCommentInspection>(com_id))
        .expect("post 510002 comment inspection");

    // 1. Verify LayoutJob section colors: accent (>>510000 & URL), accent_orange (>>510001 (You)), accent_green (>greentext)
    let section_colors: Vec<egui::Color32> = inspection
        .galley
        .job
        .sections
        .iter()
        .map(|s| s.format.color)
        .collect();
    assert!(
        section_colors.contains(&palette.accent),
        "LayoutJob must color quotes/URLs with palette.accent"
    );
    assert!(
        section_colors.contains(&palette.accent_orange),
        "LayoutJob must color (You) quotes with palette.accent_orange"
    );
    assert!(
        section_colors.contains(&palette.accent_green),
        "LayoutJob must color >greentext lines with palette.accent_green"
    );

    // 2. Left-click >>510000 inside post #510002 -> mounts inline NestedReplyPath [510002, 510000]!
    let quote_510000_rect = find_span_screen_rect(
        &inspection.galley,
        inspection.rect,
        &inspection.spans,
        |t| matches!(t, QuoteTarget::Local(510_000)),
    )
    .expect("screen rect for >>510000 span");

    click_pos(
        &mut shell,
        &ctx,
        screen,
        quote_510000_rect.center(),
        egui::PointerButton::Primary,
    );
    shell.run_headless_frame(&ctx, frame_input());

    let nested_rect = bough_egui::card_rect_by_id(
        &ctx,
        rschan::egui_view::egui_nested_post_card_id(tab_id, &[510_002, 510_000]),
    )
    .expect("inline nested reply card [510002, 510000] must be mounted");
    assert!(nested_rect.width() > 100.0);

    // Traverse into nested reply with Shift+J (`J`) and collapse with Shift+C (`C`) / expand with `c`
    let press_key_mods = |shell: &mut BrowserShell, key: egui::Key, mods: egui::Modifiers| {
        shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: mods,
                }],
                ..Default::default()
            },
        );
    };

    // Focus post #510002 (idx 2) then press `J` (Shift+J) to step into nested [510002, 510000]!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(rschan::core::PostStreamMessage::PostFocused(2)),
    );
    shell.run_headless_frame(&ctx, frame_input());
    press_key_mods(
        &mut shell,
        egui::Key::J,
        egui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .and_then(|s| s.focused_nested_path().map(|p| p.to_vec())),
        Some(vec![510_002, 510_000]),
        "`J` must step focus into inline nested reply path"
    );

    // 3. Right-click >>510000 inside post #510002 -> jumps focus to OP (idx 0) and pushes onto JumpList (`Ctrl+o` / `Ctrl+i`)!
    let inspection2: RenderedCommentInspection = ctx
        .data(|d| d.get_temp::<RenderedCommentInspection>(com_id))
        .expect("refreshed post 510002 comment inspection");
    let quote_rect2 = find_span_screen_rect(
        &inspection2.galley,
        inspection2.rect,
        &inspection2.spans,
        |t| matches!(t, QuoteTarget::Local(510_000)),
    )
    .expect("quote span rect");

    click_pos(
        &mut shell,
        &ctx,
        screen,
        quote_rect2.center(),
        egui::PointerButton::Secondary,
    );
    shell.run_headless_frame(&ctx, frame_input());
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx),
        Some(0),
        "right-clicking >>510000 must jump focus to post #510000"
    );

    // Jump backward (`Ctrl+o`) -> returns to post #510002 (idx 2); Jump forward (`Ctrl+i`) -> back to idx 0!
    press_key_mods(
        &mut shell,
        egui::Key::O,
        egui::Modifiers {
            ctrl: true,
            ..Default::default()
        },
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx),
        Some(2),
        "Ctrl+o must jump back to post #510002 on JumpList"
    );
    press_key_mods(
        &mut shell,
        egui::Key::I,
        egui::Modifiers {
            ctrl: true,
            ..Default::default()
        },
    );
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(tab_id))
            .map(|s| s.focused_idx),
        Some(0),
        "Ctrl+i must jump forward to post #510000 on JumpList"
    );

    // 4. Click URL https://example.org/spec -> dispatches external URL open in sandboxed shell!
    let inspection3: RenderedCommentInspection = ctx
        .data(|d| d.get_temp::<RenderedCommentInspection>(com_id))
        .expect("post 510002 comment inspection for URL click");
    let url_rect = find_span_screen_rect(
        &inspection3.galley,
        inspection3.rect,
        &inspection3.spans,
        |t| matches!(t, QuoteTarget::Url(u) if u == "https://example.org/spec"),
    )
    .expect("URL span rect");
    click_pos(
        &mut shell,
        &ctx,
        screen,
        url_rect.center(),
        egui::PointerButton::Primary,
    );
    assert!(
        shell
            .recorded_external_urls()
            .iter()
            .any(|u| u == "https://example.org/spec"),
        "clicking URL span must dispatch cross-URL navigation"
    );

    // 5. Clicking `#510001` post number inserts `>>510001` into Quick Reply draft!
    let num_rect: egui::Rect = ctx
        .data(|d| {
            d.get_temp::<egui::Rect>(rschan::egui_view::egui_post_number_id(
                Some(tab_id),
                510_001,
                false,
            ))
        })
        .expect("#510001 number button rect");
    click_pos(
        &mut shell,
        &ctx,
        screen,
        num_rect.center(),
        egui::PointerButton::Primary,
    );
    let draft_com = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.draft.comment.clone())
        .unwrap_or_default();
    assert!(
        draft_com.contains(">>510001"),
        "clicking #post_no must quote >>510001 into draft (got {draft_com:?})"
    );

    // 6. Mouse-wheel scroll over selectable comment passes wheel delta through to stream ScrollArea!
    let scroll_before = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.scroll_y)
        .unwrap_or(0.0);
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(inspection3.rect.center()),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -240.0),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                },
            ],
            ..Default::default()
        },
    );
    shell.run_headless_frame(&ctx, frame_input());
    let scroll_after = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(tab_id))
        .map(|s| s.scroll_y)
        .unwrap_or(0.0);
    assert!(
        scroll_after > scroll_before + 50.0,
        "mouse-wheel over selectable comment must scroll stream cleanly ({scroll_before:.1} -> {scroll_after:.1})"
    );

    // 7. Cross-post drag text selection + Copy (`Ctrl+C` -> `Event::Copy`) copies selected text without triggering quote nesting!
    press_key_mods(&mut shell, egui::Key::Escape, egui::Modifiers::NONE);
    shell.run_headless_frame(&ctx, frame_input());
    press_key_mods(&mut shell, egui::Key::G, egui::Modifiers::NONE);
    press_key_mods(&mut shell, egui::Key::G, egui::Modifiers::NONE);
    shell.run_headless_frame(&ctx, frame_input());
    shell.run_headless_frame(&ctx, frame_input());

    let com_0 = ctx
        .data(|d| {
            d.get_temp::<RenderedCommentInspection>(rschan::egui_view::egui_post_comment_id(
                tab_id,
                &[510_000],
            ))
        })
        .expect("OP comment inspection");
    let com_1 = ctx
        .data(|d| {
            d.get_temp::<RenderedCommentInspection>(rschan::egui_view::egui_post_comment_id(
                tab_id,
                &[510_001],
            ))
        })
        .expect("post 510001 comment inspection");

    let drag_start = egui::pos2(com_0.rect.min.x + 2.0, com_0.rect.center().y);
    let drag_end = egui::pos2(com_1.rect.max.x - 2.0, com_1.rect.center().y);

    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(drag_start),
                egui::Event::PointerButton {
                    pos: drag_start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![egui::Event::PointerMoved(drag_end)],
            ..Default::default()
        },
    );
    let copy_out = shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerButton {
                    pos: drag_end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Copy,
            ],
            ..Default::default()
        },
    );
    let copied_text = copy_out
        .platform_output
        .commands
        .iter()
        .find_map(|cmd| match cmd {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .unwrap_or_default();
    assert!(
        copied_text.contains("510000") && copied_text.contains("510001"),
        "cross-post drag selection + Copy must capture text across both posts (got {copied_text:?})"
    );
}

#[test]
fn test_post_stream_modes_media_zoom_search_and_plugin_merged_container() {
    use bough_core::MediaExpansionMode;
    use bough_egui::ShellCommand;
    use rschan::model::session::ThreadViewMode;
    use std::io::Cursor;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_modes_zoom_and_merged_container");
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0));
    let frame_input = || egui::RawInput {
        screen_rect: Some(screen),
        predicted_dt: 0.016,
        ..Default::default()
    };

    let wid = shell.workspace().focused_id().expect("wid");

    // Create a homogeneous Chan Container tab with 2 child threads -> resolves to PluginMerged (`ChanEguiView::ui_container`)!
    shell.execute_shell_command(Some(wid), ShellCommand::NewContainer);
    let container_id = shell
        .focused_tree()
        .and_then(|t| t.active_tab_id)
        .expect("container_id");
    shell.execute_shell_command(Some(wid), ShellCommand::CloseOverlay);

    let thread1_tab = open_url_and_settle(&mut shell, &ctx, screen, "/g/thread/610000");

    // Write valid thumb + oversized 2200x1200 original PNG into sandboxed ArchiveStore for #610000
    let thumb_png = {
        let img = image::RgbImage::from_pixel(125, 70, image::Rgb([40, 120, 200]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Jpeg)
            .expect("encode thumb");
        buf
    };
    let full_png = {
        let img = image::RgbImage::from_pixel(16, 9, image::Rgb([90, 200, 120]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("encode full png");
        buf
    };

    let t1_posts = vec![
        Post {
            no: 610_000,
            resto: 0,
            time: 1_715_000_000,
            name: "Anonymous".to_string(),
            sub: Some("High-Res Media Thread".to_string()),
            com: Some("OP with oversized image attachment".to_string()),
            tim: Some(1_715_000_000_001),
            filename: Some("ultrawide_chart".to_string()),
            ext: Some(".png".to_string()),
            w: Some(2200),
            h: Some(1200),
            tn_w: Some(125),
            tn_h: Some(70),
            fsize: Some(850_000),
            ..Default::default()
        },
        Post {
            no: 610_001,
            resto: 610_000,
            time: 1_715_000_020,
            name: "Anonymous".to_string(),
            com: Some("Text-only reply with unique-search-token-alpha".to_string()),
            ..Default::default()
        },
        Post {
            no: 610_002,
            resto: 610_000,
            time: 1_715_000_040,
            name: "Anonymous".to_string(),
            com: Some("Video clip reply".to_string()),
            tim: Some(1_715_000_000_002),
            filename: Some("demo_clip".to_string()),
            ext: Some(".webm".to_string()),
            w: Some(1280),
            h: Some(720),
            tn_w: Some(125),
            tn_h: Some(70),
            fsize: Some(2_400_000),
            ..Default::default()
        },
    ];
    let t1 = Thread {
        posts: t1_posts.clone(),
    };
    {
        let store = &shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan").archive;
        store
            .save_thread("g", 610_000, &t1)
            .expect("save t1 to archive");
        let tdir = store.resolve_thread_dir("g", 1_715_000_000, 610_000);
        std::fs::create_dir_all(tdir.join("thumbnails")).expect("mkdir thumbnails");
        std::fs::write(
            tdir.join("thumbnails/1715000000001s.jpg"),
            &thumb_png,
        )
        .expect("write thumb 1");
        std::fs::write(
            tdir.join("thumbnails/1715000000002s.jpg"),
            &thumb_png,
        )
        .expect("write thumb 2");
        std::fs::write(tdir.join("1715000000001.png"), &full_png).expect("write full png");
        store.invalidate_negative_caches();
    }

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::ThreadLoaded {
            tab_id: thread1_tab,
            result: Ok(t1),
        },
    );
    let out_t1 = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_t1, "▶ WEBM"));

    // Expand media (`Thumbnail -> Fit`) -> renders `[1:1]` zoom overlay button!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(rschan::core::PostStreamMessage::ToggleExpandMedia(vec![
            610_000,
        ])),
    );
    let out_fit = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        contains_rendered_substr(&out_fit, "[1:1]"),
        "oversized expanded image in Fit mode must render [1:1] zoom button"
    );

    // Toggle full-resolution zoom (`Fit -> 1:1`) -> renders `[Fit]` button!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(rschan::core::PostStreamMessage::ToggleZoomMedia(vec![
            610_000,
        ])),
    );
    let out_1to1 = shell.run_headless_frame(&ctx, frame_input());
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(thread1_tab))
            .map(|s| s.media_expansion_mode_at_path(&[610_000])),
        Some(MediaExpansionMode::FullResolution)
    );
    assert!(
        contains_rendered_substr(&out_1to1, "[Fit]"),
        "FullResolution 1:1 mode must render [Fit] button"
    );

    // Test ImagesOnly, SelectedOnly, and Gallery modes
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(rschan::core::PostStreamMessage::ViewModeChanged(
            ThreadViewMode::ImagesOnly,
        )),
    );
    let out_imgs = shell.run_headless_frame(&ctx, frame_input());
    assert!(!contains_rendered_substr(
        &out_imgs,
        "unique-search-token-alpha"
    ));
    assert!(contains_rendered_substr(&out_imgs, "ultrawide_chart.png"));

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(rschan::core::PostStreamMessage::ToggleSelectPost(610_001)),
    );
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(rschan::core::PostStreamMessage::ViewModeChanged(
            ThreadViewMode::SelectedOnly,
        )),
    );
    let out_sel = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(
        &out_sel,
        "unique-search-token-alpha"
    ));

    // Switch to Gallery mode -> right-click gallery card #610002 -> switches back to All mode focused on #610002!
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::PostStream(rschan::core::PostStreamMessage::ViewModeChanged(
            ThreadViewMode::Gallery,
        )),
    );
    let out_gal = shell.run_headless_frame(&ctx, frame_input());
    assert!(contains_rendered_substr(&out_gal, "ultrawide_chart.png"));
    assert!(contains_rendered_substr(&out_gal, "demo_clip.webm"));

    let gal_rect = bough_egui::card_rect_by_id(
        &ctx,
        rschan::egui_view::egui_gallery_card_id(thread1_tab, 610_002),
    )
    .expect("gallery card 610002 rect");
    click_pos(
        &mut shell,
        &ctx,
        screen,
        gal_rect.center(),
        egui::PointerButton::Secondary,
    );
    shell.run_headless_frame(&ctx, frame_input());
    assert_eq!(
        shell
            .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
            .and_then(|t| t.get(thread1_tab))
            .map(|s| (s.view_mode, s.focused_idx)),
        Some((ThreadViewMode::All, 2)),
        "right-clicking Gallery card must switch back to All mode and jump to post"
    );

    // Open a second child thread under `container_id`, then switch to `container_id` to verify `PluginMerged`!
    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    let thread2_tab = open_url_and_settle(&mut shell, &ctx, screen, "/a/thread/720000");
    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::ThreadLoaded {
            tab_id: thread2_tab,
            result: Ok(Thread {
                posts: vec![Post {
                    no: 720_000,
                    resto: 0,
                    time: 1_715_000_010,
                    name: "Anonymous".to_string(),
                    sub: Some("Anime Discussion Thread".to_string()),
                    com: Some("Merged post from /a/ inside container!".to_string()),
                    ..Default::default()
                }],
            }),
        },
    );

    shell.execute_shell_command(Some(wid), ShellCommand::SwitchParentTab);
    assert_eq!(
        shell.focused_tree().and_then(|t| t.active_tab_id),
        Some(container_id)
    );
    let out_merged = shell.run_headless_frame(&ctx, frame_input());
    assert!(
        contains_rendered_substr(&out_merged, "2 threads"),
        "PluginMerged container toolbar must show 2 child threads"
    );
    assert!(contains_rendered_substr(&out_merged, "/g/#610000"));
    assert!(contains_rendered_substr(&out_merged, "/a/#720000"));
    assert!(contains_rendered_substr(
        &out_merged,
        "Merged post from /a/ inside container!"
    ));
}

#[test]
fn test_egui_autoscroll_1200_post_400_image_100_scroll_benchmark() {
    use rschan::egui_view::ChanEguiView;
    use std::io::Cursor;
    use std::time::Instant;

    let (_sandbox, mut shell, ctx) =
        create_sandboxed_chan_egui_shell("egui_autoscroll_1200_posts_400_images_bench");

    // Match `tests/ui_thread_and_posts.rs:6913` viewport (`1440.0 x 1520.0`) & thread setup
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 1520.0));
    let thread_no = 990_000_u64;
    let op_time = 1_700_990_000_u64;

    let thread_tab = open_url_and_settle(
        &mut shell,
        &ctx,
        screen,
        &format!("/g/thread/{thread_no}"),
    );

    // Pre-encode 8 distinct valid 110x65 RGB JPEG thumbnails and write all 400 `{tim}s.jpg`
    // files into the sandboxed ArchiveStore
    let jpeg_variants: Vec<Vec<u8>> = (0..8_u8)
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
                .expect("encode benchmark thumbnail JPEG");
            buf
        })
        .collect();

    let total_posts = 1_200_u64;
    let mut image_count = 0_usize;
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
    assert_eq!(image_count, 400);

    let thread = Thread { posts };
    {
        let chan = shell.plugin::<ChanPlugin>(CHAN_PLUGIN_ID).expect("chan plugin");
        let store = &chan.archive;
        store
            .save_thread("g", thread_no, &thread)
            .expect("save 1200-post thread");
        let thumb_dir = store
            .resolve_thread_dir("g", op_time, thread_no)
            .join("thumbnails");
        std::fs::create_dir_all(&thumb_dir).expect("create thumbnails dir");
        for (k, post) in thread.posts.iter().filter(|p| p.has_file()).enumerate() {
            let tim = post.tim.expect("image post tim");
            let thumb_path = thumb_dir.join(format!("{tim}s.jpg"));
            std::fs::write(&thumb_path, &jpeg_variants[k % jpeg_variants.len()])
                .expect("write thumbnail JPEG");
        }
        store.invalidate_negative_caches();
        let resolved_thumbs = thread
            .posts
            .iter()
            .filter(|p| {
                chan.client
                    .resolve_thread_thumbnail(Some(store), "g", thread_no, p)
                    .is_some()
            })
            .count();
        assert_eq!(resolved_thumbs, 400);
    }

    shell.send_plugin_message::<ChanPlugin>(
        CHAN_PLUGIN_ID,
        Message::ThreadLoaded {
            tab_id: thread_tab,
            result: Ok(thread),
        },
    );

    let mut sim_time = 10.0_f64;
    for _ in 0..3 {
        sim_time += 0.016;
        let out = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                predicted_dt: 0.016,
                ..Default::default()
            },
        );
        let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
    }

    let op_rect = bough_egui::card_rect_by_id(
        &ctx,
        rschan::egui_view::egui_post_card_id(thread_tab, thread_no),
    )
    .expect("OP card rect on initial mount");

    // Anchor middle-click near top of stream and deflect cursor to bottom of 1520px viewport
    let origin_pt = egui::pos2(op_rect.center().x, op_rect.min.y + 28.0);
    let cursor_pt = egui::pos2(op_rect.center().x, 1510.0);

    sim_time += 0.016;
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(sim_time),
            predicted_dt: 0.016,
            events: vec![
                egui::Event::PointerMoved(origin_pt),
                egui::Event::PointerButton {
                    pos: origin_pt,
                    button: egui::PointerButton::Middle,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: origin_pt,
                    button: egui::PointerButton::Middle,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
    );
    sim_time += 0.016;
    shell.run_headless_frame(
        &ctx,
        egui::RawInput {
            screen_rect: Some(screen),
            time: Some(sim_time),
            predicted_dt: 0.016,
            events: vec![egui::Event::PointerMoved(cursor_pt)],
            ..Default::default()
        },
    );
    assert!(
        shell
            .router()
            .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
            .is_some_and(|v| v.is_post_stream_autoscroll_active(thread_tab)),
        "middle-click on stream must activate MiddleClickAutoScroll"
    );

    // Run 100 consecutive 38ms auto-scroll frames (measuring full run_ui + epaint tessellation!)
    let total_scroll_frames = 100_usize;
    let frame_dt_secs = 0.038_f64;
    let mut frame_times_ms = Vec::with_capacity(total_scroll_frames);
    let mut max_mounted_items = 0_usize;

    for _ in 0..total_scroll_frames {
        sim_time += frame_dt_secs;
        let frame_start = Instant::now();
        let out = shell.run_headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(sim_time),
                predicted_dt: frame_dt_secs as f32,
                ..Default::default()
            },
        );
        let primitives = ctx.tessellate(out.shapes, out.pixels_per_point);
        std::hint::black_box(&primitives);
        let elapsed_ms = frame_start.elapsed().as_secs_f64() * 1000.0;
        frame_times_ms.push(elapsed_ms);

        let mounted_len = shell
            .router()
            .plugin_view::<ChanEguiView>(CHAN_PLUGIN_ID)
            .and_then(|v| v.post_stream_mounted_range(thread_tab))
            .map_or(0, |r| r.len());
        max_mounted_items = max_mounted_items.max(mounted_len);
        assert!(
            mounted_len > 0 && mounted_len < 60,
            "VirtualList must keep mounted card count bounded << 1200 (got {mounted_len})"
        );
    }

    let mut sorted_ms = frame_times_ms.clone();
    sorted_ms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let sum_ms: f64 = sorted_ms.iter().sum();
    let mean_ms = sum_ms / (sorted_ms.len() as f64);
    let p50_ms = sorted_ms[sorted_ms.len() / 2];
    let p95_ms = sorted_ms[(sorted_ms.len() * 95) / 100];
    let p99_ms = sorted_ms[(sorted_ms.len() * 99) / 100];
    let max_ms = *sorted_ms.last().unwrap_or(&0.0);

    let (final_scroll_y, final_content_h, final_focused_idx) = shell
        .plugin_tabs::<ChanPlugin>(CHAN_PLUGIN_ID)
        .and_then(|t| t.get(thread_tab))
        .map(|s| (s.scroll_y, s.content_height, s.focused_idx))
        .expect("thread tab session");

    println!(
        "[Egui AutoScroll 1200-post / 400-image / 100-scroll benchmark] \
         max_mounted_items={max_mounted_items}, \
         final_scroll_y={final_scroll_y:.1}/{final_content_h:.1}, final_focused_idx={final_focused_idx}/1199, \
         frame_ms: mean={mean_ms:.2}ms p50={p50_ms:.2}ms p95={p95_ms:.2}ms p99={p99_ms:.2}ms max={max_ms:.2}ms"
    );

    assert_eq!(frame_times_ms.len(), 100);
    assert!(
        final_scroll_y > 170_000.0,
        "100 high-velocity auto-scroll frames on 1,200 posts must sweep to the bottom of the thread (got {final_scroll_y:.1})"
    );
    assert!(
        final_focused_idx > 1150,
        "PostFocus must clamp symmetrically to the bottom viewport after auto-scrolling (got {final_focused_idx})"
    );
}
